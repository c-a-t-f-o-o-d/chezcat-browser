//! Focus of links and of elements with a tab index, in a window.
use super::tests::{logged, press, release, until, window};
use super::*;

const WATCH: &str = "['focus','blur'].forEach(function(type){document.addEventListener(type,function(e){
    note((type=='focus'?'+':'-')+name(e.target)+(type=='focus'&&(document.activeElement!==e.target||!e.target.matches(':focus'))?'?':''))},true)});";

fn key(app: &mut App, key: &str, code: u32, shift: bool) {
    for down in [true, false] {
        app.key_event(KeyboardInput { down, key: key.into(), code: key.into(), key_code: code, shift, ..Default::default() });
    }
}

#[test]
fn tab_visits_links_and_tab_indexes_in_the_order_of_the_page() {
    let page = "<p id=text>Words</p><a id=link href=/a>Link</a><a id=name>No address</a><div id=zero tabindex=0>Zero</div>
        <input id=field><div id=minus tabindex=-1>Minus</div><div id=two tabindex=2>Two</div><button id=one tabindex=1>One</button>
        <span id=bad tabindex=x>Bad</span><div hidden><a id=hidden href=/b>Hidden</a></div><a id=unseen href=/c style='visibility:hidden'>Unseen</a>
        <div inert><a id=inert href=/d>Inert</a><button id=held>Held</button></div><button id=off disabled tabindex=0>Off</button>
        <details id=more><summary id=sum>More</summary><a id=closed href=/e>Closed</a></details>
        <svg id=draw width=40 height=20><a id=shape href=/f><rect width=40 height=20 /></a><defs><g id=stored tabindex=0><rect width=9 height=9 /></g></defs></svg>";
    let order = ["one", "two", "link", "zero", "field", "sum", "shape"];
    window(page, WATCH, |app| {
        let mut log = String::from("+one");
        key(app, "Tab", 9, false);
        logged(app, &log);
        for pair in order.windows(2) {
            key(app, "Tab", 9, false);
            log.push_str(&format!(" -{} +{}", pair[0], pair[1]));
            logged(app, &log);
        }
        for pair in order.windows(2).rev().take(3) {
            key(app, "Tab", 9, true);
            log.push_str(&format!(" -{} +{}", pair[1], pair[0]));
            logged(app, &log);
        }
    });
}

#[test]
fn tab_follows_elements_that_scripts_moved() {
    window("<div id=box><a id=one href=/a>One</a> <a id=two href=/b>Two</a> <a id=three href=/c>Three</a></div>",
        &format!("{WATCH}var added=document.createElement('a');added.id='new';added.href='/n';added.textContent='New';
            by('box').insertBefore(added,by('two'));by('box').insertBefore(by('three'),by('one'));"), |app| {
        let mut log = String::new();
        let mut last = "";
        for next in ["three", "one", "new", "two"] {
            key(app, "Tab", 9, false);
            if !last.is_empty() { log.push_str(&format!(" -{last} ")); }
            log.push_str(&format!("+{next}"));
            last = next;
            logged(app, &log);
        }
    });
}

#[test]
fn a_press_focuses_the_nearest_element_that_can_hold_the_focus() {
    window("<style>div,a{display:block;height:30px}</style><div id=outer tabindex=-1 style='height:60px'><div id=inner>Inner</div><a id=link href=/a><b id=word>Word</b></a></div>
        <div id=plain>Plain</div><div inert><div id=inert tabindex=0>Inert</div></div><a id=after href=/b>After</a>", WATCH, |app| {
        press(app, 10, 10);
        release(app, 10, 10);
        logged(app, "+outer");
        // Tab goes on from an element that it does not reach itself.
        key(app, "Tab", 9, false);
        logged(app, "+outer -outer +link");
        press(app, 10, 70);
        release(app, 10, 70);
        logged(app, "+outer -outer +link -link");
        press(app, 10, 45);
        logged(app, "+outer -outer +link -link +link");
        app.pointer_cancel();
        press(app, 10, 100);
        logged(app, "+outer -outer +link -link +link -link");
    });
}

#[test]
fn a_stopped_press_leaves_the_focus() {
    window("<style>a{display:block;height:30px}</style><a id=one href=/a>One</a><a id=two href=/b>Two</a>",
        &format!("{WATCH}by('two').addEventListener('mousedown',function(e){{note('stop');e.preventDefault()}})"), |app| {
        press(app, 10, 10);
        logged(app, "+one");
        app.pointer_cancel();
        press(app, 10, 45);
        logged(app, "+one stop");
        until(app, "the focus", |app| app.native_input_frame().is_some());
        key(app, "Tab", 9, false);
        logged(app, "+one stop -one +two");
    });
}

