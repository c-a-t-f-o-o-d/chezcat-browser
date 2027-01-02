//! `maction` in a window: clicks, keys, the pointer and scripts.
use super::tests::{logged, press, release, until, window};
use super::*;

const SQUARES: &str = "<mspace width=40px height=40px style='background:#ff0000' /><mspace width=40px height=40px style='background:#00ff00' /><mspace width=40px height=40px style='background:#0000ff' />";
const COLORS: [u32; 3] = [0xff0000, 0x00ff00, 0x0000ff];

fn toggle(more: &str) -> String {
    format!("<math id=m display=block style='position:absolute;left:0;top:0'><maction id=t actiontype=toggle {more}>{SQUARES}</maction></math>")
}

/// The color at a place of the page.
fn color(app: &App, x: i32, y: i32) -> u32 {
    let canvas = app.draw();
    canvas.pixels[((y + app.content_top()) as usize) * canvas.width + x as usize] & 0xffffff
}

fn selection(app: &mut App) -> Option<String> {
    app.test_page_read(|doc, _, _| {
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
        doc.attr(node, "selection").map(str::to_owned)
    })
}

fn click(app: &mut App, x: i32, y: i32) { press(app, x, y); release(app, x, y); }

fn key(app: &mut App, key: &str, code: u32) {
    for down in [true, false] {
        app.key_event(KeyboardInput { down, key: key.into(), code: key.into(), key_code: code, ..Default::default() });
    }
}

#[test]
fn a_click_shows_the_next_child_and_scripts_see_the_attribute_change() {
    let script = "var t=document.getElementById('t');new MutationObserver(function(list){list.forEach(function(r){note(r.attributeName+':'+r.oldValue+'>'+t.getAttribute('selection'))})}).observe(t,{attributes:true,attributeOldValue:true});\
        t.addEventListener('click',function(){note('click'+t.getAttribute('selection'))});";
    window(&toggle(""), script, |app| {
        assert_eq!((color(app, 20, 20), selection(app)), (COLORS[0], None));
        let mut log = String::new();
        for (before, after) in [("null", 2), ("2", 3), ("3", 1)] {
            click(app, 20, 20);
            if !log.is_empty() { log.push(' '); }
            log.push_str(&format!("click{before} selection:{before}>{after}"));
            logged(app, &log);
            until(app, "the next child", |app| color(app, 20, 20) == COLORS[after - 1]);
            assert_eq!(selection(app), Some(after.to_string()));
        }
    });
}

#[test]
fn a_prevented_click_a_drag_and_a_link_do_not_toggle() {
    let after = "<div id=probe style='position:absolute;top:100px;width:40px;height:40px'></div>";
    let count = "document.addEventListener('click',function(e){note(e.target.id||e.target.localName)});";
    window(&format!("{}{after}", toggle("")), &format!("{count}document.getElementById('m').addEventListener('click',function(e){{e.preventDefault()}});"), |app| {
        click(app, 20, 20);
        logged(app, "mspace");
        assert_eq!(selection(app), None);
    });
    window(&format!("{}{after}", toggle("")), count, |app| {
        // A press that moves away and ends elsewhere is no click on it.
        press(app, 20, 20);
        app.pointer_move(200, app.content_top() + 120, true);
        release(app, 200, 120);
        click(app, 20, 120);
        logged(app, "html probe");
        assert_eq!(selection(app), None);
    });
    window(&format!("<a id=link href='#x'>{}</a>{after}", toggle("")), &format!("{count}document.getElementById('link').addEventListener('click',function(e){{e.preventDefault()}});"), |app| {
        let y = app.content_top() + 20;
        app.pointer_down(20, y, false);
        app.release_anchor_pointer(None, 20, y, false, AnchorMouseInput::default());
        logged(app, "mspace");
        assert_eq!((color(app, 20, 20), selection(app)), (COLORS[0], None));
    });
}

