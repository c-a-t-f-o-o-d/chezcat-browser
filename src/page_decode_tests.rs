//! Which decoder ran, on which thread, and that no other caller has one.
use super::*;
use std::cell::RefCell;

thread_local! { static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }

/// Keeps the kind of an order and its thread for the thread that waits.
pub(super) fn note<O>(decoder: &std::thread::Thread) {
    assert_ne!(decoder.id(), std::thread::current().id());
    let kind = std::any::type_name::<O>().split('<').next().unwrap().rsplit("::").next().unwrap();
    SEEN.with(|seen| seen.borrow_mut().push(format!("{kind} on {}", decoder.name().unwrap_or("?"))));
}

/// The orders of this thread since the last call.
pub(crate) fn seen() -> Vec<String> { SEEN.with(|seen| std::mem::take(&mut *seen.borrow_mut())) }

const PICTURE: &str = "data:image/x-portable-pixmap,P3%201%201%20255%20255%200%200";

#[test]
fn an_order_gives_the_result_of_its_decoder() {
    let go = || Ok(());
    let bytes = decode(DataAddress::Picture(PICTURE.into()), &go);
    let direct = crate::image_data::prepare(PICTURE).and_then(|data| data.bytes(&go));
    assert_eq!(bytes, direct);
    let ppm = b"P3 1 1 255 255 0 0".as_slice();
    assert_eq!(decode(Picture(ppm.into()), &go).unwrap().bitmap.pixels, image::decode_asset_checked(ppm, &go).unwrap().bitmap.pixels);
    assert_eq!(decode(Picture(b"none".as_slice().into()), &go).err(), image::decode_asset_checked(b"none", &go).err());
    assert_eq!(decode(Font { bytes: b"none".as_slice().into(), part: None }, &go).err(), font::Font::parse_named(b"none", None).err());
    let film = Film { bytes: b"none".to_vec(), limits: media::Limits::default(), audio: None };
    assert_eq!(decode(film, &go).err(), media::Clip::load(b"none".to_vec(), media::Limits::default(), &go).err());
    assert_eq!(seen(), ["DataAddress on page-decode", "Picture on page-decode", "Picture on page-decode", "Font on page-decode", "Film on page-decode"]);
}

const SCENE: &[u8] = include_bytes!("../tools/fixtures/scene-intra.ivf");
const TONE: &[u8] = include_bytes!("../tools/fixtures/original-tone.wav");

fn sound() -> Arc<audio::Clip> { Arc::new(audio::Clip::parse(TONE.to_vec(), audio::Limits::default(), &|| Ok(())).unwrap()) }

#[test]
fn a_film_that_plays_gets_its_frames_and_samples_from_the_page_side() {
    let go = || Ok(());
    let film = Film { bytes: SCENE.to_vec(), limits: media::Limits::default(), audio: None };
    let (asset, _) = decode(film, &go).unwrap();
    let clip = asset.clip;
    assert!(clip.frame_count() > 1);
    for index in 0..clip.frame_count() {
        let shown = decode(Frame { clip: clip.clone(), index }, &go).unwrap();
        assert_eq!(shown.pixels, clip.decode(index, &go).unwrap().pixels);
    }
    let past = clip.frame_count();
    let error = decode(Frame { clip: clip.clone(), index: past }, &go).err();
    assert!(error.is_some() && error == clip.decode(past, &go).err());
    let sound = sound();
    for (from, count) in [(0, 4096), (sound.frames - 7, 4096), (sound.frames, 1), (sound.frames + 1, 1), (0, usize::MAX)] {
        assert_eq!(decode(Sound { clip: sound.clone(), from, count }, &go), sound.decode(from, count, &go));
    }
    let seen = seen();
    assert_eq!(seen.iter().filter(|kind| *kind == "Frame on page-decode").count(), past + 1);
    assert_eq!(seen.iter().filter(|kind| *kind == "Sound on page-decode").count(), 5);
}

#[test]
fn a_stop_ends_a_frame_and_samples_while_they_are_decoded() {
    let go = || Ok(());
    let film = Film { bytes: SCENE.to_vec(), limits: media::Limits::default(), audio: None };
    let clip = decode(film, &go).unwrap().0.clip;
    // The first question comes before any work, the last one inside of the codec.
    for after in [0, 1, 3] {
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let stop = || if asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= after { Err("stopped".to_owned()) } else { Ok(()) };
        let error = decode(Frame { clip: clip.clone(), index: 1 }, &stop).err().unwrap();
        assert_eq!(error, if after < 3 { "stopped" } else { "Video frame 1: stopped" });
        asked.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(decode(Sound { clip: sound(), from: 0, count: 4096 }, &stop).err().as_deref(), Some("stopped"));
    }
}

