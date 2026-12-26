//! Keys and series of clicks that work on words, in fields and on the page.
use super::*;
use std::sync::Arc;

/// Letters take 6 pixels and spaces take 3.
fn app(body: &str) -> App {
    let letters: Vec<(u32, u32)> = (0x62..=0x6e).chain(0x70..=0x7a).chain([0x2c, 0x2e]).map(|code| (code, 4)).collect();
    let mut app = App::new();
    app.base_fonts.add("One".into(), 400, false,
        Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    app.fonts = app.base_fonts.clone();
    app.document = html::parse(&format!("<style>body{{margin:0;font:10px/20px One}}input,textarea{{width:200px}}</style><body>{body}</body>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

fn value(app: &App) -> &crate::editor::Editor { &app.forms.controls.values().next().unwrap().value }
fn value_of(app: &App, node: usize) -> &crate::editor::Editor { &app.forms.controls[&node].value }

/// Press as often as told in ten series. A slow machine can end a series, and
/// then it starts again.
fn press(app: &mut App, x: i32, y: i32, clicks: u8) {
    for _ in 0..50 {
        app.end_series();
        for _ in 0..clicks { app.pointer_down(x, y, false); }
        if app.choosing(false) == Some(clicks).filter(|&clicks| clicks > 1) { return; }
    }
    panic!("no series of {clicks}");
}

/// The middle of a character on the page.
fn middle(app: &App, text: &str, offset: usize) -> (i32, i32) {
    let run = app.page.runs.iter().find(|run| run.text.contains(text)).unwrap();
    let (left, width) = run.part(offset, offset + 1);
    (left + width / 2, run.y + run.height() / 2 + app.content_top())
}

#[test]
fn keys_with_ctrl_work_on_words_of_fields() {
    let mut app = app("<input value='ten, elk three'>");
    let node = *app.forms.controls.keys().next().unwrap();
    app.focus_control(node);
    app.forms.controls.get_mut(&node).unwrap().value.move_to(0, false);
    for place in [3, 5, 9, 14, 14] { app.key(0x27, true, false, false); assert_eq!(value(&app).cursor, place); }
    app.key(0x25, true, true, false);
    assert_eq!(value(&app).selected(), "three");
    app.key(0x08, true, false, false);
    assert_eq!(value(&app).text(), "ten, elk ");
    app.key(0x08, true, false, false);
    assert_eq!(value(&app).text(), "ten, ");
    app.key(0x24, true, false, false);
    app.key(0x2e, true, false, false);
    assert_eq!(value(&app).text(), ", ");
}

#[test]
fn a_password_does_not_tell_where_its_words_are() {
    let mut app = app("<input type=password value='ten elk three'>");
    let node = *app.forms.controls.keys().next().unwrap();
    app.focus_control(node);
    app.forms.controls.get_mut(&node).unwrap().value.move_to(5, false);
    app.key(0x27, true, false, false);
    assert_eq!(value(&app).cursor, 13);
    app.key(0x25, true, false, false);
    assert_eq!(value(&app).cursor, 0);
    let rect = app.page.controls[0].clone();
    let y = rect.y + rect.height / 2 + app.content_top();
    press(&mut app, rect.x + 10, y, 2);
    assert_eq!(value(&app).range(), 0..13);
}

#[test]
fn a_second_click_chooses_a_word_of_a_field() {
    for (body, all) in [("<input value='ten, elk three'>", "ten, elk three"), ("<textarea>ten, elk three\nnine</textarea>", "ten, elk three")] {
        let mut app = app(body);
        let rect = app.page.controls[0].clone();
        let y = rect.y + 10 + app.content_top();
        // The last pixel of a letter still belongs to it.
        for (x, word) in [(1, "ten"), (17, "ten"), (19, ","), (28, "elk"), (44, "elk"), (50, "three")] {
            press(&mut app, rect.x + 6 + x, y, 2);
            assert_eq!(value(&app).selected(), word, "{body} {x}");
        }
        press(&mut app, rect.x + 6 + 28, y, 1);
        assert!(value(&app).range().is_empty());
        press(&mut app, rect.x + 6 + 28, y, 3);
        assert_eq!(value(&app).selected(), all, "{body}");
    }
}

#[test]
fn a_press_on_something_else_ends_the_series() {
    let mut app = app("<input value='ten elk'><button type=button>be</button>");
    let field = app.page.controls[0].clone();
    let button = app.page.controls[1].clone();
    let y = field.y + 10 + app.content_top();
    for _ in 0..3 {
        app.pointer_down(field.x + 8, y, false);
        app.pointer_up(field.x + 8, y);
        assert!(value_of(&app, field.node).range().is_empty());
        app.pointer_down(button.x + 5, y, false);
        app.pointer_up(button.x + 5, y);
    }
}

#[test]
fn small_moves_keep_the_word_and_larger_tens_extend_it() {
    let mut app = app("<input value='ten elk three'>");
    let rect = app.page.controls[0].clone();
    let (x, y) = (rect.x + 6 + 25, rect.y + 10 + app.content_top());
    press(&mut app, x, y, 2);
    app.pointer_move(x + 2, y, true);
    assert_eq!(value(&app).selected(), "elk");
    app.pointer_move(rect.x + 6 + 61, y, true);
    assert_eq!(value(&app).selected(), "elk thr");
}

#[test]
fn a_second_click_chooses_a_word_of_the_page() {
    // A word can stand in several elements and be divided over lines.
    let mut app = app("<p>ten elk<b>th</b>ree, nine <i>five</i></p><p>six</p><div style='width:15px;overflow-wrap:anywhere'>seven</div>");
    for (text, offset, clicks, chosen) in [("ten", 0, 2, "ten"), ("ten", 2, 2, "ten"), ("th", 1, 2, "elkthree"), ("ree", 0, 2, "elkthree"), ("ree", 3, 2, ","),
        ("five", 0, 2, "five"), ("six", 1, 2, "six"), ("six", 1, 3, "six")] {
        let (x, y) = middle(&app, text, offset);
        press(&mut app, x, y, clicks);
        assert_eq!(app.selected_text(), chosen, "{text} {offset}");
    }
    let (x, y) = middle(&app, "th", 0);
    press(&mut app, x, y, 3);
    assert_eq!(app.selected_text(), "ten elkthree, nine five");
    let (left, top) = app.page.runs.last().map(|run| (run.x, run.y + app.content_top())).unwrap();
    press(&mut app, left + 1, top + 5, 2);
    assert_eq!(app.selected_text(), "seven");
    // Far below the text there is no word.
    press(&mut app, 20, top + 150, 2);
    assert_eq!(app.selected_text(), "");
}

#[test]
fn the_address_works_on_words() {
    let mut app = app("");
    app.focus_address();
    app.address.set("ten elk");
    app.key(0x25, true, false, false);
    assert_eq!(app.address.cursor, 4);
    app.key(0x08, true, false, false);
    assert_eq!(app.address.text(), "elk");
}
