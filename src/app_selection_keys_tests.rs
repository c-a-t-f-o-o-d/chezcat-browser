//! Keys that select text, in a window that lays out its page itself and in one
//! whose page has its own process.
use super::tests::{until, window};
use crate::app::page_presentation::shown_page::texts;
use crate::app::*;
use crate::scripting::KeyboardInput;

const LEFT: u32 = 0x25;
const UP: u32 = 0x26;
const RIGHT: u32 = 0x27;
const DOWN: u32 = 0x28;
const HOME: u32 = 0x24;
const END: u32 = 0x23;

fn app(markup: &str, fonts: bool) -> App {
    let mut app = App::new();
    if fonts { app.use_system_fonts(); }
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><style>body{{margin:8px;font:16px/20px serif}}p{{margin:0 0 10px}}</style><body>{markup}");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
/// Puts both ends before some words.
fn begin(app: &mut App, words: &str) {
    let point = {
        let (run, text) = texts(app.input_viewport().unwrap()).find(|(_, run)| run.text().contains(words)).unwrap_or_else(|| panic!("no {words}"));
        TextPoint { run, offset: text.text()[..text.text().find(words).unwrap()].chars().count() }
    };
    app.selection = Some(Selection { start: point, end: point });
}
fn shift(app: &mut App, keys: &[u32]) -> String { for &key in keys { app.key(key, false, true, false); } app.selected_text() }
fn both(app: &mut App, keys: &[u32]) -> String { for &key in keys { app.key(key, true, true, false); } app.selected_text() }

#[test]
fn arrows_move_the_end_by_characters_and_words() {
    let mut app = app("<p>one e\u{301}f <b>tw</b>o, three<p>four", false);
    begin(&mut app, "one");
    assert_eq!(shift(&mut app, &[RIGHT, RIGHT]), "on");
    assert_eq!(shift(&mut app, &[RIGHT, RIGHT, RIGHT]), "one e\u{301}");
    assert_eq!(shift(&mut app, &[LEFT]), "one ");
    assert_eq!(both(&mut app, &[RIGHT]), "one e\u{301}f ");
    assert_eq!(both(&mut app, &[RIGHT]), "one e\u{301}f two");
    assert_eq!(both(&mut app, &[RIGHT, RIGHT]), "one e\u{301}f two, three");
    assert_eq!(shift(&mut app, &[RIGHT, RIGHT]), "one e\u{301}f two, three\nf");
    assert_eq!(both(&mut app, &[LEFT, LEFT, LEFT]), "one e\u{301}f two, ");
    // Behind the start, the other side is selected.
    begin(&mut app, "three");
    assert_eq!(shift(&mut app, &[LEFT, LEFT, LEFT]), "o, ");
}

#[test]
fn arrows_between_lines_keep_to_their_place() {
    let mut app = app("<p>abcdefgh<br>ab<br>abcdefgh<p>xyzxyz", false);
    begin(&mut app, "cdefgh");
    shift(&mut app, &[RIGHT, RIGHT]);
    assert_eq!(shift(&mut app, &[DOWN]), "cdefgh\nab");
    assert_eq!(shift(&mut app, &[DOWN]), "cdefgh\nab\nabcd");
    assert_eq!(shift(&mut app, &[DOWN]), "cdefgh\nab\nabcdefgh\nxyzx");
    assert_eq!(shift(&mut app, &[DOWN]), "cdefgh\nab\nabcdefgh\nxyzxyz");
    assert_eq!(shift(&mut app, &[UP, UP]), "cdefgh\nab");
    begin(&mut app, "cdefgh");
    assert_eq!(shift(&mut app, &[UP]), "ab");
}

#[test]
fn columns_and_cells_keep_the_order_of_the_document() {
    let mut app = app("<table><tr><td>a1<br>a2<td>b1<br>b2<tr><td>c1<td>d1</table>", false);
    begin(&mut app, "a1");
    assert_eq!(app.selection.map(|own| own.start.run), Some(0));
    shift(&mut app, &[DOWN]);
    let at = |app: &App| app.input_viewport().unwrap().text(app.selection.unwrap().end.run).unwrap().text().to_owned();
    assert_eq!(at(&app), "a2");
    shift(&mut app, &[DOWN]);
    assert_eq!(at(&app), "c1");
    shift(&mut app, &[UP]);
    assert_eq!(at(&app), "a2");
    begin(&mut app, "b2");
    shift(&mut app, &[DOWN]);
    assert_eq!(at(&app), "d1");
}

#[test]
fn home_and_end_go_to_the_ends_of_the_line_and_the_page() {
    let mut app = app("<p>first<p style='width:160px'>one <b>two</b> three four five six<p>last", false);
    begin(&mut app, "wo");
    assert_eq!(shift(&mut app, &[END]), "wo three");
    assert_eq!(shift(&mut app, &[HOME]), "one t");
    assert_eq!(both(&mut app, &[END]), "wo three four five six\nlast");
    assert_eq!(both(&mut app, &[HOME]), "first\none t");
    app.key(0x41, true, false, false);
    assert_eq!(app.selected_text(), "first\none two three four five six\nlast");
}

#[test]
fn arrows_follow_the_direction_of_the_text() {
    let mut side = app("<p style='writing-mode:vertical-rl;height:60px'>abcde fghij klmno", false);
    begin(&mut side, "bcde");
    assert_eq!(shift(&mut side, &[DOWN, DOWN]), "bc");
    assert_eq!(shift(&mut side, &[LEFT]), "bcde fgh");
    assert_eq!(shift(&mut side, &[RIGHT, UP]), "b");
    let mut up = app("<p style='writing-mode:sideways-lr;height:60px'>abcde fghij klmno", false);
    begin(&mut up, "bcde");
    assert_eq!(shift(&mut up, &[UP, UP]), "bc");
    assert_eq!(shift(&mut up, &[RIGHT]), "bcde fgh");
    let mut hebrew = app("<p dir=rtl>\u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4}", true);
    begin(&mut hebrew, "\u{5d1}");
    assert_eq!(shift(&mut hebrew, &[LEFT, LEFT]), "\u{5d1}\u{5d2}");
    assert_eq!(shift(&mut hebrew, &[RIGHT]), "\u{5d1}");
}

#[test]
fn steps_reach_every_part_of_mixed_pages_and_come_back() {
    let mut state = 21u32;
    let mut dice = |most: usize| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) as usize % most };
    for round in 0..40 {
        let mut body = String::new();
        for _ in 0..10 {
            body += ["<p>", " ", "<b>", "</b>", "<br>", "<div style='float:left;width:50px'>x y</div>", "<table><td>q<td>r</table>", "<img width=5 height=5>"][dice(8)];
            for _ in 0..1 + dice(6) { body += ["a", "word", "e\u{301}", "\u{6f22}\u{5b57}", "x-y", "&nbsp;"][dice(6)]; body += [" ", ""][dice(2)]; }
        }
        let mut app = app(&format!("<div style='width:130px'>{body}</div>"), false);
        let last = app.page.runs.len() - 1;
        let (start, end) = (TextPoint { run: 0, offset: 0 }, TextPoint { run: last, offset: app.page.runs[last].text.chars().count() });
        for (keys, ctrl) in [([RIGHT, LEFT], false), ([RIGHT, LEFT], true), ([DOWN, UP], false)] {
            app.selection = Some(Selection { start, end: start });
            for (key, goal) in [(keys[0], end), (keys[1], start)] {
                for step in 0.. {
                    assert!(step < 2_000, "{round}: {key:x} {ctrl} {body}");
                    let before = app.selection.unwrap().end;
                    app.key(key, ctrl, true, false);
                    let after = app.selection.unwrap().end;
                    if before == after { break; }
                    assert_eq!(after > before, goal == end, "{round}: {key:x} {ctrl} {before:?} {after:?} {body}");
                }
                assert_eq!(app.selection.unwrap().end, goal, "{round}: {key:x} {ctrl} {body}");
            }
        }
    }
}

