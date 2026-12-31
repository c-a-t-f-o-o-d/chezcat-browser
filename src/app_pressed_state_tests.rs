//! `:active` and `:focus-visible` in a window, with the input of a user.
use super::tests::{logged, press, release, until, window};
use super::*;

/// Every element is a block of 100 by 20 pixels, 60 wide while it is pressed
/// and 40 high while its focus is shown.
const LOOK: &str = "<style>*{border:0;padding:0;margin:0}body *{display:block;width:100px;height:20px}
    body *:active{width:60px}body *:focus-visible{height:40px}</style>";
const STATE: &str = "function state(e){note(e.type+':'+name(e.target)+(by('a').matches(':active')?'+':'-')+by('a').offsetWidth)}
    function hear(types){types.split(' ').forEach(function(type){document.addEventListener(type,state)})}";

fn key(app: &mut App, name: &str, code: u32, down: bool) {
    app.key_event(KeyboardInput { down, key: name.into(), code: name.into(), key_code: code, ..Default::default() });
}

fn tap(app: &mut App, name: &str, code: u32) { for down in [true, false] { key(app, name, code, down); } }

fn node(app: &mut App, id: &'static str) -> usize {
    app.test_page_read(move |doc, _, _| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap())
}

fn sized(app: &mut App, node: usize, wanted: (i32, i32), what: &str) {
    until(app, what, |app| !app.native_input_pending() && app.native_input_frame()
        .and_then(|frame| frame.viewport.border_rects.get(node).copied().flatten()).is_some_and(|rect| (rect.width, rect.height) == wanted));
}