fn css(text: &str, name: &str) -> SheetFile {
    let base = crate::navigation::address(&format!("https://sheets.test/{name}"), &Location::home()).unwrap();
    SheetFile { bytes: text.as_bytes().to_vec(), content_type: "text/css".into(), base }
}

fn sheet(file: &SheetFile, limit: usize) -> Sheet<'_> {
    Sheet { file: Cow::Borrowed(file), environment: Encoding::UTF8, limit, integrity: None, comparable: true }
}

#[test]
fn the_page_side_asks_for_the_sheets_that_a_sheet_imports() {
    let main = css("@import 'one.css';@import 'none.css';a{left:0}", "main.css");
    let own = std::thread::current().id();
    let mut asked = Vec::new();
    let _ = seen();
    let whole = sheet(&main, 1000).whole(&mut |question| {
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
        let whole = sheet(&file, limit).whole(none, &|| Ok(())).unwrap();
        assert_eq!((whole.text, whole.events), (Ok(None), Vec::new()));
    }
}

#[test]
fn a_sheet_ends_with_the_reason_of_its_refusal() {
    let main = css("@import 'one.css';@import 'two.css';", "main.css");
    let go = || Ok(());
    let text = |fetch: &mut dyn FnMut(&Imports) -> Files| sheet(&main, 60).whole(fetch, &go).unwrap().text;
    assert_eq!(text(&mut |_| Err("stopped".into())), Err("stopped".into()));
    // Fewer or more answers than questions belong to no sheet.
    for count in [0, 1, 3] { assert!(text(&mut |_| Ok((0..count).map(|_| Ok(css("", "a.css"))).collect())).is_err()); }
    // One import fits alone, but not with the other.
    assert!(text(&mut |_| Ok(vec![Ok(css("a{left:0px}  ", "one.css")), Ok(css("b{left:0px}  ", "two.css"))])).unwrap_err().contains("byte allowance"));
    let wrong = Some("sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=".into());
    let error = Sheet { integrity: wrong, ..sheet(&main, 60) }.whole(&mut |_| panic!("the bytes are wrong"), &go).err().unwrap();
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

#[test]
fn a_stop_ends_an_order_with_its_reason() {
    let stop = || Err("stopped".to_owned());
    assert_eq!(decode(Picture(b"P3 1 1 255 255 0 0".as_slice().into()), &stop).err().as_deref(), Some("stopped"));
    assert_eq!(decode(DataAddress::Picture(PICTURE.into()), &stop).err().as_deref(), Some("stopped"));
}

#[test]
fn a_script_is_compared_before_it_is_read() {
    let script = |integrity: Option<&str>, limit| decode(Script { bytes: b"var a;".as_slice().into(), content_type: "text/javascript".into(),
        fallback: Encoding::UTF8, limit, integrity: integrity.map(Into::into), comparable: true }, &|| Ok(()));
    assert_eq!(script(None, 6).unwrap(), "var a;");
    assert!(script(None, 5).unwrap_err().contains("Decoded text exceeds"));
    let wrong = "sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=";
    assert!(script(Some(wrong), 5).unwrap_err().contains("did not match"));
}

mod bytes {
    use super::*;
    use crate::css::imports::Wanted;
    use crate::font::Font as Program;
    use crate::image::DecodedImage;
    use crate::wire::{by_number, wire};
    wire!(enum DataAddress<'_> { Picture(address), Font(address) });
    wire!(struct Picture<'_>(bytes));
    wire!(struct SvgFile<'_>(bytes));
    wire!(struct SvgPicture<'_>(bytes));
    wire!(struct Font<'_> { bytes, part });
    wire!(struct Script<'_> { bytes, content_type, fallback, limit, integrity, comparable });
    wire!(struct SheetFile { bytes, content_type, base });
    wire!(struct Sheet<'_> { file, environment, limit, integrity, comparable });
    wire!(struct Wanted { target, environment });
    wire!(struct Imports { wanted, limit });
    wire!(struct Whole { text, events });
    wire!(struct Film { bytes, limits, audio });
    wire!(struct Frame { clip, index });
    wire!(struct Sound { clip, from, count });
    wire!(struct DecodedImage { bitmap, animation, notice });
    by_number!(Program, Program::parse(&crate::font::tests::fixture_font()).unwrap());
}

/// The files that fetch for a page, without their tests.
const FETCHERS: [(&str, &str); 8] = [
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
    assert!(media.contains("decode(Shown {"));
    let device = shipped(include_str!("audio_output.rs"));
    assert!(device.contains("decode(Sound {"));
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
        "decode_stylesheet", "imports::whole"];
    for (name, source) in FETCHERS {
        let shipped = shipped(source);
        // The page uses its sheets with this one.
        let shipped = shipped.split("pub(super) fn decode_for_current_document(").next().unwrap();
        for decoder in decoders { assert!(!shipped.contains(decoder), "{name} calls {decoder}"); }
    }
}