#[test]
fn keys_go_on_after_zoom_and_another_font() {
    let mut app = app("<p style='font-family:Segoe UI;width:200px'>alpha beta gamma delta epsilon zeta", false);
    begin(&mut app, "beta");
    assert_eq!(shift(&mut app, &[RIGHT, RIGHT]), "be");
    app.set_zoom(2.0);
    assert_eq!(shift(&mut app, &[RIGHT]), "bet");
    app.use_system_fonts();
    app.reflow();
    assert!(app.page.runs.iter().all(|run| run.shaped.is_some()));
    assert_eq!(app.selected_text(), "bet");
    assert_eq!(shift(&mut app, &[RIGHT, RIGHT, RIGHT]), "beta g");
    // A press at the drawn end finds the same edge.
    let end = app.selection.unwrap().end;
    let run = &app.page.runs[end.run];
    assert_eq!(run.character_at(run.character_x(end.offset)), end.offset);
}

#[test]
fn the_page_scrolls_to_the_end_of_the_selection() {
    let mut app = app(&"<p>line".repeat(80), false);
    begin(&mut app, "line");
    for _ in 0..30 { shift(&mut app, &[DOWN]); }
    let seen = |app: &App| { let run = &app.page.runs[app.selection.unwrap().end.run]; run.y >= app.scroll && run.y + run.height() <= app.scroll + app.viewport_height() };
    assert!(app.scroll > 0 && seen(&app));
    for _ in 0..30 { shift(&mut app, &[UP]); }
    assert!(app.scroll < 20 && seen(&app));
    // Without a place to begin, the same keys scroll.
    app.selection = None;
    app.set_scroll(0);
    shift(&mut app, &[DOWN]);
    assert!(app.scroll == 24 && app.selection.is_none());
}

#[test]
fn a_page_process_gets_the_keys_first() {
    window("<p>alpha beta gamma</p><p>delta</p><div style='height:900px'></div><p>end</p>", "
        var stop=false;document.addEventListener('keydown',function(e){if(stop)e.preventDefault();if(e.key==='x'){stop=true;document.title='stopped'}});", |app| {
        let press = |app: &mut App, name: &str, code: u32, ctrl: bool, shift: bool| {
            for down in [true, false] {
                app.key_event(KeyboardInput { down, key: name.into(), code: name.into(), key_code: code, ctrl, shift, ..Default::default() });
            }
        };
        press(app, "a", 0x41, true, false);
        until(app, "all text", |app| app.selected_text() == "alpha beta gamma\ndelta\nend");
        begin(app, "beta");
        press(app, "ArrowRight", RIGHT, true, true);
        until(app, "a word", |app| app.selected_text() == "beta ");
        press(app, "ArrowDown", DOWN, false, true);
        until(app, "a line", |app| app.selected_text().ends_with("delta"));
        press(app, "End", END, true, false);
        until(app, "the end", |app| app.scroll > 500 && app.scroll == app.max_scroll());
        press(app, "x", 0x58, false, false);
        until(app, "the handler", |app| app.native_input_frame().is_some_and(|frame| frame.title == "stopped"));
        press(app, "Home", HOME, true, false);
        press(app, "a", 0x41, true, false);
        // The page answers keys in their order, so these had no effect when it is at rest.
        let before = app.selected_text();
        until(app, "the keys", |app| !app.native_page_busy());
        assert_eq!(app.selected_text(), before);
        assert_eq!(app.scroll, app.max_scroll());
    });
}
