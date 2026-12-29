//! Decoding on the page side for what a page asks for after it opened. The
//! thread with the connection hands over bytes and limits and waits. It runs
//! no decoder itself: all of them run in the page process.
use crate::{audio, compression, css::imports, font, http::ContentCoding, image, media, navigation::Location, text_codec::Encoding, wire::Wire};
use super::{numbered::Side, page_process::{self, Away, Never}};
use std::{borrow::Cow, sync::{Arc, OnceLock}};

/// Reports a stop or the end of the time for a request. The side that waits
/// has one, and the page side has another one for each order.
pub(crate) type Check<'a> = &'a dyn Fn() -> Result<(), String>;

/// One order for the page side. It and its result cross as bytes.
pub(crate) trait Order: Wire + Send {
    type Result: Wire + Send;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String>;
}

/// Runs an order on this page side.
pub(crate) fn decode<O: Order + Away<Question = Never, Gives = <O as Order>::Result>>(side: Side, order: O, check: Check<'_>) -> Result<O::Gives, String> {
    #[cfg(test)]
    if side == Side::TEST { return tests::on_a_thread(order, check); }
    page_process::run(side, order, &mut |never| match never {}, check)
}

/// The body of an HTTP response with its content codings.
pub(crate) struct Packed {
    pub(crate) body: Vec<u8>,
    /// In the order in which the server applied them.
    pub(crate) codings: Vec<ContentCoding>,
    /// The largest size of the body without any coding.
    pub(crate) decoded: usize,
    /// The same for what is still packed.
    pub(crate) packed: usize,
}

crate::wire::wire!(struct Packed { body, codings, decoded, packed });

impl Order for Packed {
    type Result = Vec<u8>;
    fn run(self, check: Check<'_>) -> Result<Vec<u8>, String> {
        let last = self.codings.iter().position(|coding| *coding != ContentCoding::Identity);
        let mut body = self.body;
        for (index, coding) in self.codings.iter().enumerate().rev() {
            check()?;
            let limit = if Some(index) == last { self.decoded } else { self.packed };
            body = match coding {
                ContentCoding::Gzip => compression::gzip(&body, limit, &check),
                ContentCoding::Deflate => compression::zlib(&body, limit, &check),
                ContentCoding::Identity => Ok(body),
            }.map_err(|error| format!("HTTP {} content decoding failed: {error}", coding.name()))?;
        }
        Ok(body)
    }
}

/// The bytes of a `data:` address.
pub(crate) enum DataAddress<'a> { Picture(Cow<'a, str>), Font(Cow<'a, str>) }

crate::wire::wire!(enum DataAddress<'_> { Picture(address), Font(address) });

impl Order for DataAddress<'_> {
    type Result = Vec<u8>;
    fn run(self, check: Check<'_>) -> Result<Vec<u8>, String> {
        match self {
            Self::Picture(address) => crate::image_data::prepare(&address)?.bytes(&check),
            Self::Font(address) => crate::image_data::open(&address)?.bytes(&check),
        }
    }
}

pub(crate) struct Picture<'a>(pub(crate) Cow<'a, [u8]>);

crate::wire::wire!(struct Picture<'_>(bytes));

impl Order for Picture<'_> {
    type Result = image::DecodedImage;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::decode_asset_checked(&self.0, &check) }
}

/// A file whose elements a page draws with `use`.
pub(crate) struct SvgFile<'a>(pub(crate) Cow<'a, [u8]>);

/// Such a file that can be read. The window keeps it for the page, and only the
/// page looks into it.
pub(crate) struct SvgElements { file: Vec<u8>, bytes: usize, read: OnceLock<Option<Arc<image::SvgSprite>>> }

impl SvgElements {
    pub(crate) fn read(file: Vec<u8>, check: Check<'_>) -> Result<Self, String> {
        let sprite = image::SvgSprite::parse(&file, check)?;
        Ok(Self { file, bytes: sprite.bytes(), read: OnceLock::from(Some(Arc::new(sprite))) })
    }
    pub(crate) fn bytes(&self) -> usize { self.bytes }
    /// Its elements. This process reads them when it has only the file.
    pub(crate) fn elements(&self) -> Option<&Arc<image::SvgSprite>> {
        self.read.get_or_init(|| image::SvgSprite::parse(&self.file, &|| Ok(())).ok().map(Arc::new)).as_ref()
    }
}