/// Clicks an element in its middle.
fn click(app: &mut App, node: usize) {
    let rect = app.native_page_frame().unwrap().viewport.border_rects[node].unwrap();
    let (x, y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    press(app, x, y);
    release(app, x, y);
}

#[test]
fn an_element_looks_pressed_from_the_press_to_the_release() {
    window(&format!("{LOOK}<div id=a><b id=in style='height:10px'>x</b></div><div id=far></div>"),
        &format!("{STATE}hear('mousedown mouseup click')"), |app| {
        let (a, inner) = (node(app, "a"), node(app, "in"));
        sized(app, a, (100, 20), "the element at rest");
        press(app, 5, 5);
        logged(app, "mousedown:in+60");
        sized(app, a, (60, 20), "the pressed element");
        sized(app, inner, (60, 10), "its content");
        release(app, 5, 5);
        logged(app, "mousedown:in+60 mouseup:in-100 click:in-100");
        sized(app, a, (100, 20), "the element after the release");
    });
}

#[test]
fn a_press_lasts_until_the_mouse_is_released_wherever_it_is() {
    window(&format!("{LOOK}<button id=a>x</button><div id=far></div>"),
        &format!("{STATE}hear('mouseup click');by('a').addEventListener('mousedown',function(e){{e.preventDefault()}})"), |app| {
        let (a, far) = (node(app, "a"), node(app, "far"));
        let top = app.content_top();
        for (what, x, y) in [("another element", 5, 30), ("outside of the page", 5, -5)] {
            press(app, 5, 5);
            sized(app, a, (60, 20), what);
            app.pointer_move(x, top + y, true);
            sized(app, a, (60, 20), what);
            assert_eq!(app.native_page_frame().unwrap().viewport.border_rects[far].unwrap().width, 100);
            release(app, x, y);
            sized(app, a, (100, 20), what);
        }
        // The window loses the mouse, so there is no release.
        press(app, 5, 5);
        sized(app, a, (60, 20), "a third press");
        let heard = app.native_page_frame().unwrap().title.clone();
        assert!(heard.starts_with("mouseup:far-100 ") && heard.contains(" mouseup:html-100"), "{heard}");
        app.pointer_cancel();
        sized(app, a, (100, 20), "the cancelled press");
        assert_eq!(app.native_page_frame().unwrap().title, heard);
    });
}

#[test]
fn a_dragged_link_looks_pressed_until_it_is_dropped() {
    window(&format!("{LOOK}<a id=a href=/next>Link</a><div id=far></div>"), &format!("{STATE}hear('mouseup click')"), |app| {
        let a = node(app, "a");
        let top = app.content_top();
        for (x, y) in [(90, 35), (90, -5)] {
            press(app, 5, 5);
            sized(app, a, (60, 20), "the pressed link");
            app.pointer_move(x, top + y, true);
            sized(app, a, (60, 20), "the dragged link");
            release(app, x, y);
            sized(app, a, (100, 20), "the dropped link");
        }
        assert_eq!(app.native_page_frame().unwrap().title, "ready", "the bookmarks take the release");
    });
}

#[test]
fn a_disabled_button_is_not_activated_and_its_place_is() {
    window(&format!("{LOOK}<div id=a><button id=off disabled><b id=in>x</b></button></div>"), "", |app| {
        let (a, off) = (node(app, "a"), node(app, "off"));
        press(app, 5, 5);
        sized(app, a, (60, 20), "the element around");
        assert_eq!(app.native_page_frame().unwrap().viewport.border_rects[off].unwrap().width, 100);
        release(app, 5, 5);
        sized(app, a, (100, 20), "the release");
    });
}

#[test]
fn a_pressed_label_activates_its_control() {
    window(&format!("{LOOK}<button id=a>x</button><div id=around><button id=other>x</button></div><label id=label for=a>Name</label>"), "", |app| {
        let (a, other) = (node(app, "a"), node(app, "other"));
        press(app, 5, 45);
        sized(app, a, (60, 20), "the control of the label");
        assert_eq!(app.native_page_frame().unwrap().viewport.border_rects[other].unwrap().width, 100);
        release(app, 5, 45);
        sized(app, a, (100, 20), "the release");
    });
}

#[test]
fn the_control_of_a_label_looks_hovered_with_it() {
    window("<style>*{border:0;padding:0;margin:0}body *{display:block;width:100px;height:20px}button:hover{width:60px}</style>\
        <button id=a>x</button><button id=other>x</button><label for=a>Name</label>", "", |app| {
        let (a, other) = (node(app, "a"), node(app, "other"));
        let top = app.content_top();
        sized(app, a, (100, 20), "the control at rest");
        app.pointer_move(5, top + 45, false);
        sized(app, a, (60, 20), "the pointer over the label");
        sized(app, other, (100, 20), "the other control");
        app.pointer_move(5, top + 25, false);
        sized(app, other, (60, 20), "the pointer over the other control");
        sized(app, a, (100, 20), "the control after the pointer left the label");
    });
}

#[test]
fn what_holds_the_pointer_or_the_focus_follows_it_through_functions() {
    window("<style>*{border:0;padding:0;margin:0}body *{display:block;width:100px;height:20px}
        #one:has(b:hover){width:90px}b:not(:is(:hover)){height:10px}
        #two:not(:focus-within){width:70px}#two:has(:focus-visible){height:40px}#two:is(:active){width:50px}</style>\
        <div id=one><b id=in>x</b></div><div id=two><button id=key>x</button></div><button id=other>x</button>", "", |app| {
        let [one, inner, two, other] = ["one", "in", "two", "other"].map(|id| node(app, id));
        let top = app.content_top();
        let look = |app: &mut App, what: &str, sizes: [(i32, i32); 3]| for (node, size) in [one, inner, two].into_iter().zip(sizes) { sized(app, node, size, what) };
        look(app, "a new page", [(100, 20), (100, 10), (70, 20)]);
        app.pointer_move(5, top + 5, false);
        look(app, "the pointer over the text", [(90, 20), (100, 20), (70, 20)]);
        press(app, 5, 25);
        look(app, "a press on the button", [(100, 20), (100, 10), (50, 20)]);
        release(app, 5, 25);
        look(app, "the focus after the press", [(100, 20), (100, 10), (100, 20)]);
        tap(app, "F7", 0x76);
        look(app, "the focus after a key", [(100, 20), (100, 10), (100, 40)]);
        app.pointer_move(5, top + 5, false);
        look(app, "the pointer away from the focus", [(90, 20), (100, 20), (100, 40)]);
        click(app, other);
        look(app, "the focus on another button", [(100, 20), (100, 10), (70, 20)]);
        assert_eq!(app.native_input_frame().unwrap().native_focus, Some(other));
    });
}

