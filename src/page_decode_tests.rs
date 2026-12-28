//! Which decoder ran, on which thread, and that no other caller has one.
use super::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

thread_local! { static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }

/// Keeps the kind of an order and its thread for the thread that waits.
pub(super) fn note<O>(decoder: &std::thread::Thread) {
    assert_ne!(decoder.id(), std::thread::current().id());
    let kind = std::any::type_name::<O>().split('<').next().unwrap().rsplit("::").next().unwrap();
    SEEN.with(|seen| seen.borrow_mut().push(format!("{kind} on {}", decoder.name().unwrap_or("?"))));
}

/// Keeps the page side of one order at one of its looks for a stop, until the
/// stop is there.
#[derive(Clone, Default)]
pub(super) struct Hold { at: Option<usize>, looks: Arc<AtomicUsize>, holds: Arc<AtomicBool> }

thread_local! { static HOLD: RefCell<Hold> = RefCell::default(); }

/// What was asked for the next order of this thread.
pub(super) fn hold() -> Hold { HOLD.with(|hold| std::mem::take(&mut *hold.borrow_mut())) }

impl Hold {
    /// For the next order of this thread.
    fn next_at(at: usize) -> Self {
        let hold = Self { at: Some(at), ..Self::default() };
        HOLD.with(|next| next.replace(hold.clone()));
        hold
    }

    pub(super) fn look(&self, halt: &OnceLock<String>) {
        if Some(self.looks.fetch_add(1, Ordering::Relaxed)) != self.at { return; }
        self.holds.store(true, Ordering::Release);
        let start = std::time::Instant::now();
        while halt.get().is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "no stop came");
            std::thread::yield_now();
        }
    }

    /// A stop of the side that waits, as soon as the page side is held.
    fn stop(&self) -> Result<(), String> {
        if self.holds.load(Ordering::Acquire) { Err("stopped".into()) } else { Ok(()) }
    }

    fn looks(&self) -> usize { self.looks.load(Ordering::Relaxed) }
}

/// The orders of this thread since the last call.
pub(crate) fn seen() -> Vec<String> { SEEN.with(|seen| std::mem::take(&mut *seen.borrow_mut())) }

const PICTURE: &str = "data:image/x-portable-pixmap,P3%201%201%20255%20255%200%200";

#[test]
fn an_order_gives_the_result_of_its_decoder() {
    let go = || Ok(());
    let bytes = decode(Side::TEST, DataAddress::Picture(PICTURE.into()), &go);
    let direct = crate::image_data::prepare(PICTURE).and_then(|data| data.bytes(&go));
    assert_eq!(bytes, direct);
    let ppm = b"P3 1 1 255 255 0 0".as_slice();
    assert_eq!(decode(Side::TEST, Picture(ppm.into()), &go).unwrap().bitmap.pixels, image::decode_asset_checked(ppm, &go).unwrap().bitmap.pixels);
    assert_eq!(decode(Side::TEST, Picture(b"none".as_slice().into()), &go).err(), image::decode_asset_checked(b"none", &go).err());
    assert_eq!(decode(Side::TEST, Font { bytes: b"none".as_slice().into(), part: None }, &go).err(), font::Font::parse_named(b"none", None).err());
    let film = Film { bytes: b"none".to_vec(), limits: media::Limits::default(), audio: None };
    assert_eq!(decode(Side::TEST, film, &go).err(), media::Clip::load(b"none".to_vec(), media::Limits::default(), &go).err());
    assert_eq!(seen(), ["DataAddress on page-decode", "Picture on page-decode", "Picture on page-decode", "Font on page-decode", "Film on page-decode"]);
}

const SCENE: &[u8] = include_bytes!("../tools/fixtures/scene-intra.ivf");
const TONE: &[u8] = include_bytes!("../tools/fixtures/original-tone.wav");

fn sound() -> Arc<audio::Clip> { Arc::new(audio::Clip::parse(TONE.to_vec(), audio::Limits::default(), &|| Ok(())).unwrap()) }

