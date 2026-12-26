//! Pages in old and small scripts with a font of their own.
use super::super::*;
use crate::font::layout::tests::{ligatures, lookup, table};
use crate::font::tests::fixture_font_with;
use crate::script_geometry::Geometry;
use std::sync::Arc;

/// Old Italic, Old South Arabian (with a ligature), Avestan and Bamum letters, and marks.
const MAP: [(u32, u32); 11] = [(0x10a62, 2), (0x10a63, 4), (0x10300, 6), (0x10301, 3), (0x10a60, 6), (0x10a61, 3), (0x10b31, 2), (0x10b00, 4), (0xa6a0, 2), (0xa6a1, 4), (0xa6f0, 5)];

fn app(markup: &str) -> App {
    // The letters of both scripts have a ligature.
    let script = if markup.contains('\u{10a62}') { b"sarb" } else { b"avst" };
    let rules = vec![(*b"GSUB", table(script, &[(b"liga", &[0])], vec![lookup(4, 0, vec![ligatures(&[(2, &[(&[4], 7)])])])]))];
    let mut app = App::new();
    app.base_fonts.add("Old".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&MAP, rules)).unwrap())).unwrap();
    app.fonts = app.base_fonts.clone();
    app.resize(612, 420);
    app.document = html::parse(&format!("<!DOCTYPE html><style>body{{margin:0;font:40px/60px Old}}p{{margin:0;width:600px}}</style><body>{markup}"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The rows of the first line of the page, 600 pixels wide.
fn rows(app: &mut App) -> Vec<Vec<u32>> {
    let top = app.content_top() as usize;
    let canvas = app.draw();
    (top..top + 60).map(|y| canvas.pixels[y * canvas.width..][..600].to_vec()).collect()
}

#[test]
fn a_line_against_the_usual_direction_is_the_mirror_of_the_other() {
    for (text, usual) in [("\u{10300}\u{10301}\u{10300}", "ltr"), ("\u{10a60}\u{10a61}\u{10a61}", "rtl")] {
        let [right, left] = ["ltr", "rtl"].map(|direction| rows(&mut app(&format!("<p dir={direction}><bdo dir={direction}>{text}</bdo></p>"))));
        let mirrored: Vec<Vec<u32>> = right.iter().map(|row| row.iter().rev().copied().collect()).collect();
        assert!(right.iter().flatten().any(|pixel| *pixel != right[0][300]) && left != right);
        assert!(left == mirrored, "{text:?}");
        // Without a direction of its own, the text has the one of its script.
        let own = rows(&mut app(&format!("<p dir={usual}>{text}</p>")));
        assert!(own == if usual == "ltr" { right } else { left }, "{text:?}");
    }
}

#[test]
fn scripts_and_pointer_find_the_letters_of_old_scripts() {
    // A ligature from right to left, marks, and a line against its direction.
    for (markup, letters, order) in [
        ("<p dir=rtl>\u{10b31}\u{10b00}\u{10b31}</p>", 3, -1), ("<p>\u{a6a0}\u{a6f0}\u{a6a1}\u{a6f0}</p>", 2, 1), ("<p><bdo dir=rtl>\u{10300}\u{10301}</bdo></p>", 2, -1),
    ] {
        let mut app = app(markup);
        let node = app.page.runs[0].node;
        let html::NodeKind::Text(text) = &app.document.nodes[node].kind else { panic!("{markup}") };
        let text: Vec<char> = text.chars().collect();
        let starts: Vec<usize> = crate::text_graphemes::starts(&text).chain([text.len()]).collect();
        assert_eq!(starts.len(), letters + 1, "{markup}");
        let units = |count: usize| text[..count].iter().map(|character| character.len_utf16()).sum::<usize>();
        let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), 1.0, &HashMap::new(), HashMap::new(), &app.fonts);
        let mut places = Vec::new();
        for pair in starts.windows(2) {
            let rects = geometry.text_rects(&app.document, &app.forms, node, [units(pair[0]), units(pair[1])], &mut 1_000_000, &mut 1_000_000).unwrap();
            assert_eq!(rects.len(), 1, "{markup} {pair:?}");
            let [left, top, width, height] = rects[0];
            places.push(left);
            let y = app.content_top() + (top + height / 2.) as i32;
            app.end_series();
            app.pointer_down((left + 2.) as i32, y, false);
            app.pointer_move((left + width - 2.) as i32, y, true);
            app.pointer_up((left + width - 2.) as i32, y);
            assert_eq!(app.selected_text(), text[pair[0]..pair[1]].iter().collect::<String>(), "{markup} {pair:?}");
        }
        assert!(places.windows(2).all(|pair| (pair[1] - pair[0]) * f64::from(order) > 0.), "{markup} {places:?}");
    }
}

#[test]
fn a_box_is_as_wide_as_a_ligature_against_its_direction() {
    for space in ["normal", "pre", "pre-wrap"] {
        for direction in ["ltr", "rtl"] {
            let app = app(&format!("<div style='display:inline-block;white-space:{space}'><bdo dir={direction}>\u{10a62}\u{10a63}</bdo></div>"));
            let widths: Vec<i32> = app.page.runs.iter().map(|run| run.width()).collect();
            // The ligature is 28 pixels wide, and the letters alone are 51.
            assert_eq!(widths, [28], "{space} {direction}");
            let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), 1.0, &HashMap::new(), HashMap::new(), &app.fonts);
            let node = (0..app.document.nodes.len()).find(|&node| matches!(&app.document.nodes[node].kind, html::NodeKind::Element { tag, .. } if tag == "div")).unwrap();
            let area = geometry.bounding_rect(&app.document, &app.forms, node, &mut 1_000_000, &mut 1_000_000).unwrap();
            assert_eq!(area[2], 28., "{space} {direction}");
        }
    }
}

#[test]
fn narrow_lines_keep_marks_with_their_letters() {
    let app = app("<p style='width:30px;overflow-wrap:anywhere'>\u{a6a0}\u{a6f0}\u{a6a1}\u{a6f0}\u{a6a0}</p>");
    assert_eq!(app.page.runs.iter().map(|run| run.text.as_str()).collect::<Vec<_>>(), ["\u{a6a0}\u{a6f0}", "\u{a6a1}\u{a6f0}", "\u{a6a0}"]);
}
