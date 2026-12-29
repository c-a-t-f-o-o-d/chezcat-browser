//! Decoding on the page side for what a page asks for after it opened. The
//! thread with the connection hands over bytes and limits and waits. It runs
//! no decoder itself.
use crate::{app::page_worker::Crosses, audio, compression, css::imports, font, http::ContentCoding, image, media, navigation::Location, text_codec::Encoding};
use super::numbered::{self, Number, Numbered, Records, Side};
use std::{borrow::Cow, sync::{mpsc, Arc, Mutex, OnceLock}, time::Duration};

/// Reports a stop or the end of the time for a request. The side that waits
/// has one, and the page side has another one for each order.
pub(crate) type Check<'a> = &'a dyn Fn() -> Result<(), String>;

/// What the page side of one order looks at: the reason to stop, once there is
/// one.
#[derive(Default)]
struct Halt(Arc<OnceLock<String>>);

impl Numbered for Halt {
    fn records() -> &'static Mutex<Records<Self>> {
        static ORDERS: Mutex<Records<Halt>> = Mutex::new(Records::new());
        &ORDERS
    }
    #[cfg(test)]
    fn sample() -> Self { Self::default() }
}

/// Ends the order with this number. It does not wait behind anything else that
/// crosses, and an order that has ended already does not mind.
struct Stop { order: u64, reason: String }

impl Stop {
    fn send(self, side: Side) {
        #[cfg(test)]
        let Self { order, reason } = crate::wire::across(self);
        #[cfg(not(test))]
        let Self { order, reason } = self;
        numbered::reach::<Halt, _>(side, order, |halt| { let _ = halt.0.set(reason); });
    }
}

/// How often the side that waits looks for a stop.
const STOP_CHECK: Duration = Duration::from_millis(10);