#[test]
fn a_film_that_plays_gets_its_frames_and_samples_from_the_page_side() {
    let go = || Ok(());
    let film = Film { bytes: SCENE.to_vec(), limits: media::Limits::default(), audio: None };
    let (asset, _) = decode(Side::TEST, film, &go).unwrap();
    let clip = asset.clip;
    assert!(clip.frame_count() > 1);
    for index in 0..clip.frame_count() {
        let shown = decode(Side::TEST, Frame { clip: clip.clone(), index }, &go).unwrap();
        assert_eq!(shown.pixels, clip.decode(index, &go).unwrap().pixels);
    }
    let past = clip.frame_count();
    let error = decode(Side::TEST, Frame { clip: clip.clone(), index: past }, &go).err();
    assert!(error.is_some() && error == clip.decode(past, &go).err());
    let sound = sound();
    for (from, count) in [(0, 4096), (sound.frames - 7, 4096), (sound.frames, 1), (sound.frames + 1, 1), (0, usize::MAX)] {
        assert_eq!(decode(Side::TEST, Sound { clip: sound.clone(), from, count }, &go), sound.decode(from, count, &go));
    }
    let seen = seen();
    assert_eq!(seen.iter().filter(|kind| *kind == "Frame on page-decode").count(), past + 1);
    assert_eq!(seen.iter().filter(|kind| *kind == "Sound on page-decode").count(), 5);
}

#[test]
fn a_stop_ends_a_frame_and_samples_while_they_are_decoded() {
    let go = || Ok(());
    let film = Film { bytes: SCENE.to_vec(), limits: media::Limits::default(), audio: None };
    let clip = decode(Side::TEST, film, &go).unwrap().0.clip;
    // The page side looks first before any work, and the last time inside of the codec.
    for at in [0, 1, 3] {
        let hold = Hold::next_at(at);
        let error = decode(Side::TEST, Frame { clip: clip.clone(), index: 1 }, &|| hold.stop()).err().unwrap();
        assert_eq!(error, if at < 3 { "stopped" } else { "Video frame 1: stopped" });
        assert_eq!(hold.looks(), at + 1, "the work goes on after the stop");
    }
    let hold = Hold::next_at(0);
    assert_eq!(decode(Side::TEST, Sound { clip: sound(), from: 0, count: 4096 }, &|| hold.stop()).err().as_deref(), Some("stopped"));
}

#[test]
fn only_the_side_that_waits_calls_its_own_check() {
    let own = std::thread::current().id();
    let calls = AtomicUsize::new(0);
    let check = || {
        assert_eq!(std::thread::current().id(), own);
        calls.fetch_add(1, Ordering::Relaxed);
        Ok(())
    };
    let film = decode(Side::TEST, Film { bytes: SCENE.to_vec(), limits: media::Limits::default(), audio: None }, &check).unwrap().0;
    decode(Side::TEST, Frame { clip: film.clip, index: 1 }, &check).unwrap();
    decode(Side::TEST, DataAddress::Picture(PICTURE.into()), &check).unwrap();
    let main = css("@import 'one.css';", "main.css");
    sheet(&main, 1000).whole(Side::TEST, &mut |_| Ok(vec![Ok(css("a{left:0}", "one.css"))]), &check).unwrap();
    assert!(calls.load(Ordering::Relaxed) >= 5);
}

#[test]
fn a_sheet_that_waits_for_its_imports_can_be_stopped() {
    // Its first look comes before it reads the file, the later ones after the answer.
    let main = css("@import 'one.css';a{left:0}", "main.css");
    let whole = |fetch: &mut dyn FnMut(&Imports) -> Files, check: Check<'_>| sheet(&main, 1000).whole(Side::TEST, fetch, check);
    let mut answer = |_: &Imports| -> Files { Ok(vec![Ok(css("b{left:1px}", "one.css"))]) };
    let count = Hold::next_at(usize::MAX);
    assert_eq!(whole(&mut answer, &|| Ok(())).unwrap().text, Ok(Some("b{left:1px}a{left:0}".into())));
    let last = count.looks() - 1;
    assert!(last > 0);
    let hold = Hold::next_at(last);
    let stopped = whole(&mut answer, &|| hold.stop());
    assert_eq!(hold.looks(), last + 1);
    // The imported sheet is the one that was read, so the reason is noted there.
    let stopped = stopped.unwrap();
    assert!(stopped.events.iter().any(|event| event.contains("stopped")), "{:?} {:?}", stopped.text, stopped.events);
}

