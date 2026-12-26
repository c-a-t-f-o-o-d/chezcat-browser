//! Decoding on the page side for what a page asks for after it opened. The
//! thread with the connection hands over bytes and limits and waits. It runs
//! no decoder itself.
use crate::{audio, font, image, media, text_codec::Encoding};
use std::sync::Arc;

/// Reports a stop or the end of the time for a request.
pub(crate) type Check<'a> = &'a (dyn Fn() -> Result<(), String> + Sync);

/// One order for the page side. It holds plain data only.
pub(crate) trait Order: Send {
    type Result: Send;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String>;
}

/// Runs an order on the page side.
pub(crate) fn decode<O: Order>(order: O, check: Check<'_>) -> Result<O::Result, String> {
    std::thread::scope(|scope| {
        let decoder = std::thread::Builder::new().name("page-decode".into()).spawn_scoped(scope, || order.run(check))
            .map_err(|error| format!("Cannot start the decoder of the page: {error}"))?;
        #[cfg(test)]
        tests::note::<O>(decoder.thread());
        decoder.join().unwrap_or_else(|_| Err("The decoder of the page has failed.".into()))
    })
}

/// The bytes of a `data:` address.
pub(crate) enum DataAddress<'a> { Picture(&'a str), Font(&'a str) }

impl Order for DataAddress<'_> {
    type Result = Vec<u8>;
    fn run(self, check: Check<'_>) -> Result<Vec<u8>, String> {
        match self {
            Self::Picture(address) => crate::image_data::prepare(address)?.bytes(&check),
            Self::Font(address) => crate::image_data::open(address)?.bytes(&check),
        }
    }
}

pub(crate) struct Picture<'a>(pub(crate) &'a [u8]);

impl Order for Picture<'_> {
    type Result = image::DecodedImage;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::decode_asset_checked(self.0, &check) }
}

/// A file whose elements a page draws with `use`.
pub(crate) struct SvgFile<'a>(pub(crate) &'a [u8]);

impl Order for SvgFile<'_> {
    type Result = image::SvgSprite;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::SvgSprite::parse(self.0, &check) }
}

/// A picture inside a drawing.
pub(crate) struct SvgPicture<'a>(pub(crate) &'a [u8]);

impl Order for SvgPicture<'_> {
    type Result = image::SvgPicture;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::SvgPicture::decode(self.0, &check) }
}

pub(crate) struct Font<'a> {
    pub(crate) bytes: &'a [u8],
    /// The part of the file that the address names.
    pub(crate) part: Option<&'a str>,
}

impl Order for Font<'_> {
    type Result = font::Font;
    fn run(self, _: Check<'_>) -> Result<Self::Result, String> { font::Font::parse_named(self.bytes, self.part) }
}

pub(crate) struct Script<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) content_type: &'a str,
    pub(crate) fallback: Encoding,
    /// The largest size of the text.
    pub(crate) limit: usize,
    /// The value of the `integrity` attribute.
    pub(crate) integrity: Option<&'a str>,
    /// Whether the page may compare the bytes with it.
    pub(crate) comparable: bool,
}

impl Order for Script<'_> {
    type Result = String;
    fn run(self, check: Check<'_>) -> Result<String, String> {
        if let Some(metadata) = self.integrity {
            crate::subresource_integrity::verify(metadata, self.comparable, self.bytes, &check)?;
        }
        crate::loader::decode_script(self.bytes, self.content_type, self.fallback, self.limit, &check)
    }
}

pub(crate) struct Film {
    pub(crate) bytes: Vec<u8>,
    pub(crate) limits: media::Limits,
    /// Set for a file with sound.
    pub(crate) audio: Option<audio::Limits>,
}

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

#[cfg(test)]
#[path = "page_decode_tests.rs"]
pub(crate) mod tests;
