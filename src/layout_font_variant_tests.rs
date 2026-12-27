//! Pages with small capitals and other variants of a font.
use super::*;
use crate::font::tests::fixture_font_with;
use crate::fonts::Book;

fn page(body: &str, width: i32) -> Layout {
    let mut fonts = Book::empty();
    let file = fixture_font_with(&[(0x61, 4), (0xdf, 4), (0x53, 2), (0x69, 4), (0x49, 4), (0x130, 2)], Vec::new());
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&file).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<style>body{{margin:0;font:100px/120px One}}</style><body>{body}</body>"));
    build_viewport_with_fonts(&doc, width, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts)
}

/// The text of each run with the edges of its characters.
fn seen(layout: &Layout) -> Vec<(String, Vec<i32>)> {
    layout.runs.iter().map(|run| (run.text.to_string(), (0..=run.text.chars().count()).map(|at| run.x + run.character_x(at)).collect())).collect()
}
fn run(text: &str, edges: &[i32]) -> (String, Vec<i32>) { (text.into(), edges.to_vec()) }

#[test]
fn made_capitals_keep_the_text_of_the_page() {
    let usual = page("<p id=a style='margin:0'>a\u{df}A</p>", 600);
    assert_eq!(seen(&usual), [run("a\u{df}A", &[0, 60, 120, 188])]);
    for style in ["font-variant:small-caps", "font-variant-caps:small-caps", "font:small-caps 100px/120px One"] {
        let small = page(&format!("<p style='margin:0;{style}'>a\u{df}A</p>"), 600);
        assert_eq!(seen(&small), [run("a\u{df}A", &[0, 48, 143, 211])], "{style}");
        assert_eq!((small.height, small.runs[0].y), (usual.height, usual.runs[0].y), "{style}");
    }
    let refused = page("<p style='margin:0;font-variant:small-caps;font-synthesis-small-caps:none'>a\u{df}A</p>", 600);
    assert_eq!(seen(&refused), seen(&usual));
}

#[test]
fn lines_and_boxes_have_the_width_of_the_capitals() {
    let text = |style: &str| seen(&page(&format!("<div style='display:inline-block;{style}'>aa</div><span>A</span>"), 600)).last().unwrap().1[0];
    assert_eq!([text(""), text("font-variant:small-caps")], [120, 95]);
    // Four letters of 47.6 pixels and a space fit where the usual ones do not.
    let lines = |style: &str| page(&format!("<p style='margin:0;width:225px;{style}'>aa aa</p>"), 600).height / 120;
    assert_eq!([lines(""), lines("font-variant:small-caps")], [2, 1]);
}

#[test]
fn an_element_inside_can_have_its_usual_letters_again() {
    let seen = seen(&page("<p style='margin:0;font-variant:small-caps'>a<b style='font-weight:400;font-variant:normal'>a</b>a</p>", 600));
    assert_eq!(seen, [run("a", &[0, 48]), run("a", &[48, 108]), run("a", &[108, 156])]);
}

#[test]
fn the_language_of_the_page_chooses_the_capitals() {
    // The dotted capital is 47.6 pixels wide, and the one without a dot 42.
    let width = |language: &str| seen(&page(&format!("<p lang={language} style='margin:0;font-variant:small-caps'>i</p>"), 600))[0].1[1];
    assert_eq!(["en", "tr", "tr-CY", "az", "crh", "gag", "de"].map(width), [42, 48, 48, 48, 48, 48, 42]);
}