crate::wire::wire!(struct SvgFile<'_>(bytes));
crate::wire::once!(SvgElements { file, bytes } apart { read } if |read| read.bytes == read.file.len());

impl Order for SvgFile<'_> {
    type Result = Arc<SvgElements>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { SvgElements::read(self.0.into_owned(), check).map(Arc::new) }
}

/// A picture inside a drawing.
pub(crate) struct SvgPicture<'a>(pub(crate) Cow<'a, [u8]>);

crate::wire::wire!(struct SvgPicture<'_>(bytes));

impl Order for SvgPicture<'_> {
    type Result = Arc<image::SvgPicture>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::SvgPicture::decode(&self.0, &check).map(Arc::new) }
}

pub(crate) struct Font<'a> {
    pub(crate) bytes: Cow<'a, [u8]>,
    /// The part of the file that the address names.
    pub(crate) part: Option<Cow<'a, str>>,
}

crate::wire::wire!(struct Font<'_> { bytes, part });

impl Order for Font<'_> {
    type Result = Arc<font::Sealed>;
    fn run(self, _: Check<'_>) -> Result<Self::Result, String> { font::Font::parse_named(&self.bytes, self.part.as_deref()).map(|font| font.sealed()) }
}

pub(crate) struct Script<'a> {
    pub(crate) bytes: Cow<'a, [u8]>,
    pub(crate) content_type: Cow<'a, str>,
    pub(crate) fallback: Encoding,
    /// The largest size of the text.
    pub(crate) limit: usize,
    /// The value of the `integrity` attribute.
    pub(crate) integrity: Option<Cow<'a, str>>,
    /// Whether the page may compare the bytes with it.
    pub(crate) comparable: bool,
}

crate::wire::wire!(struct Script<'_> { bytes, content_type, fallback, limit, integrity, comparable });

impl Order for Script<'_> {
    type Result = String;
    fn run(self, check: Check<'_>) -> Result<String, String> {
        if let Some(metadata) = self.integrity {
            crate::subresource_integrity::verify(&metadata, self.comparable, &self.bytes, &check)?;
        }
        crate::loader::decode_script(&self.bytes, &self.content_type, self.fallback, self.limit, &check)
    }
}

/// The file of a style sheet as it came.
#[derive(Clone, Debug)]
pub(crate) struct SheetFile {
    pub(crate) bytes: Vec<u8>,
    pub(crate) content_type: String,
    /// The address behind all redirects.
    pub(crate) base: Location,
    /// Whether a sheet that it imports could not be had.
    pub(crate) incomplete: bool,
}

impl SheetFile {
    fn read(&self, environment: Encoding, limit: usize, check: Check<'_>) -> Result<imports::Sheet, String> {
        Ok(imports::Sheet {
            source: crate::loader::decode_stylesheet(&self.bytes, &self.content_type, Some(environment), limit, &check)?,
            base: self.base.clone(),
            encoding: Encoding::of_stylesheet(&self.bytes, &self.content_type, Some(environment))?,
        })
    }
}

/// A style sheet that may import others.
pub(crate) struct Sheet<'a> {
    pub(crate) file: Cow<'a, SheetFile>,
    /// The encoding of a sheet that names none.
    pub(crate) environment: Encoding,
    /// The largest size of the text with all imported sheets.
    pub(crate) limit: usize,
    /// The value of the `integrity` attribute.
    pub(crate) integrity: Option<Cow<'a, str>>,
    /// Whether the page may compare the bytes with it.
    pub(crate) comparable: bool,
    /// The text of a style element. It has the encoding of its document.
    pub(crate) inline: bool,
}

/// The page side asks for the files that these sheets import, each of at most
/// so many bytes.
pub(crate) struct Imports { pub(crate) wanted: Vec<imports::Wanted>, pub(crate) limit: usize }