#[test]
fn the_codings_of_a_body_are_taken_off_on_the_page_side() {
    use ContentCoding::{Deflate, Gzip, Identity};
    let go = || Ok(());
    let text = b"hello";
    let deflate = b"\x78\x9c\xcbH\xcd\xc9\xc9\x07\x00\x06\x2c\x02\x15";
    // A block without compression, as RFC 1951 has it, in the frame of RFC 1950.
    let stored = |data: &[u8]| {
        let (mut a, mut b) = (1u32, 0u32);
        for byte in data { a = (a + u32::from(*byte)) % 65521; b = (b + a) % 65521; }
        let size = u16::try_from(data.len()).unwrap();
        [&[0x78, 0x01, 1][..], &size.to_le_bytes(), &(!size).to_le_bytes(), data, &(b << 16 | a).to_be_bytes()].concat()
    };
    let _ = seen();
    let open = |body: &[u8], codings: &[ContentCoding], decoded, packed| decode(Side::TEST, Packed { body: body.to_vec(), codings: codings.to_vec(), decoded, packed }, &go);
    assert_eq!(open(deflate, &[Deflate], 5, 0).unwrap(), text);
    let twice = stored(deflate);
    assert_eq!(open(&twice, &[Identity, Deflate, Identity, Deflate], 5, deflate.len()).unwrap(), text);
    // The text and what is packed once have limits of their own.
    let fault = |body: &[u8], codings: &[ContentCoding], decoded, packed| open(body, codings, decoded, packed).unwrap_err();
    assert!(fault(&twice, &[Deflate, Deflate], 4, 100).starts_with("HTTP deflate content decoding failed: "));
    assert!(fault(&twice, &[Deflate, Deflate], 100, deflate.len() - 1).starts_with("HTTP deflate content decoding failed: "));
    assert!(fault(b"hello", &[Gzip], 100, 100).starts_with("HTTP gzip content decoding failed: "));
    assert_eq!(seen(), ["Packed on page-decode"; 5]);
    // The page side looks once itself, and then the decoder does.
    for (at, message) in [(0, "stopped"), (1, "HTTP deflate content decoding failed: stopped")] {
        let hold = Hold::next_at(at);
        let packed = Packed { body: deflate.to_vec(), codings: vec![Deflate], decoded: 5, packed: 5 };
        assert_eq!(decode(Side::TEST, packed, &|| hold.stop()).unwrap_err(), message);
        assert_eq!(hold.looks(), at + 1);
    }
}

#[test]
fn an_order_that_nobody_wants_does_not_start() {
    let _ = seen();
    assert_eq!(decode(Side::TEST, DataAddress::Picture(PICTURE.into()), &|| Err("too late".into())), Err("too late".into()));
    assert!(seen().is_empty());
}

#[test]
fn a_stop_names_one_order_and_comes_as_bytes() {
    crate::wire::check(&Stop { order: 7, reason: "stopped".into() }, crate::wire::Wire::write, crate::wire::Wire::read);
    let orders = [Number::keep(Side::TEST, Halt::default()), Number::keep(Side::TEST, Halt::default())];
    let reason = |order: &Number<Halt>| order.with(|halt| halt.0.get().cloned());
    for text in ["first", "second"] { Stop { order: orders[0].number(), reason: text.into() }.send(Side::TEST); }
    assert_eq!((reason(&orders[0]).as_deref(), reason(&orders[1])), (Some("first"), None));
    // One that has ended is not there any more.
    let ended = orders[0].number();
    drop(orders);
    Stop { order: ended, reason: "late".into() }.send(Side::TEST);
    assert!(!Number::<Halt>::is_open(ended));
}