/// One order for the page side. Test builds let it and its result cross as
/// bytes, so both hold plain data only.
pub(crate) trait Order: Crosses + Send {
    type Result: Crosses + Send;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String>;
    /// Runs it on a page side. Orders with a byte form in the product go to the
    /// process of that side, the others to a thread.
    fn on(self, side: Side, check: Check<'_>) -> Result<Self::Result, String> where Self: Sized { on_a_thread(side, self, check) }
}

/// Lets orders run in the page process.
macro_rules! away {
    () => { fn on(self, side: Side, check: Check<'_>) -> Result<Self::Result, String> { super::page_process::run(side, self, check) } };
}

/// Runs an order on this page side.
pub(crate) fn decode<O: Order>(side: Side, order: O, check: Check<'_>) -> Result<O::Result, String> {
    #[cfg(test)]
    if !super::page_process::tests::has_process(side) { return on_a_thread(side, order, check); }
    order.on(side, check)
}

fn on_a_thread<O: Order>(side: Side, order: O, check: Check<'_>) -> Result<O::Result, String> {
    #[cfg(test)]
    let order = crate::wire::across_line(side, order);
    let result = on_page_side::<O, _, ()>(side, move |_, check| order.run(check), |()| {}, check);
    #[cfg(test)]
    let result = crate::wire::across_line(side, result);
    result
}

/// Runs the work for `O` on the page side. This thread answers its questions
/// meanwhile, and looks whether the work is still wanted.
fn on_page_side<O, T: Send, Q: Send>(
    side: Side, work: impl FnOnce(mpsc::Sender<Q>, Check<'_>) -> Result<T, String> + Send, mut answer: impl FnMut(Q), check: Check<'_>,
) -> Result<T, String> {
    // Nothing starts for a page that is stopped already.
    check()?;
    let order = Number::keep(side, Halt::default());
    let halt = order.with(|halt| halt.0.clone());
    let (asks, inbox) = mpsc::channel();
    #[cfg(test)]
    let hold = tests::hold();
    std::thread::scope(|scope| {
        let decoder = std::thread::Builder::new().name("page-decode".into()).spawn_scoped(scope, move || work(asks, &|| {
            #[cfg(test)]
            hold.look(&halt);
            halt.get().map_or(Ok(()), |reason| Err(reason.clone()))
        })).map_err(|error| format!("Cannot start the decoder of the page: {error}"))?;
        #[cfg(test)]
        tests::note::<O>(decoder.thread());
        let mut stopped = false;
        loop {
            match inbox.recv_timeout(STOP_CHECK) {
                Ok(question) => answer(question),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                // The work is done.
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if stopped { continue; }
            if let Err(reason) = check() {
                Stop { order: order.number(), reason }.send(side);
                stopped = true;
            }
        }
        decoder.join().unwrap_or_else(|_| Err("The decoder of the page has failed.".into()))
    })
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
    away!();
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
    away!();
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
    away!();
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
    /// Its elements. In one process they come along.
    pub(crate) fn elements(&self) -> Option<&Arc<image::SvgSprite>> {
        self.read.get_or_init(|| image::SvgSprite::parse(&self.file, &|| Ok(())).ok().map(Arc::new)).as_ref()
    }
}

impl Order for SvgFile<'_> {
    type Result = Arc<SvgElements>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { SvgElements::read(self.0.into_owned(), check).map(Arc::new) }
}

/// A picture inside a drawing.
pub(crate) struct SvgPicture<'a>(pub(crate) Cow<'a, [u8]>);

impl Order for SvgPicture<'_> {
    type Result = Arc<image::SvgPicture>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { image::SvgPicture::decode(&self.0, &check).map(Arc::new) }
}

pub(crate) struct Font<'a> {
    pub(crate) bytes: Cow<'a, [u8]>,
    /// The part of the file that the address names.
    pub(crate) part: Option<Cow<'a, str>>,
}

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
    away!();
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
type Files = Result<Vec<Result<SheetFile, String>>, String>;

/// The text of a sheet with everything that it imports, or nothing if the file
/// can be used as it is, and what happened to the imported sheets.
pub(crate) struct Whole { pub(crate) text: Result<Option<String>, String>, pub(crate) events: Vec<String> }

impl Sheet<'_> {
    /// Reads the sheet on the page side while this thread fetches for it.
    pub(crate) fn whole(self, side: Side, fetch: &mut dyn FnMut(&Imports) -> Files, check: Check<'_>) -> Result<Whole, String> {
        #[cfg(test)]
        let sheet = crate::wire::across(self);
        #[cfg(not(test))]
        let sheet = self;
        let (outbox, answers) = mpsc::channel();
        let whole = on_page_side::<Self, _, _>(side, move |asks, check| sheet.read(&asks, &answers, check), |question| {
            #[cfg(test)]
            let question = crate::wire::across(question);
            let files = fetch(&question);
            #[cfg(test)]
            let files = crate::wire::across(files);
            // The page side can have ended meanwhile.
            let _ = outbox.send(files);
        }, check);
        #[cfg(test)]
        let whole = crate::wire::across(whole);
        whole
    }

    fn read(self, asks: &mpsc::Sender<Imports>, answers: &mpsc::Receiver<Files>, check: Check<'_>) -> Result<Whole, String> {
        if let Some(metadata) = &self.integrity {
            crate::subresource_integrity::verify(metadata, self.comparable, &self.file.bytes, &check)?;
        }
        let mut events = Vec::new();
        // What cannot be read here is reported where it is used.
        let Ok(mut main) = self.file.read(self.environment, self.limit, check) else { return Ok(Whole { text: Ok(None), events }) };
        if self.inline { main.encoding = self.environment; }
        let text = imports::whole(main, self.limit, &mut |wanted, limit| {
            const ENDED: &str = "The network side of this style sheet has ended.";
            let environments: Vec<_> = wanted.iter().map(|sheet| sheet.environment).collect();
            let wanted = wanted.iter().map(|sheet| imports::Wanted { target: sheet.target.clone(), environment: sheet.environment }).collect();
            asks.send(Imports { wanted, limit }).map_err(|_| ENDED)?;
            let files = answers.recv().map_err(|_| ENDED)??;
            if files.len() != environments.len() { return Err(ENDED.into()); }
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

impl Order for Sound {
    type Result = Vec<i16>;
    fn run(self, check: Check<'_>) -> Result<Self::Result, String> { self.clip.decode(self.from, self.count, &check) }
}

#[cfg(test)]
#[path = "page_decode_tests.rs"]
pub(crate) mod tests;