#[test]
fn tab_reaches_a_toggle_and_enter_and_space_work_on_it() {
    let hidden = format!("<math style='display:none'><maction id=away actiontype=toggle>{SQUARES}</maction></math>");
    let script = "['focus','blur'].forEach(function(type){document.addEventListener(type,function(e){note(type+e.target.id)},true)});\
        document.addEventListener('click',function(e){note('click'+e.target.id+e.detail)});document.addEventListener('keydown',function(e){if(e.key=='Enter'&&window.stop_it)e.preventDefault()});";
    window(&format!("{hidden}<a id=one href=/a>One</a>{}<math><maction id=tip actiontype=tooltip><mi>x</mi><mtext>t</mtext></maction><maction id=single actiontype=toggle><mi>x</mi></maction></math><a id=two href=/b>Two</a>", toggle("")), script, |app| {
        key(app, "Tab", 9);
        key(app, "Tab", 9);
        let mut log = String::from("focusone blurone focust");
        logged(app, &log);
        // The mark of the focus goes around the formula part.
        until(app, "the frame", |app| !app.native_input_pending());
        let [node, away] = ["t", "away"].map(|id| app.test_page_read(move |doc, _, _| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()));
        let frame = app.native_page_frame().unwrap();
        assert!(frame.native_focus == Some(node) && frame.viewport.focus_areas.contains(&node) && !frame.viewport.focus_areas.contains(&away));
        key(app, "Enter", 13);
        log.push_str(" clickt0");
        logged(app, &log);
        until(app, "the second child", |app| color(app, 20, 20) == COLORS[1]);
        key(app, " ", 32);
        log.push_str(" clickt0");
        logged(app, &log);
        until(app, "the third child", |app| color(app, 20, 20) == COLORS[2]);
        assert_eq!((selection(app).as_deref(), app.scroll), (Some("3"), 0));
        key(app, "Tab", 9);
        log.push_str(" blurt focustwo");
        logged(app, &log);
    });
}

fn text(app: &mut App, id: &'static str) -> String {
    app.test_page_read(move |doc, _, _| {
        let mut stack: Vec<usize> = (0..doc.nodes.len()).filter(|&node| doc.attr(node, "id") == Some(id)).collect();
        let mut text = String::new();
        while let Some(node) = stack.pop() {
            if let crate::html::NodeKind::Text(data) = &doc.nodes[node].kind { text.push_str(data.render_projection()); }
            stack.extend(doc.nodes[node].children.iter().rev());
        }
        text
    })
}

fn letters(app: &mut App, text: &str) {
    for letter in text.chars() {
        let code = letter.to_ascii_uppercase() as u32;
        app.key_event(KeyboardInput { down: true, key: letter.to_string(), key_code: code, ..Default::default() });
        if let Some(translation) = app.take_native_translation() {
            for &unit in &translation.units { app.native_key_unit(translation.key, unit); }
        }
        app.key_event(KeyboardInput { down: false, key: letter.to_string(), key_code: code, ..Default::default() });
    }
}

fn settle(app: &mut App) { until(app, "the input", |app| !app.native_input_pending()); }

const ENTRY: &str = "<math style='position:absolute;left:0;top:0'><maction id=t actiontype=input><mn>12</mn></maction><mspace width=40px height=40px style='background:#ff0000' /></math><p style='height:3000px'></p>";

#[test]
fn a_person_can_type_into_a_part_of_a_formula() {
    let script = "var t=document.getElementById('t');new MutationObserver(function(list){note('m'+list.length)}).observe(t,{childList:true,characterData:true,subtree:true});\
        t.addEventListener('input',function(){note('input='+t.textContent)});t.addEventListener('keydown',function(e){if(e.key=='9')e.preventDefault()});";
    window(ENTRY, script, |app| {
        let wide = |app: &App| (0..400).find(|&x| color(app, x, 20) == 0xff0000).unwrap();
        let before = wide(app);
        key(app, "Tab", 9);
        // A prevented key types nothing.
        letters(app, "3945");
        settle(app);
        assert_eq!(text(app, "t"), "345");
        until(app, "the wider formula", |app| wide(app) > before);
        key(app, "Backspace", 8);
        letters(app, " ");
        settle(app);
        assert_eq!((text(app, "t").as_str(), app.scroll), ("34 ", 0));
        key(app, "Delete", 46);
        settle(app);
        assert_eq!(text(app, "t"), "");
        // An empty part keeps a place and the focus.
        letters(app, "7");
        settle(app);
        assert_eq!(text(app, "t"), "7");
        until(app, "the events", |app| app.title().contains("input=7"));
        let title = app.title().to_owned();
        for part in ["input=3 ", "input=34 ", "input=345 ", "m1"] { assert!(title.contains(part), "{part}: {title}"); }
    });
}