fn css(text: &str, name: &str) -> SheetFile {
    let base = crate::navigation::address(&format!("https://sheets.test/{name}"), &Location::home()).unwrap();
    SheetFile { bytes: text.as_bytes().to_vec(), content_type: "text/css".into(), base, incomplete: false }
}

fn sheet(file: &SheetFile, limit: usize) -> Sheet<'_> {
    Sheet { file: Cow::Borrowed(file), environment: Encoding::UTF8, limit, integrity: None, comparable: true, inline: false }
}

#[test]
fn the_page_side_asks_for_the_sheets_that_a_sheet_imports() {
    let main = css("@import 'one.css';@import 'none.css';a{left:0}", "main.css");
    let own = std::thread::current().id();
    let mut asked = Vec::new();
    let _ = seen();
    let whole = sheet(&main, 1000).whole(Side::TEST, &mut |question| {
        assert_eq!(std::thread::current().id(), own);
        asked.push(question.limit);
        Ok(question.wanted.iter().map(|wanted| {
            let name = wanted.target.url.as_ref().unwrap().path.trim_start_matches('/').to_owned();
            match &*name { "one.css" => Ok(css("@import 'two.css';b{left:1px}", &name)), "two.css" => Ok(css("i{left:2px}", &name)), _ => Err("no file".into()) }
        }).collect())
    }, &|| Ok(())).unwrap();
    assert_eq!(whole.text.unwrap().unwrap(), "i{left:2px}b{left:1px}a{left:0}");
    assert_eq!(whole.events, ["IMPORTED STYLESHEET https://sheets.test/[path omitted]: no file"]);
    // The second question has less room, by the two sheets that were read.
    assert_eq!(asked, [1000 - main.bytes.len(), 1000 - main.bytes.len() - "@import 'two.css';b{left:1px}".len()]);
    assert_eq!(seen(), ["Sheet on page-decode"]);
}

#[test]
fn a_sheet_without_imports_asks_nothing() {
    let none = &mut |_: &Imports| -> Files { panic!("nothing is imported") };
    for (text, limit) in [("a{left:0}", 100), ("@media print{a{left:0}}", 100), ("@import 'one.css';", 5)] {
        // The last one is too large. The page reports that when it uses the file.
        let file = css(text, "main.css");
        let whole = sheet(&file, limit).whole(Side::TEST, none, &|| Ok(())).unwrap();
        assert_eq!((whole.text, whole.events), (Ok(None), Vec::new()));
    }
}

#[test]
fn a_sheet_ends_with_the_reason_of_its_refusal() {
    let main = css("@import 'one.css';@import 'two.css';", "main.css");
    let go = || Ok(());
    let text = |fetch: &mut dyn FnMut(&Imports) -> Files| sheet(&main, 60).whole(Side::TEST, fetch, &go).unwrap().text;
    assert_eq!(text(&mut |_| Err("stopped".into())), Err("stopped".into()));
    // Fewer or more answers than questions belong to no sheet.
    for count in [0, 1, 3] { assert!(text(&mut |_| Ok((0..count).map(|_| Ok(css("", "a.css"))).collect())).is_err()); }
    // One import fits alone, but not with the other.
    assert!(text(&mut |_| Ok(vec![Ok(css("a{left:0px}  ", "one.css")), Ok(css("b{left:0px}  ", "two.css"))])).unwrap_err().contains("byte allowance"));
    let wrong = Some("sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=".into());
    let error = Sheet { integrity: wrong, ..sheet(&main, 60) }.whole(Side::TEST, &mut |_| panic!("the bytes are wrong"), &go).err().unwrap();
    assert!(error.contains("did not match"), "{error}");
}

