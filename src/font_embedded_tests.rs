//! SVG files whose text uses a font that the file carries. A capital V of the
//! font advances 680 of 1000 units and has a gap between its two arms.
use crate::image::{decode, decode_asset_checked, decode_checked, Bitmap};

fn percent(bytes: &[u8]) -> String { bytes.iter().map(|byte| format!("%{byte:02X}")).collect() }
fn sfnt() -> Vec<u8> { crate::font::tests::fixture_font() }
fn face(source: &str) -> String { format!("@font-face{{font-family:Drawn;src:{source}}}") }
fn embedded() -> String { face(&format!("url(data:font/ttf;base64,{})", crate::csp::base64(&sfnt()))) }

fn file(style: &str, body: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'>{style}<g font-family='Drawn,serif'>{body}</g></svg>")
}
fn draw(style: &str, body: &str) -> Bitmap {
    let source = file(style, body);
    decode(source.as_bytes()).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn is_v(image: &Bitmap, x: f64, y: f64) -> bool {
    let at = |dx: f64, dy: f64| image.pixels[(y - dy) as usize * image.width + (x + dx) as usize] >> 24;
    at(5., 67.) == 255 && at(12., 67.) == 255 && at(34., 67.) == 0 && at(-3., 67.) == 0 && at(9., 72.) == 0
}
const TEXT: &str = "<text x='10' y='100'>VV</text>";

#[test]
fn svg_file_text_uses_the_font_of_the_file() {
    assert!(percent(&sfnt()).len() > 2048);
    let plain = draw("", TEXT);
    assert!(!is_v(&plain, 78., 100.));
    let woff = crate::font::tests::fixture_woff();
    for source in [
        embedded(),
        face(&format!("url('data:application/octet-stream,{}') format('truetype')", percent(&sfnt()))),
        face(&format!("url(DATA:font/woff;base64,{}) format(woff)", crate::csp::base64(&woff))),
        face(&format!("url(data:font/woff2;base64,{}) format(woff2)", crate::csp::base64(&crate::font::fixture_woff2()))),
        // Outside addresses, unknown formats and damaged data are passed over.
        face(&format!("url(other.ttf), url(data:font/woff2;base64,AAAA) format('woff2'), url(data:font/ttf;base64,AAAA), url(data:font/ttf;base64,{})", crate::csp::base64(&sfnt()))),
    ] {
        let image = draw(&format!("<style>{source}</style>"), TEXT);
        assert!(is_v(&image, 10., 100.) && is_v(&image, 78., 100.), "{}", &source[..90]);
    }
}

#[test]
fn svg_file_fonts_that_do_not_apply_change_nothing() {
    let plain = draw("", TEXT);
    let font = crate::csp::base64(&sfnt());
    for style in [
        format!("<style media='print'>{}</style>", embedded()),
        format!("<style type='text/other'>{}</style>", embedded()),
        format!("<style>{}</style>", embedded().replace("Drawn", "Unused")),
        format!("<style>{}</style>", face("url(other.ttf)")),
        format!("<style>{}</style>", face("url(data:font/ttf;base64,AAAA)")),
        format!("<style>{}</style>", face(&format!("url(data:font/ttf;base64,{font}) tech(color-colrv1)"))),
        format!("<style>{}</style>", embedded().replace("}", ";unicode-range:U+41}")),
    ] {
        assert!(draw(&style, TEXT).pixels == plain.pixels, "{}", &style[..60]);
    }
}

#[test]
fn svg_file_fonts_reach_html_inside_of_the_file() {
    let body = "<foreignObject x='10' width='300' height='200'><p xmlns='http://www.w3.org/1999/xhtml' style='margin:0;line-height:120px;color:black'>VV</p></foreignObject>";
    let (plain, own) = (draw("", body), draw(&format!("<style>{}</style>", embedded()), body));
    let edges = |image: &Bitmap| {
        let columns: Vec<usize> = (0..image.width).filter(|x| (0..image.height).any(|y| image.pixels[y * image.width + x] >> 24 > 128)).collect();
        (columns[0], columns[columns.len() - 1])
    };
    let expected = edges(&draw(&format!("<style>{}</style>", embedded()), TEXT));
    let found = edges(&own);
    assert!(found.0.abs_diff(expected.0) <= 1 && found.1.abs_diff(expected.1) <= 1, "{found:?} {expected:?}");
    assert_ne!(edges(&plain), found);
}

#[test]
fn svg_file_fonts_stay_for_every_frame() {
    let source = file(&format!("<style>{}</style>", embedded()), "<text x='10' y='100'>VV<animate attributeName='x' values='10;110' calcMode='discrete' dur='2s'/></text>");
    let image = decode_asset_checked(source.as_bytes(), &|| Ok(())).unwrap();
    let animation = image.animation.expect("It moves");
    let film = animation.film.as_ref().unwrap();
    let timeline = std::cell::RefCell::new(None);
    for (time, x) in [(0., 10.), (1., 110.), (2., 10.)] {
        let frame = film.frame(time, &timeline, &|| Ok(())).unwrap();
        assert!(is_v(&frame, x, 100.) && is_v(&frame, x + 68., 100.), "{time}");
    }
}

#[test]
fn svg_file_fonts_stop_with_the_drawing() {
    let source = file(&format!("<style>{}</style>", embedded()), TEXT);
    let calls = std::cell::Cell::new(0);
    let count = || { calls.set(calls.get() + 1); Ok(()) };
    decode_checked(source.as_bytes(), &count).unwrap();
    // Wherever the drawing is asked to stop, the reason is reported.
    for last in 0..calls.get() {
        let seen = std::cell::Cell::new(0);
        let stop = || { seen.set(seen.get() + 1); if seen.get() > last { Err(String::from("stopped")) } else { Ok(()) } };
        assert_eq!(decode_checked(source.as_bytes(), &stop).err().as_deref(), Some("stopped"), "{last}");
    }
}

#[test]
fn only_embedded_fonts_have_long_addresses() {
    let faces = |source: String| crate::css::font_faces_with_limits(&source, crate::css::StylesheetLimits::default());
    let found = faces(face(&format!("url(data:font/ttf,{})", percent(&sfnt()))));
    assert!(found[0].error.is_none() && found[0].sources.len() == 1);
    assert!(faces(face(&format!("url({}.ttf)", "a".repeat(2_100))))[0].error.is_some());
}

#[test]
fn svg_file_text_has_the_size_of_its_rule() {
    let draw = |size: u32, rule: &str| {
        let style = format!("<style>{}</style>", embedded().replace("}", &format!(";{rule}}}")));
        decode(file(&style, TEXT).replace("font-size='100'", &format!("font-size='{size}'")).as_bytes()).unwrap()
    };
    assert!(draw(50, "size-adjust:200%").pixels == draw(100, "").pixels);
    assert!(draw(50, "size-adjust:200%").pixels != draw(50, "").pixels);
}
