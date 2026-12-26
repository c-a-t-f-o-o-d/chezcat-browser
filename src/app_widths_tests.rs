//! Pages with Chinese and Japanese signs in a font that can halve them.
use super::super::*;
use crate::font::layout::tests::{build, cover, lookup, table, Item::{Part, N}};
use crate::font::tests::fixture_font_with;
use crate::script_geometry::Geometry;
use std::sync::Arc;

/// Two brackets of 68 pixels, an ideograph of 70, and a comma of 60.
const MAP: [(u32, u32); 4] = [(0x300c, 2), (0x300d, 3), (0x6f22, 7), (0x3001, 4)];

fn app(contextual: bool, markup: &str) -> App {
    let half = |glyph: u16, place: i16| build(vec![N(1), Part(cover(&[glyph])), N(5), N(place as u16), N(-340i16 as u16)]);
    let pair = build(vec![N(1), Part(cover(&[3])), N(4), N(0), N(1), Part(build(vec![N(1), N(2), N(-340i16 as u16)]))]);
    let halves = lookup(1, 0, vec![half(2, -340), half(3, 0)]);
    let rules = if contextual { table(b"hani", &[(b"chws", &[0]), (b"halt", &[1])], vec![lookup(2, 0, vec![pair]), halves]) } else { table(b"hani", &[(b"halt", &[0])], vec![halves]) };
    let mut app = App::new();
    app.base_fonts.add("Even".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&MAP, vec![(*b"GPOS", rules)])).unwrap())).unwrap();
    app.fonts = app.base_fonts.clone();
    app.resize(812, 420);
    app.document = html::parse(&format!("<!DOCTYPE html><style>body{{margin:0;font:100px/110px Even}}p{{margin:0}}</style><body>{markup}"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn lines(app: &App) -> Vec<(&str, i32)> { app.page.runs.iter().map(|run| (run.text.as_str(), run.width())).collect() }

#[test]
fn a_page_sets_two_brackets_in_the_space_of_one() {
    for contextual in [false, true] {
        for (style, width) in [
            ("", 242), ("font-feature-settings:\"chws\" 0", 276), ("font-feature-settings:\"palt\"", 276), ("font-feature-settings:\"halt\"", 208),
            ("font-feature-settings:\"halt\" 0", if contextual { 242 } else { 276 }),
        ] {
            let app = app(contextual, &format!("<div style='display:inline-block;{}'>漢」「漢</div>", style.replace('"', "&quot;")));
            assert_eq!(lines(&app), [("漢」「漢", width)], "{style} {contextual}");
        }
    }
}

#[test]
fn signs_apart_on_two_lines_keep_their_width() {
    for contextual in [false, true] {
        // The first line needs 138 pixels without the bracket of the next one.
        for (room, expected) in [(138, vec![("漢」", 138), ("「漢", 138)]), (241, vec![("漢」", 138), ("「漢", 138)]), (242, vec![("漢」「漢", 242)])] {
            let app = app(contextual, &format!("<p style='width:{room}px'>漢」「漢</p>"));
            assert_eq!(lines(&app), expected, "{room} {contextual}");
        }
    }
}

#[test]
fn boxes_and_the_pointer_find_halved_signs() {
    for (contextual, ends) in [(false, [0., 70., 138., 172., 242.]), (true, [0., 70., 104., 172., 242.])] {
        let mut app = app(contextual, "<p>漢」「漢</p>");
        let node = app.page.runs[0].node;
        let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), 1.0, &HashMap::new(), HashMap::new(), &app.fonts);
        for (at, sign) in ["漢", "」", "「", "漢"].into_iter().enumerate() {
            let rects = geometry.text_rects(&app.document, &app.forms, node, [at, at + 1], &mut 1_000_000, &mut 1_000_000).unwrap();
            assert_eq!(rects.iter().map(|rect| [rect[0], rect[2]]).collect::<Vec<_>>(), [[ends[at], ends[at + 1] - ends[at]]], "{sign} {contextual}");
            let y = app.content_top() + 50;
            app.end_series();
            app.pointer_down(ends[at] as i32 + 2, y, false);
            app.pointer_move(ends[at + 1] as i32 - 2, y, true);
            app.pointer_up(ends[at + 1] as i32 - 2, y);
            assert_eq!(app.selected_text(), sign, "{contextual}");
        }
        // Search and copies have the text of the page.
        assert_eq!(app.page.runs[0].text, "漢」「漢");
    }
}