#[test]
fn a_bare_hover_rule_of_an_old_page_changes_its_links_alone() {
    use crate::app::session::{Limits, Session};
    const PAGE: &str = "<title>x</title><style>body{margin:0}p{margin:0}p,a{display:block;width:100px;height:20px}:hover{width:60px}</style><p id=p>x</p><a id=a href=x>x</a>";
    for (start, plain) in [("", 100), ("<!doctype html>", 60)] {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let id = session.window_ids().next().unwrap();
        session.with_active(id, |app| {
            app.scripts_enabled = true;
            app.resize(400, 300);
            let html = format!("{start}{PAGE}");
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
            loaded.document = crate::html::parse_loaded_document_with_scripting(&html, true, &|| Ok(())).unwrap();
            loaded.raw = html.into();
            loaded.scripts.clear();
            loaded.initial_viewport = None;
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            app.test_wait_for_native_page();
            let (text, link) = (node(app, "p"), node(app, "a"));
            let top = app.content_top();
            app.pointer_move(5, top + 25, false);
            sized(app, link, (60, 20), "the pointer over the link");
            sized(app, text, (100, 20), "the text beside it");
            app.pointer_move(5, top + 5, false);
            sized(app, link, (100, 20), "the link after the pointer left it");
            sized(app, text, (plain, 20), "the pointer over the text");
        }).unwrap();
    }
}

#[test]
fn what_holds_a_pressed_element_stays_pressed_when_a_script_takes_that_away() {
    window(&format!("{LOOK}<div id=a><b id=in style='height:10px'>x</b></div>"),
        &format!("{STATE}by('a').addEventListener('mousedown',function(e){{by('a').textContent='new';state(e)}})"), |app| {
        let a = node(app, "a");
        press(app, 5, 5);
        logged(app, "mousedown:in+60");
        sized(app, a, (60, 20), "the pressed element with new content");
        release(app, 5, 5);
        sized(app, a, (100, 20), "the release");
    });
}

#[test]
fn the_space_key_holds_a_control_down_and_clicks_it_when_it_comes_up() {
    window(&format!("{LOOK}<button id=a>x</button><input id=box type=checkbox>"), &format!("{STATE}hear('keydown keyup click change')"), |app| {
        let (a, check) = (node(app, "a"), node(app, "box"));
        tap(app, "Tab", 9);
        logged(app, "keydown:body-100 keyup:a-100");
        sized(app, a, (100, 40), "the shown focus");
        key(app, " ", 0x20, true);
        sized(app, a, (60, 40), "the held button");
        app.key_event(KeyboardInput { down: true, repeat: true, key: " ".into(), code: "Space".into(), key_code: 0x20, ..Default::default() });
        logged(app, "keydown:body-100 keyup:a-100 keydown:a-100 keydown:a+60");
        key(app, " ", 0x20, false);
        logged(app, "keydown:body-100 keyup:a-100 keydown:a-100 keydown:a+60 keyup:a+60 click:a-100");
        sized(app, a, (100, 40), "the button after the click");
        tap(app, "Tab", 9);
        key(app, " ", 0x20, true);
        until(app, "the held box", |app| app.native_input_frame().is_some_and(|frame|
            frame.viewport.border_rects[check].is_some_and(|rect| rect.width == 60)));
        assert!(!app.test_page_read(move |_, forms, _| forms.controls[&check].checked));
        key(app, " ", 0x20, false);
        until(app, "the change", |app| app.native_input_frame().is_some_and(|frame| frame.title.ends_with("click:box-100 change:box-100")));
        assert!(app.test_page_read(move |_, forms, _| forms.controls[&check].checked));
    });
}