/// With every variant and every field of each.
#[test]
fn every_order_and_its_result_survive_as_bytes() {
    use crate::wire::{check, Pick, Wire};
    fn both<O: Order>(pick: &mut Pick) {
        check(&O::any(pick), O::write, O::read);
        let result = Result::<O::Result, String>::any(pick);
        check(&result, Wire::write, Wire::read);
    }
    fn alone<T: Wire>(pick: &mut Pick) { check(&T::any(pick), T::write, T::read); }
    let mut pick = Pick::default();
    for round in 0.. {
        if round >= 12 && pick.unseen().is_empty() { break; }
        assert!(round < 1_000, "never chosen: {:?}", pick.unseen());
        both::<DataAddress<'static>>(&mut pick);
        both::<Picture<'static>>(&mut pick);
        both::<Packed>(&mut pick);
        both::<SvgFile<'static>>(&mut pick);
        both::<SvgPicture<'static>>(&mut pick);
        both::<Font<'static>>(&mut pick);
        both::<Script<'static>>(&mut pick);
        both::<Film>(&mut pick);
        alone::<Sheet<'static>>(&mut pick);
        alone::<Imports>(&mut pick);
        alone::<Files>(&mut pick);
        alone::<Result<Whole, String>>(&mut pick);
        both::<Frame>(&mut pick);
        both::<Sound>(&mut pick);
    }
}

/// The window keeps an SVG file that moves, and the page draws the frames.
#[test]
fn a_drawing_that_moves_draws_the_same_frames_after_it_crossed() {
    let source = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='2'><rect width='1' height='2' fill='red'><animate attributeName='width' from='1' to='4' dur='3s'/></rect></svg>".as_slice();
    let go = || Ok(());
    let [crossed, direct] = [decode(Side::new(), Picture(source.into()), &go).unwrap(), image::decode_asset_checked(source, &go).unwrap()].map(|image| image.animation.unwrap());
    let [crossed, direct] = [&crossed, &direct].map(|image| image.film.as_ref().unwrap());
    assert!(crossed.moves() && crossed.bytes() == source.len() && crossed.extent() == direct.extent());
    let frame = |film: &image::Film, time| film.frame(time, &std::cell::RefCell::new(None), &go).unwrap().pixels;
    for time in [0.0, 1.0, 2.0] { assert_eq!(frame(crossed, time), frame(direct, time)); }
    assert_ne!(frame(crossed, 0.0), frame(crossed, 2.0));
}

#[test]
fn a_stop_ends_an_order_with_its_reason() {
    let stop = || Err("stopped".to_owned());
    assert_eq!(decode(Side::TEST, Picture(b"P3 1 1 255 255 0 0".as_slice().into()), &stop).err().as_deref(), Some("stopped"));
    assert_eq!(decode(Side::TEST, DataAddress::Picture(PICTURE.into()), &stop).err().as_deref(), Some("stopped"));
}

#[test]
fn a_script_is_compared_before_it_is_read() {
    let script = |integrity: Option<&str>, limit| decode(Side::TEST, Script { bytes: b"var a;".as_slice().into(), content_type: "text/javascript".into(),
        fallback: Encoding::UTF8, limit, integrity: integrity.map(Into::into), comparable: true }, &|| Ok(()));
    assert_eq!(script(None, 6).unwrap(), "var a;");
    assert!(script(None, 5).unwrap_err().contains("Decoded text exceeds"));
    let wrong = "sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=";
    assert!(script(Some(wrong), 5).unwrap_err().contains("did not match"));
}

