//! Lines that break inside of a word keep each character of the reader whole.
use super::*;
use crate::fonts::Book;

/// Every letter and mark takes 6 pixels.
fn fonts() -> Book {
    let letters: Vec<(u32, u32)> = [0x65, 0x78, 0x301, 0x65e5, 0x6708].into_iter().chain(0x1f1e6..=0x1f1ff).map(|code| (code, 4)).collect();
    let mut fonts = Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    fonts
}

fn lines(body: &str, style: &str, width: i32, fonts: Option<&Book>) -> Vec<String> {
    let doc = crate::html::parse(&format!("<style>html,body{{margin:0}}div{{font:10px/20px One;width:{width}px;{style}}}</style><body><div>{body}</div>"));
    let (images, controls) = (HashMap::new(), HashMap::new());
    let page = match fonts {
        Some(fonts) => build_viewport_with_fonts(&doc, 400, 400, 1.0, &images, &controls, None, fonts),
        None => build_viewport(&doc, 400, 400, 1.0, &images, &controls),
    };
    let mut lines: Vec<(i32, String)> = Vec::new();
    for run in &page.runs {
        match lines.last_mut().filter(|line| line.0 == run.y) { Some(line) => line.1.push_str(&run.text), None => lines.push((run.y, run.text.clone())) }
    }
    lines.into_iter().map(|line| line.1).filter(|line| !line.is_empty()).collect()
}

const GERMANY: &str = "\u{1f1e9}\u{1f1ea}";
const FRANCE: &str = "\u{1f1eb}\u{1f1f7}";

#[test]
fn a_line_ends_before_a_whole_flag_or_letter() {
    let fonts = fonts();
    for style in ["", "white-space:pre-wrap", "white-space:break-spaces"] {
        // Two letters fit, and three do not.
        assert_eq!(lines(&format!("日{GERMANY}{FRANCE}"), style, 15, Some(&fonts)), ["日", GERMANY, FRANCE], "{style}");
        assert_eq!(lines("日月日", style, 15, Some(&fonts)), ["日月", "日"], "{style}");
        assert_eq!(lines("日e\u{301}日", style, 15, Some(&fonts)), ["日e\u{301}", "日"], "{style}");
    }
}

#[test]
fn a_character_wider_than_its_line_stays_whole() {
    let fonts = fonts();
    for style in ["", "white-space:pre-wrap"] {
        assert_eq!(lines(&format!("{GERMANY}{FRANCE}日"), style, 7, Some(&fonts)), [GERMANY, FRANCE, "日"], "{style}");
        assert_eq!(lines(&format!("x {GERMANY}日"), style, 7, Some(&fonts)).last().map(String::as_str), Some("日"), "{style}");
    }
}

#[test]
fn a_mark_in_another_element_stays_with_its_letter() {
    let fonts = fonts();
    for style in ["", "white-space:pre-wrap"] {
        assert_eq!(lines("日e<b>\u{301}日</b>", style, 18, Some(&fonts)), ["日e\u{301}", "日"], "{style}");
        // A letter there still begins a line.
        assert_eq!(lines("日e<b>日日</b>", style, 15, Some(&fonts)), ["日e", "日日"], "{style}");
    }
}

#[test]
fn text_without_a_font_breaks_at_the_same_places() {
    let step = GLYPH_ADVANCE;
    for style in ["", "white-space:pre-wrap"] {
        assert_eq!(lines("日月日", style, step * 2 + 2, None), ["日月", "日"], "{style}");
        // Every code point takes a cell here, a mark too.
        for whole in [GERMANY, "e\u{301}"] { assert_eq!(lines(&format!("日{whole}"), style, step * 2 + 2, None), ["日", whole], "{style}"); }
    }
}