#[test]
fn a_held_key_clicks_nothing_after_a_stop_a_move_of_the_focus_or_a_cancel() {
    window(&format!("{LOOK}<button id=a>x</button><button id=b>x</button>"),
        "var stop='';['keydown','keyup'].forEach(function(type){document.addEventListener(type,function(e){
            if(e.key==' '&&stop==type)e.preventDefault();note(type[3]+name(e.target))})});
        document.addEventListener('click',function(e){note('click:'+name(e.target));stop=stop?stop=='keydown'?'keyup':'none':'keydown'});", |app| {
        let a = node(app, "a");
        tap(app, "Tab", 9);
        sized(app, a, (100, 40), "the focus");
        tap(app, " ", 0x20);
        logged(app, "dbody ua da ua click:a");
        // A stopped keydown and later a stopped keyup.
        tap(app, " ", 0x20);
        logged(app, "dbody ua da ua click:a da ua");
        sized(app, a, (100, 40), "the stopped key");
        click(app, a);
        logged(app, "dbody ua da ua click:a da ua click:a");
        key(app, " ", 0x20, true);
        sized(app, a, (60, 40), "a held key again");
        key(app, " ", 0x20, false);
        logged(app, "dbody ua da ua click:a da ua click:a da ua");
        sized(app, a, (100, 40), "the stopped release");
        // The focus moves while the key is down.
        key(app, " ", 0x20, true);
        sized(app, a, (60, 40), "a held key before the move");
        tap(app, "Tab", 9);
        sized(app, a, (100, 20), "the button without the focus");
        key(app, " ", 0x20, false);
        logged(app, "dbody ua da ua click:a da ua click:a da ua da da ub ub");
        // The window is left while the key is down.
        key(app, " ", 0x20, true);
        let b = node(app, "b");
        sized(app, b, (60, 40), "the held second button");
        app.pointer_cancel();
        sized(app, b, (100, 40), "the cancelled key");
        key(app, " ", 0x20, false);
        logged(app, "dbody ua da ua click:a da ua click:a da ua da da ub ub db ub");
    });
}

#[test]
fn the_focus_is_shown_after_a_key_and_not_after_a_press() {
    window(&format!("{LOOK}<button id=a>x</button><button id=b>x</button><input id=field>"), "", |app| {
        let [a, b, field] = ["a", "b", "field"].map(|id| node(app, id));
        tap(app, "Tab", 9);
        sized(app, a, (100, 40), "the Tab key");
        click(app, b);
        until(app, "the focus of the second button", |app| app.native_input_frame().is_some_and(|frame| frame.native_focus == Some(b)));
        sized(app, b, (100, 20), "a press");
        // A shortcut and a key that changes others show nothing.
        tap(app, "Shift", 0x10);
        app.key_event(KeyboardInput { down: true, ctrl: true, key: "q".into(), code: "KeyQ".into(), key_code: 0x51, ..Default::default() });
        sized(app, b, (100, 20), "a shortcut");
        tap(app, "F7", 0x76);
        sized(app, b, (100, 40), "a key");
        click(app, field);
        sized(app, field, (100, 40), "a field that takes text");
    });
}

#[test]
fn a_script_that_moves_the_focus_along_keeps_whether_it_is_shown() {
    window(&format!("{LOOK}<button id=a>x</button><button id=b>x</button><button id=c>x</button><button id=d>x</button>"),
        "by('a').focus();by('a').addEventListener('click',function(){by('b').focus()});
        by('b').addEventListener('click',function(){by('c').focus({focusVisible:true});by('d').focus()});
        by('d').addEventListener('click',function(){by('c').focus({focusVisible:false})})", |app| {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| node(app, id));
        sized(app, a, (100, 40), "the focus of a script before any input");
        click(app, a);
        until(app, "the second button", |app| app.native_input_frame().is_some_and(|frame| frame.native_focus == Some(b)));
        sized(app, b, (100, 20), "a move after a press");
        click(app, b);
        sized(app, d, (100, 40), "a move from a focus that a script shows");
        tap(app, "Enter", 13);
        until(app, "the third button", |app| app.native_input_frame().is_some_and(|frame| frame.native_focus == Some(c)));
        sized(app, c, (100, 20), "a focus that a script hides");
    });
}