#[test]
fn keys_reach_the_focused_element_and_enter_clicks_a_link() {
    window("<div id=box tabindex=0>Box</div><a id=link href='/a'>Link</a><div style='height:2000px'></div>",
        &format!("{WATCH}document.addEventListener('keydown',function(e){{if(e.key!='Tab')note(e.key+':'+name(e.target))}});
            by('link').addEventListener('click',function(e){{e.preventDefault();note('click'+e.detail+e.shiftKey)}})"), |app| {
        key(app, "Tab", 9, false);
        key(app, "Enter", 13, false);
        logged(app, "+box Enter:box");
        key(app, "Tab", 9, false);
        key(app, "Enter", 13, true);
        logged(app, "+box Enter:box -box +link Enter:link click0true");
        // Arrow keys still scroll the page.
        assert_eq!(app.scroll, 0);
        key(app, "ArrowDown", 0x28, false);
        logged(app, "+box Enter:box -box +link Enter:link click0true ArrowDown:link");
        until(app, "scrolling", |app| app.scroll == 24);
    });
}

#[test]
fn the_keyboard_focus_is_outlined_and_a_press_is_not() {
    window("<style>div{height:30px}</style><div></div><a id=one href=/a style='margin-left:20px'>Several words</a><div></div><div id=box tabindex=0 style='width:90px;margin:0 20px'></div>",
        WATCH, |app| {
        let ring = |app: &App| {
            let frame = app.native_page_frame().unwrap();
            let canvas = &frame.canvas;
            let mut found: Option<[usize; 4]> = None;
            for (at, _) in canvas.pixels.iter().enumerate().filter(|(_, pixel)| **pixel & 0xffffff == 0x178b78) {
                let (x, y) = (at % canvas.width, at / canvas.width);
                let [l, t, r, b] = found.unwrap_or([x, y, x, y]);
                found = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
            }
            found
        };
        let top = app.content_top() as usize;
        assert_eq!(ring(app), None);
        key(app, "Tab", 9, false);
        logged(app, "+one");
        let [left, _, right, _] = ring(app).expect("an outline of the link");
        assert!(left == 18 && right > 60 && right < 200, "{left} {right}");
        key(app, "Tab", 9, false);
        logged(app, "+one -one +box");
        let frame = app.native_page_frame().unwrap();
        let area = *frame.viewport.focus_areas.last().unwrap();
        let rect = frame.viewport.border_rects[area].unwrap();
        assert_eq!(ring(app), Some([18, top + rect.y as usize - 2, 111, top + (rect.y + rect.height) as usize + 1]));
        press(app, 30, rect.y + 5);
        release(app, 30, rect.y + 5);
        until(app, "no outline", |app| app.native_input_frame().is_some() && ring(app).is_none());
        assert_eq!(app.native_page_frame().unwrap().native_focus, Some(area));
    });
}

#[test]
fn script_focus_moves_the_focus_of_the_window() {
    window("<style>div{height:30px}</style><input id=field style='display:none;height:30px'><input id=unseen style='visibility:hidden;display:block;height:30px'>
        <div id=show>Show</div><div id=hide>Hide</div><div style='height:900px'></div><input id=far style='display:block;height:30px'>",
        &format!("{WATCH}function on(id,run){{by(id).addEventListener('click',run)}}
            by('unseen').focus();on('show',function(){{by('field').style.display='block';by('field').focus()}});
            on('hide',function(){{by('field').blur()}});
            by('field').addEventListener('blur',function(){{setTimeout(function(){{by('far').focus()}},0)}})"), |app| {
        press(app, 10, 45);
        release(app, 10, 45);
        logged(app, "+field");
        // What is typed goes to the field that the script chose.
        let (_, suppressed) = app.key_event(KeyboardInput { down: true, key: "a".into(), code: "KeyA".into(), key_code: 0x41, ..Default::default() });
        assert!(!suppressed);
        let translation = app.take_native_translation().expect("a typed key");
        app.native_key_unit(translation.key, b'a' as u16);
        until(app, "the text", |app| app.native_input_frame().is_some_and(|frame|
            frame.input_control.is_some_and(|node| frame.viewport.controls.iter().any(|rect| rect.node == node))) && !app.native_input_pending());
        press(app, 10, 110);
        release(app, 10, 110);
        logged(app, "+field -field +far");
        until(app, "the far field", |app| app.scroll > 600);
    });
}