/// The answer, in the order of the question. An error ends the whole sheet.
pub(crate) type Files = Result<Vec<Result<SheetFile, String>>, String>;

/// The text of a sheet with everything that it imports, or nothing if the file
/// can be used as it is, and what happened to the imported sheets.
pub(crate) struct Whole { pub(crate) text: Result<Option<String>, String>, pub(crate) events: Vec<String> }

crate::wire::wire!(struct SheetFile { bytes, content_type, base, incomplete });
crate::wire::wire!(struct Sheet<'_> { file, environment, limit, integrity, comparable, inline });
crate::wire::wire!(struct Imports { wanted, limit });
crate::wire::wire!(struct Whole { text, events });

impl Sheet<'_> {
    /// Reads the sheet on the page side while this thread fetches for it.
    pub(crate) fn whole(self, side: Side, fetch: &mut dyn FnMut(&Imports) -> Files, check: Check<'_>) -> Result<Whole, String> {
        #[cfg(test)]
        if side == Side::TEST { return tests::sheet_on_a_thread(self, fetch, check); }
        page_process::run(side, self, &mut |question| fetch(&question), check)
    }

    /// The page side. `ask` gets the files that a sheet imports.
    pub(super) fn read(self, ask: &dyn Fn(Imports) -> Result<Files, String>, check: Check<'_>) -> Result<Whole, String> {
        if let Some(metadata) = &self.integrity {
            crate::subresource_integrity::verify(metadata, self.comparable, &self.file.bytes, &check)?;
        }
        let mut events = Vec::new();
        // What cannot be read here is reported where it is used.
        let Ok(mut main) = self.file.read(self.environment, self.limit, check) else { return Ok(Whole { text: Ok(None), events }) };
        if self.inline { main.encoding = self.environment; }
        let text = imports::whole(main, self.limit, &mut |wanted, limit| {
            let environments: Vec<_> = wanted.iter().map(|sheet| sheet.environment).collect();
            let wanted = wanted.iter().map(|sheet| imports::Wanted { target: sheet.target.clone(), environment: sheet.environment }).collect();
            let files = ask(Imports { wanted, limit })??;
            if files.len() != environments.len() { return Err("The network side of this style sheet has ended.".into()); }
            Ok(files.into_iter().zip(environments).map(|(file, environment)| file?.read(environment, limit, check)).collect())
        }, &mut events);
        Ok(Whole { text, events })
    }
}

pub(crate) struct Film {
    pub(crate) bytes: Vec<u8>,
    pub(crate) limits: media::Limits,
    /// Set for a file with sound.
    pub(crate) audio: Option<audio::Limits>,
}

crate::wire::wire!(struct Film { bytes, limits, audio });

impl Order for Film {
    type Result = (media::Asset, Option<Arc<audio::Clip>>);
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> {
        if let Some(audio) = self.audio {
            let asset = crate::matroska::load(self.bytes, self.limits, audio, &check)?;
            Ok((asset.video, Some(asset.audio)))
        } else {
            Ok((media::Clip::load(self.bytes, self.limits, &check)?, None))
        }
    }
}

/// One frame of a film that plays. The window shows it.
pub(crate) struct Frame {
    pub(crate) clip: Arc<media::Clip>,
    pub(crate) index: usize,
}

crate::wire::wire!(struct Frame { clip, index });

impl Order for Frame {
    type Result = Arc<image::Bitmap>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { self.clip.decode(self.index, &check) }
}

/// The next samples of a sound that plays, for the device of the window.
pub(crate) struct Sound {
    pub(crate) clip: Arc<audio::Clip>,
    pub(crate) from: u64,
    /// The largest number of frames.
    pub(crate) count: usize,
}

crate::wire::wire!(struct Sound { clip, from, count });

impl Order for Sound {
    type Result = Vec<i16>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { self.clip.decode(self.from, self.count, &check) }
}

#[cfg(test)]
#[path = "page_decode_tests.rs"]
pub(crate) mod tests;
