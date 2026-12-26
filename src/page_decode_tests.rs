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
    let bytes = decode(DataAddress::Picture(PICTURE), &go);
    let direct = crate::image_data::prepare(PICTURE).and_then(|data| data.bytes(&go));
    assert_eq!(bytes, direct);
    let ppm = b"P3 1 1 255 255 0 0";
    assert_eq!(decode(Picture(ppm), &go).unwrap().bitmap.pixels, image::decode_asset_checked(ppm, &go).unwrap().bitmap.pixels);
    assert_eq!(decode(Picture(b"none"), &go).err(), image::decode_asset_checked(b"none", &go).err());
    assert_eq!(decode(Font { bytes: b"none", part: None }, &go).err(), font::Font::parse_named(b"none", None).err());
    let film = Film { bytes: b"none".to_vec(), limits: media::Limits::default(), audio: None };
    assert_eq!(decode(film, &go).err(), media::Clip::load(b"none".to_vec(), media::Limits::default(), &go).err());
    assert_eq!(seen(), ["DataAddress on page-decode", "Picture on page-decode", "Picture on page-decode", "Font on page-decode", "Film on page-decode"]);
}

#[test]
fn a_stop_ends_an_order_with_its_reason() {
    let stop = || Err("stopped".to_owned());
    assert_eq!(decode(Picture(b"P3 1 1 255 255 0 0"), &stop).err().as_deref(), Some("stopped"));
    assert_eq!(decode(DataAddress::Picture(PICTURE), &stop).err().as_deref(), Some("stopped"));
}

#[test]
fn a_script_is_compared_before_it_is_read() {
    let script = |integrity, limit| decode(Script { bytes: b"var a;", content_type: "text/javascript", fallback: Encoding::UTF8,
        limit, integrity, comparable: true }, &|| Ok(()));
    assert_eq!(script(None, 6).unwrap(), "var a;");
    assert!(script(None, 5).unwrap_err().contains("Decoded text exceeds"));
    let wrong = "sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=";
    assert!(script(Some(wrong), 5).unwrap_err().contains("did not match"));
}

/// The files that fetch for a page, without their tests.
const FETCHERS: [(&str, &str); 7] = [
    ("app_images.rs", include_str!("app_images.rs")), ("app_scripts.rs", include_str!("app_scripts.rs")),
    ("app_late_fonts.rs", include_str!("app_late_fonts.rs")), ("app_embedded_video.rs", include_str!("app_embedded_video.rs")),
    ("embedded_video.rs", include_str!("embedded_video.rs")), ("network_media.rs", include_str!("network_media.rs")),
    ("app_svg_sprites.rs", include_str!("app_svg_sprites.rs")),
];

#[test]
fn a_file_that_fetches_calls_no_decoder() {
    let decoders = ["decode_asset", "SvgSprite::parse", "SvgPicture::decode", "Font::parse", "decode_script", "integrity::verify",
        "Clip::load", "matroska::load", "image_data::prepare", "image_data::open", "image::decode", "text_codec::decode"];
    for (name, source) in FETCHERS {
        let source = source.replace("\r\n", "\n");
        let (mut shipped, mut rest) = (String::new(), source.as_str());
        // Leave out the test modules that are written in the file.
        while let Some(at) = rest.find("#[cfg(test)]\nmod ") {
            shipped.push_str(&rest[..at]);
            rest = &rest[at + "#[cfg(test)]\n".len()..];
            let line = rest.find('\n').unwrap();
            let end = if rest[..line].ends_with('{') { rest.find("\n}\n").map_or(rest.len(), |end| end + 3) } else { line };
            rest = &rest[end..];
        }
        shipped.push_str(rest);
        for decoder in decoders { assert!(!shipped.contains(decoder), "{name} calls {decoder}"); }
    }
}