#[test]
fn a_part_that_is_more_than_one_sign_is_replaced_as_a_whole() {
    window("<math><maction id=t actiontype=input><mfrac><mn>1</mn><mn>2</mn></mfrac><mtext>gone</mtext></maction></math><a id=link href=/a>A</a>", "", |app| {
        key(app, "Tab", 9);
        settle(app);
        // The arrows leave the page where it is, and do not change the part.
        key(app, "ArrowRight", 39);
        letters(app, "ab");
        settle(app);
        assert_eq!(text(app, "t"), "ab");
        key(app, "Tab", 9);
        letters(app, "c");
        settle(app);
        app.key_event(KeyboardInput { down: true, key: "Tab".into(), key_code: 9, shift: true, ..Default::default() });
        settle(app);
        assert_eq!(text(app, "t"), "ab");
        letters(app, "d");
        settle(app);
        assert_eq!(text(app, "t"), "d", "a new visit starts again");
    });
}

#[test]
fn a_toggle_and_a_part_for_text_work_without_scripts() {
    use crate::app::session::{Limits, Session};
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let id = session.window_ids().next().unwrap();
    session.with_active(id, |app| {
        app.resize(400, 300);
        app.scripts_enabled = false;
        let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), false).unwrap();
        let html = format!("<!DOCTYPE html><title>ready</title><script>document.title='ran'</script>{}<math style='position:absolute;top:100px'><maction id=entry actiontype=input><mi>x</mi></maction></math>", toggle("selection=2"));
        loaded.document = crate::html::parse_loaded_document_with_scripting(&html, false, &|| Ok(())).unwrap();
        loaded.raw = html.into();
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
        app.test_wait_for_native_page();
        until(app, "the page", |app| color(app, 20, 20) == COLORS[1]);
        click(app, 20, 20);
        until(app, "the third child", |app| color(app, 20, 20) == COLORS[2]);
        assert!(app.test_page_read(|_, _, page| page.is_none()) && selection(app).as_deref() == Some("3"));
        // The click gave the focus to the toggle.
        key(app, "Tab", 9);
        letters(app, "56");
        settle(app);
        assert_eq!(text(app, "entry"), "56");
    }).unwrap();
}

#[test]
fn the_pointer_shows_a_tip_and_a_text_in_the_status_line() {
    let square = "<mspace width=40px height=40px style='background:#ff0000' />";
    let page = format!("<math display=block style='position:absolute;left:0;top:0'><maction actiontype=tooltip>{square}<mtext>A tip</mtext></maction>\
        <maction actiontype=statusline>{square}<mtext>A message</mtext></maction><maction actiontype=other>{square}<mtext>Nothing</mtext></maction></math>");
    window(&page, "", |app| {
        app.status.clear();
        let (top, bottom) = (app.content_top(), app.content_bottom());
        let plain = app.draw();
        let look = |app: &mut App, x: i32| {
            assert!(app.pointer_move(x, top + 20, false) || x > 80);
            let (hint, canvas) = (app.pointer_hint(), app.draw());
            let row = |y: i32| (y as usize * canvas.width)..((y as usize + 1) * canvas.width);
            let changed: Vec<i32> = (0..canvas.pixels.len() as i32 / canvas.width as i32).filter(|&y| canvas.pixels[row(y)] != plain.pixels[row(y)]).collect();
            (hint.tip, hint.status, changed)
        };
        let (tip, status, rows) = look(app, 20);
        assert_eq!((tip.as_deref(), status), (Some("A tip"), None));
        assert!(!rows.is_empty() && rows.iter().all(|&y| y >= top + 20 && y < bottom), "{rows:?}");
        let (tip, status, rows) = look(app, 60);
        assert_eq!((tip, status.as_deref()), (None, Some("Formula: A message")));
        assert!(!rows.is_empty() && rows.iter().all(|&y| y >= bottom), "{rows:?}");
        assert_eq!(look(app, 100), (None, None, Vec::new()));
        look(app, 20);
        assert!(app.pointer_leave(), "the tip goes away");
        assert_eq!(app.pointer_hint(), Default::default());
        assert!(app.draw().pixels == plain.pixels);
    });
}

#[test]
fn a_tip_breaks_between_words_and_ends_in_time() {
    use crate::app::formula_action::tip_lines;
    let lines = |text: &str, most| tip_lines(text, most, |line| line.chars().count() <= 8);
    assert_eq!(lines("one two three", 4), ["one two", "three"]);
    assert_eq!(lines("a incomprehensible b", 9), ["a", "incompre", "hensible", "b"]);
    assert_eq!(lines("one two three four five six", 2), ["one two", "three \u{2026}"]);
    assert_eq!(tip_lines("abc", 2, |_| false), ["a", "b \u{2026}"]);
}
