//! Fields, text areas, buttons and lists of options with text from right to
//! left, in a font with one width.
use super::*;
use std::sync::Arc;

fn app(style: &str, body: &str) -> App {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain(0x62..=0x6e).chain(0x30..=0x39).chain([0x2e]).map(|code| (code, 4)).collect();
    let mut app = App::new();
    app.base_fonts.add("One".into(), 400, false,
        Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    app.fonts = app.base_fonts.clone();
    app.document = html::parse(&format!("<style>body{{margin:0;font:10px One}}{style}</style><body>{body}</body>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap()
}
fn control(app: &App, name: &str) -> layout::ControlBox {
    let node = id(app, name);
    app.page.controls.iter().find(|control| control.node == node).unwrap().clone()
}
/// Where a color stands inside of a control, or anything that is not its
/// background: its first and last column.
fn columns(app: &App, name: &str, focused: bool, color: Option<u32>) -> Option<(i32, i32)> {
    let rect = control(app, name);
    let mut canvas = Canvas::new(500, 200);
    canvas.fill_rect(0, 0, 500, 200, 0xffffff);
    draw_control(&mut canvas, &rect, 10, &app.forms.controls[&rect.node], app.document.attr(rect.node, "placeholder").unwrap_or(""), focused, None, None);
    let background = canvas.pixels[13 * canvas.width + (rect.x + 3) as usize];
    let found: Vec<i32> = (12..(8 + rect.height) as usize).flat_map(|y| (2..rect.width - 2).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let pixel = canvas.pixels[y * canvas.width + (rect.x + x) as usize];
            color.map_or(pixel != background, |color| pixel == color)
        }).map(|at| at.0).collect();
    Some((*found.iter().min()?, *found.iter().max()?))
}
fn key(app: &mut App, code: u32) { app.key(code, false, false, false); }

const MARK: Option<u32> = Some(0xb4d8fa);

#[test]
fn a_field_takes_its_direction_from_markup_style_or_text() {
    let app = app("#styled{direction:rtl}", "<div dir=rtl><input id=inner><input id=tel type=tel><input id=back dir=ltr></div>
        <input id=styled><input id=auto dir=auto value='ב'><input id=mail type=email dir=auto><textarea id=area dir=auto></textarea>
        <input id=button type=button dir=auto value='ב'><input id=plain><select id=choice dir=rtl><option>ב</select>");
    for (name, rtl) in [("inner", Some(true)), ("tel", Some(false)), ("back", Some(false)), ("styled", Some(true)), ("auto", None),
        ("mail", None), ("area", None), ("button", None), ("plain", Some(false)), ("choice", Some(true))] {
        assert_eq!(control(&app, name).rtl, rtl, "{name}");
    }
}

#[test]
fn a_field_begins_on_the_side_of_its_direction() {
    let app = app("input,textarea,select{width:120px}", "<input id=left placeholder='ב'><input id=right dir=rtl placeholder='ב'>
        <input id=auto dir=auto placeholder='ב'><textarea id=area dir=rtl placeholder='ב'></textarea>");
    let of = |name| columns(&app, name, false, None).unwrap();
    let width = |name| control(&app, name).width;
    assert!(of("left").1 < 14);
    for name in ["right", "auto", "area"] { assert!(of(name).0 > width(name) - 14 && of(name).1 < width(name) - 5, "{name}"); }
}

#[test]
fn caret_selection_and_clicks_agree_in_a_field_from_right_to_left() {
    let mut app = app("input{width:60px}", "<input id=q dir=rtl value='בגדהוזחטיכלמ'>");
    let node = id(&app, "q");
    app.focus_control(node);
    for cursor in [0, 3, 12, 8, 1] {
        app.forms.controls.get_mut(&node).unwrap().value.move_to(cursor, false);
        app.sync_editors();
        let rect = control(&app, "q");
        let control = &app.forms.controls[&node];
        let line = rect.text_font.as_ref().unwrap().line(&control.display_text(), rect.rtl);
        let x = 6 + line.origin(rect.width - 12, control.value.offset) + line.x(cursor);
        assert!((6..=rect.width - 6).contains(&x), "{cursor} at {x}");
        assert_eq!(control_character_at(&rect, control, rect.x + x - 1), cursor, "{cursor}");
    }
    assert_eq!(app.forms.controls[&node].value.offset, 1);
    let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
    (value.anchor, value.cursor) = (1, 3);
    app.sync_editors();
    let width = control(&app, "q").width;
    assert_eq!(columns(&app, "q", true, MARK).map(|(first, last)| (first >= width - 6 - 12, last < width - 6)), Some((true, true)));
    // The arrow to the left goes forward.
    app.forms.controls.get_mut(&node).unwrap().value.move_to(1, false);
    key(&mut app, 0x25);
    assert_eq!(app.forms.controls[&node].value.cursor, 2);
    key(&mut app, 0x27);
    assert_eq!(app.forms.controls[&node].value.cursor, 1);
}

#[test]
fn rows_of_a_text_area_keep_the_order_of_their_paragraph() {
    let mut app = app("textarea{width:30px;height:120px}", "<textarea id=q dir=auto></textarea>");
    let node = id(&app, "q");
    app.forms.script_set_value(node, "bcd\nבגדהוז\n12").unwrap();
    app.focus_control(node);
    app.sync_editors();
    let rect = control(&app, "q");
    let height = rect.text_font.as_ref().unwrap().height() + 2;
    let at = |x: i32, row: i32| textarea::character_at(&rect, &app.forms.controls[&node].value, rect.x + x, rect.y + 4 + row * height);
    let room = (rect.width - 12) / 6;
    // The first paragraph begins on the left side, the second on the right.
    assert_eq!((at(6, 0), at(rect.width - 7, 0)), (0, 3));
    assert_eq!((at(rect.width - 7, 1), at(rect.width - 13, 1)), (4, 5));
    let rows = (6 + room - 1) / room;
    assert_eq!(at(rect.width - 7, 2), 4 + room as usize);
    assert_eq!(at(6, 1 + rows), 11);
    // The key for the end goes to the left side, up and down keep the place.
    let to = |app: &mut App, cursor: usize, code: u32| {
        app.forms.controls.get_mut(&node).unwrap().value.move_to(cursor, false);
        key(app, code);
        app.forms.controls[&node].value.cursor
    };
    assert_eq!(to(&mut app, 4, 0x28), 4 + room as usize);
    assert_eq!(to(&mut app, 4 + room as usize, 0x26), 4);
    assert_eq!(to(&mut app, 4, 0x25), 5);
    app.forms.controls.get_mut(&node).unwrap().value.select_all();
    let (first, last) = columns(&app, "q", true, MARK).unwrap();
    assert!(first == 6 && last >= rect.width - 8, "{first} {last}");
}

#[test]
fn buttons_and_lists_show_their_text_in_order() {
    let app = app("select{width:120px}", "<select id=right dir=rtl><option>ב</select><select id=left><option>ב</select>");
    let of = |name| columns(&app, name, false, None).unwrap();
    // The arrow is on the other side of the text.
    let width = control(&app, "right").width;
    assert_eq!(of("right").0, 9);
    assert!(of("right").1 > width - 14);
    assert!(of("left").0 < 14);
    assert_eq!(of("left").1, width - 10);
}

#[test]
fn the_open_list_follows_the_direction_of_its_control() {
    let mut app = app("select{width:60px;margin-left:200px}", "<select id=q dir=rtl><option>בגדהוזחטיכלמנ<option>בג</select>");
    let node = id(&app, "q");
    let rect = control(&app, "q");
    app.open_select(node);
    let bounds = app.select_popup_box().unwrap();
    assert!(bounds.width > rect.width);
    assert_eq!(bounds.x + bounds.width, rect.x + rect.width);
    let canvas = app.draw();
    let y = bounds.y + 1 + bounds.row_height;
    let ink = |from: i32, to: i32| (y + 2..y + bounds.row_height - 2).any(|y| (from..to).any(|x| canvas.pixels[y as usize * canvas.width + x as usize] != 0xffffff));
    let right = bounds.x + bounds.width - 13;
    assert!(ink(right - 12, right) && !ink(bounds.x + 2, right - 12));
}

#[test]
fn an_address_keeps_its_order_and_its_caret() {
    let font = app("", "").base_fonts;
    let font = crate::text::FontSpec::new(&font, &["One".into()], 400, false, 10.0).unwrap();
    let mut editor = Editor::default();
    editor.set("בגד.bcd");
    crate::ui_text::ensure_visible(&mut editor, 400, Some(&font));
    // The line begins on the left side, also when it starts with such a name.
    assert_eq!(crate::ui_text::hit(&editor, 0, 0, Some(&font)), 3);
    assert_eq!(crate::ui_text::hit(&editor, 0, 17, Some(&font)), 0);
    assert_eq!(crate::ui_text::hit(&editor, 0, 100, Some(&font)), 7);
    crate::ui_text::ensure_visible(&mut editor, 20, Some(&font));
    let visible: String = editor.chars[editor.offset..].iter().collect();
    assert!(editor.offset > 0 && font.line(&visible, Some(false)).x(7 - editor.offset) <= 20);
}