mod bytes {
    use super::*;
    use crate::css::imports::Wanted;
    use crate::image::DecodedImage;
    use crate::wire::{once, wire, Pick, Wire};
    wire!(enum DataAddress<'_> { Picture(address), Font(address) });
    wire!(struct Picture<'_>(bytes));
    wire!(struct Stop { order, reason });
    wire!(struct Packed { body, codings, decoded, packed });
    wire!(struct SvgFile<'_>(bytes));
    wire!(struct SvgPicture<'_>(bytes));
    once!(SvgElements { file, bytes } apart { read } if |read| read.bytes == read.file.len());
    impl SvgElements {
        fn sample(pick: &mut Pick) -> Self {
            let file: Vec<u8> = Wire::any(pick);
            Self { bytes: file.len(), file, read: OnceLock::new() }
        }
    }
    wire!(struct Font<'_> { bytes, part });
    wire!(struct Script<'_> { bytes, content_type, fallback, limit, integrity, comparable });
    wire!(struct SheetFile { bytes, content_type, base, incomplete });
    wire!(struct Sheet<'_> { file, environment, limit, integrity, comparable, inline });
    wire!(struct Wanted { target, environment });
    wire!(struct Imports { wanted, limit });
    wire!(struct Whole { text, events });
    wire!(struct Film { bytes, limits, audio });
    wire!(struct Frame { clip, index });
    wire!(struct Sound { clip, from, count });
    wire!(struct DecodedImage { bitmap, animation, notice });
}

/// The files that fetch for a page, without their tests.
const FETCHERS: [(&str, &str); 9] = [
    ("http.rs", include_str!("http.rs")),
    ("app_images.rs", include_str!("app_images.rs")), ("app_scripts.rs", include_str!("app_scripts.rs")),
    ("app_late_fonts.rs", include_str!("app_late_fonts.rs")), ("app_embedded_video.rs", include_str!("app_embedded_video.rs")),
    ("embedded_video.rs", include_str!("embedded_video.rs")), ("network_media.rs", include_str!("network_media.rs")),
    ("app_svg_sprites.rs", include_str!("app_svg_sprites.rs")), ("app_stylesheets.rs", include_str!("app_stylesheets.rs")),
];

/// A file without the test modules that are written in it.
fn shipped(source: &str) -> String {
    let source = source.replace("\r\n", "\n");
    let (mut shipped, mut rest) = (String::new(), source.as_str());
    while let Some(at) = rest.find("#[cfg(test)]\nmod ") {
        shipped.push_str(&rest[..at]);
        rest = &rest[at + "#[cfg(test)]\n".len()..];
        let line = rest.find('\n').unwrap();
        let end = if rest[..line].ends_with('{') { rest.find("\n}\n").map_or(rest.len(), |end| end + 3) } else { line };
        rest = &rest[end..];
    }
    shipped + rest
}

/// The files that show a film and play its sound. The first part of media.rs
/// is the decoder itself.
#[test]
fn a_file_that_plays_calls_no_decoder() {
    let media = shipped(include_str!("media.rs"));
    let media = media.split_once("\nstruct Job {").unwrap().1.to_owned();
    assert!(media.contains("decode(self.side, Shown {"));
    let device = shipped(include_str!("audio_output.rs"));
    assert!(device.contains("decode(self.side, Sound {"));
    let others = [include_str!("app_media.rs"), include_str!("app_audio.rs"), include_str!("app_embedded_video.rs"),
        include_str!("app_page_media.rs"), include_str!("embedded_video.rs")].map(shipped);
    for source in [media, device].iter().chain(&others) {
        let line = source.lines().find(|line| line.contains(".decode(") || line.contains("Vp8VideoDecoder") || line.contains("Clip::parse"));
        assert_eq!(line, None);
    }
}

#[test]
fn a_file_that_fetches_calls_no_decoder() {
    let decoders = ["decode_asset", "SvgSprite::parse", "SvgPicture::decode", "Font::parse", "decode_script", "integrity::verify",
        "Clip::load", "matroska::load", "image_data::prepare", "image_data::open", "image::decode", "text_codec::decode",
        "decode_stylesheet", "imports::whole", "compression::"];
    for (name, source) in FETCHERS {
        let shipped = shipped(source);
        // The page uses its sheets with this one.
        let shipped = shipped.split("pub(super) fn decode_for_current_document(").next().unwrap();
        for decoder in decoders { assert!(!shipped.contains(decoder), "{name} calls {decoder}"); }
    }
}

#[test]
fn a_stop_reaches_the_orders_of_its_own_page_only() {
    let (own, other) = (Side::new(), Side::new());
    let order = Number::keep(own, Halt::default());
    let reason = || order.with(|halt| halt.0.get().cloned());
    Stop { order: order.number(), reason: "other".into() }.send(other);
    assert_eq!(reason(), None);
    Stop { order: order.number(), reason: "own".into() }.send(own);
    assert_eq!(reason().as_deref(), Some("own"));
}
