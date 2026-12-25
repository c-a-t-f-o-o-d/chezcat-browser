use super::*;
use crate::font::tests::{fixture_font, fixture_woff2};

struct Folder(std::path::PathBuf);
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn load(name: &str, source: &str, options: LoadOptions) -> Loaded {
    let folder = Folder(std::env::temp_dir().join(format!("chezcat-page-fonts-{name}-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("file.ttf"), fixture_font()).unwrap();
    let page = folder.0.join("page.html");
    std::fs::write(&page, source).unwrap();
    super::super::local_with_options(&navigation::explicit(&page).unwrap(), options).unwrap()
}

fn encoded(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes.chunks(3).flat_map(|part| {
        let word = part.iter().enumerate().fold(0u32, |word, (at, byte)| word | u32::from(*byte) << (16 - 8 * at));
        (0..4).map(move |at| if at <= part.len() { char::from(LETTERS[(word >> (18 - 6 * at)) as usize & 63]) } else { '=' })
    }).collect()
}

/// The families of the page that have a font.
fn families(loaded: &Loaded, names: &[&str]) -> Vec<String> {
    names.iter().filter(|name| {
        loaded.fonts.select(&[(**name).into()], 400, false).is_some_and(|face| face.family == **name)
    }).map(|name| (*name).to_owned()).collect()
}

fn text(names: &[&str]) -> String { names.iter().map(|name| format!("<p style='font-family:{name}'>AV</p>")).collect() }

#[test]
fn fonts_in_data_addresses_are_used_without_a_request() {
    let names = ["One", "Same", "Two", "Hex", "Second", "Bad", "Empty", "Html"];
    let (one, two) = (encoded(&fixture_font()), encoded(&fixture_woff2()));
    let hex: String = fixture_font().iter().map(|byte| format!("%{byte:02x}")).collect();
    let source = format!("<style>
        @font-face{{font-family:One;src:url(data:font/ttf;base64,{one})}}
        @font-face{{font-family:Same;src:url('data:font/ttf;base64,{one}')}}
        @font-face{{font-family:Two;src:url(\"DATA:application/octet-stream;charset=x;base64,{two}\") format('woff2')}}
        @font-face{{font-family:Hex;src:url(data:,{hex})}}
        @font-face{{font-family:Second;src:url(data:font/ttf;base64,AAEAAA==),url(data:font/ttf;base64,{one})}}
        @font-face{{font-family:Bad;src:url(data:font/ttf;base64,AAEAAA==)}}
        @font-face{{font-family:Empty;src:url(data:font/ttf)}}
        @font-face{{font-family:Html;src:url(data:font/ttf;base64,{one}) format('svg')}}
        </style>{}", text(&names));
    let loaded = load("data", &source, LoadOptions::default());
    assert_eq!(families(&loaded, &names), ["One", "Same", "Two", "Hex", "Second"], "{:?}", loaded.events);
    let font = |name: &str| loaded.fonts.select(&[name.into()], 400, false).unwrap().font.clone();
    // The same address is read once, also as a second source.
    assert!(Arc::ptr_eq(&font("One"), &font("Same")) && Arc::ptr_eq(&font("One"), &font("Second")));
    assert_eq!(font("Hex").contours(3), font("Two").contours(3));
    assert!(loaded.events.iter().any(|event| event.contains("comma")), "{:?}", loaded.events);
}

#[test]
fn a_policy_has_to_allow_fonts_in_data_addresses() {
    let one = encoded(&fixture_font());
    for (policy, allowed) in [
        ("", true), ("font-src data:", true), ("default-src data: 'unsafe-inline'", true), ("font-src 'self' data:; default-src 'none'; style-src 'unsafe-inline'", true), ("img-src 'none'", true),
        ("font-src 'self'", false), ("font-src *", false), ("font-src 'none'", false), ("font-src https:", false), ("default-src 'self' 'unsafe-inline'", false), ("font-src 'none'; default-src data: 'unsafe-inline'", false),
    ] {
        let source = format!("<meta http-equiv=Content-Security-Policy content=\"{policy}\"><style>@font-face{{font-family:One;src:url(data:font/ttf;base64,{one})}}</style>{}", text(&["One"]));
        let loaded = load("policy", &source, LoadOptions::default());
        assert_eq!(!families(&loaded, &["One"]).is_empty(), allowed, "{policy}: {:?}", loaded.events);
        assert_eq!(loaded.events.iter().any(|event| event.contains("blocked this embedded font")), !allowed, "{policy}");
    }
}

#[test]
fn font_faces_in_conditions_follow_the_window() {
    let names = ["Top", "Wide", "Narrow", "Print", "Layer", "Both", "Never"];
    let source = format!("<style>
        @font-face{{font-family:Top;src:url(file.ttf)}}
        @media (min-width:600px){{@font-face{{font-family:Wide;src:url(file.ttf)}}@media (max-width:400px){{@font-face{{font-family:Never;src:url(file.ttf)}}}}}}
        @media (max-width:599px){{p{{color:red}}/* }} */@font-face/**/{{font-family:Narrow;src:url(file.ttf)}}}}
        @media print{{@font-face{{font-family:Print;src:url(file.ttf)}}}}
        @layer base{{@font-face{{font-family:Layer;src:url(file.ttf)}}}}
        @media screen{{@layer base{{@font-face{{font-family:Both;src:url(file.ttf)}}}}}}
        </style>{}", text(&names));
    for (width, expected) in [(800, ["Top", "Wide", "Layer", "Both"]), (500, ["Top", "Narrow", "Layer", "Both"])] {
        let options = LoadOptions { media_environment: Some(css::MediaEnvironment::desktop_viewport(width, 600, 1.0)), ..LoadOptions::default() };
        assert_eq!(families(&load("media", &source, options), &names), expected, "{width}");
    }
}
