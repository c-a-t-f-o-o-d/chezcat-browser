//! What a page asks for the lines of its form controls.
use super::*;
use crate::css::{HangingStops, LastAlign, TextJustify};
use crate::fonts::Book;

fn controls(style: &str, body: &str) -> Vec<(Option<ControlLines>, [i32; 2], i32)> {
    let mut book = Book::empty();
    let letters: Vec<(u32, u32)> = (0x61..=0x6e).map(|code| (code, 4)).collect();
    book.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:10px One}}input,button,textarea,select{{font:10px One;width:112px}}{style}</style><body>{body}"));
    let page = build_viewport_with_fonts(&doc, 600, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &book);
    page.controls.iter().map(|control| { let font = control.text_font.as_ref().unwrap(); (font.control_lines().cloned(), font.spacing(), control.width) }).collect()
}

fn one(style: &str, body: &str) -> ControlLines { controls(style, body)[0].0.clone().unwrap() }

#[test]
fn controls_do_not_take_their_lines_from_the_page_around_them() {
    let around = "div{text-align:right;text-align-last:center;text-indent:9px;letter-spacing:2px;word-spacing:3px}";
    for body in ["<input>", "<textarea></textarea>", "<button>a</button>", "<input type=submit value=a>", "<select><option>a</select>", "<input type=reset>", "<input type=button value=a>"] {
        let (lines, spacing, _) = controls(around, &format!("<div>{body}</div>"))[0].clone();
        assert_eq!((lines, spacing), (None, [0; 2]), "{body}");
    }
    // Hanging punctuation is inherited by all elements.
    assert!(one("div{hanging-punctuation:first}", "<div><input></div>").hanging.first);
}

#[test]
fn controls_follow_their_own_style() {
    for (value, align, end) in [("right", Align::Right, None), ("end", Align::Left, Some(true)), ("center", Align::Center, None), ("justify", Align::Justify, None), ("left", Align::Left, None)] {
        for body in ["<input>", "<textarea></textarea>"] {
            let lines = one(&format!("input,textarea{{text-align:{value}}}"), body);
            assert_eq!((lines.align, lines.end, lines.room), (align, end, 100), "{value} {body}");
        }
    }
    // Both are the usual look of these.
    assert_eq!(controls("input{text-align:start}button{text-align:center}", "<input><button>a</button>").iter().filter(|control| control.0.is_some()).count(), 0);
    let lines = one("button{text-align:start;padding:0 5px}", "<button>a</button>");
    assert_eq!((lines.end, lines.room), (Some(false), 100));
    assert_eq!(one("select{text-align:right}", "<select><option>a</select>").room, 80);
    let lines = one("input{text-align-last:justify;text-justify:inter-character;text-indent:10% hanging each-line;hanging-punctuation:force-end last}", "<input lang=ko>");
    assert_eq!((lines.last, lines.justify, lines.korean, lines.indent, lines.indent_hanging, lines.indent_each, lines.half), (LastAlign::Justify, TextJustify::InterCharacter, true, 10, true, true, 5));
    assert_eq!((lines.hanging.first, lines.hanging.last, lines.hanging.stops), (false, true, HangingStops::Force));
    assert_eq!(one("div{text-align:right}input{text-align:inherit}", "<div><input></div>").align, Align::Right);
}

#[test]
fn a_button_has_room_for_the_space_between_its_letters() {
    let width = |style: &str| controls(&format!("button{{width:auto;{style}}}"), "<button>abc ab</button>")[0].2;
    assert_eq!(width("letter-spacing:2px") - width(""), 10);
    assert_eq!(width("letter-spacing:2px;word-spacing:5px") - width(""), 15);
    assert_eq!(controls("button{letter-spacing:2px;word-spacing:5px}", "<button>a</button>")[0].1, [2, 5]);
}
