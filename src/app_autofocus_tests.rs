//! Scripts, `autofocus` and hidden elements move the focus in a window.
use super::tests::{logged, press, release, until, window};
use super::*;
use super::super::super::session::{Limits, Session};

const WATCH: &str = "['focus','blur','change'].forEach(function(type){document.addEventListener(type,function(e){
    note({focus:'+',blur:'-',change:'*'}[type]+name(e.target))},true)});";

fn key(app: &mut App, key: &str, code: u32) {
    for down in [true, false] {
        app.key_event(KeyboardInput { down, key: key.into(), code: key.into(), key_code: code, ..Default::default() });
    }
}

fn letter(app: &mut App, letter: char) {
    app.key_event(KeyboardInput { down: true, key: letter.into(), code: "Key".into(), key_code: letter.to_ascii_uppercase() as u32, ..Default::default() });
    let translation = app.take_native_translation().expect("a typed key");
    app.native_key_unit(translation.key, letter as u16);
    app.key_event(KeyboardInput { down: false, key: letter.into(), code: "Key".into(), key_code: letter.to_ascii_uppercase() as u32, ..Default::default() });
}

fn outlined(app: &App) -> bool {
    app.native_page_frame().is_some_and(|frame| frame.canvas.pixels.iter().any(|pixel| pixel & 0xffffff == 0x178b78))
}

fn focused(app: &App) -> Option<usize> { app.native_input_frame().and_then(|frame| frame.native_focus) }

#[test]
fn a_script_gives_the_focus_to_a_link_that_enter_follows() {
    window("<style>div,a{display:block;height:30px}</style><div id=go>Go</div><a id=link href='#part'>Link</a><div style='height:2000px'></div><div id=far tabindex=-1>Far</div>",
        &format!("{WATCH}by('go').addEventListener('click',function(){{by('link').focus({{focusVisible:true}});note(document.activeElement.id)}});
            by('link').addEventListener('click',function(e){{e.preventDefault();note('followed');by('far').focus()}})"), |app| {
        press(app, 10, 10);
        release(app, 10, 10);
        logged(app, "+link link");
        until(app, "an outline", outlined);
        key(app, "Enter", 13);
        logged(app, "+link link followed -link +far");
        until(app, "the far element", |app| app.scroll > 1000);
    });
}

#[test]
fn an_edit_is_told_on_the_way_out_and_by_enter() {
    window("<form id=form><input id=one autofocus><input id=two><button id=go tabindex=-1>Go</button></form>",
        &format!("{WATCH}by('form').addEventListener('submit',function(e){{e.preventDefault();note('sent '+by('one').value)}});"), |app| {
        logged(app, "+one");
        letter(app, 'a');
        letter(app, 'b');
        key(app, "Enter", 13);
        logged(app, "+one *one sent ab");
        // Enter told the page of this text already.
        key(app, "Tab", 9);
        logged(app, "+one *one sent ab -one +two");
        letter(app, 'c');
        key(app, "Tab", 9);
        logged(app, "+one *one sent ab -one +two *two -two");
    });
}

#[test]
fn autofocus_works_in_a_page_without_scripts() {
    let fields = "<!DOCTYPE html><style>input{display:block}#two:focus{margin-left:50px}</style><p>Text</p><input id=one disabled autofocus><input id=two autofocus><input id=three autofocus>";
    for (sandbox, fragment, focused) in [(None, None, true), (Some("sandbox"), None, false), (None, Some("three"), false)] {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let id = session.window_ids().next().unwrap();
        session.with_active(id, |app| {
            app.resize(400, 300);
            app.set_javascript_enabled(false);
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), false).unwrap();
            let address = format!("https://example.test/plain{}", fragment.map_or(String::new(), |part: &str| format!("#{part}")));
            loaded.location = crate::navigation::address(&address, &crate::navigation::Location::home()).unwrap();
            loaded.base = loaded.location.clone();
            loaded.document = crate::html::parse_loaded_document_with_scripting(fields, false, &|| Ok(())).unwrap();
            loaded.raw = fields.into();
            loaded.initial_viewport = None;
            loaded.scripts = Vec::new();
            if let Some(sandbox) = sandbox { loaded.csp.add_header(sandbox); }
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| !frame.viewport.controls.is_empty()));
            let frame = app.native_input_frame().unwrap();
            // Only the second field moves when it has the focus.
            let moved = frame.viewport.controls.iter().find(|rect| rect.x > 40).map(|rect| rect.node);
            assert_eq!(moved.is_some(), focused, "{sandbox:?} {fragment:?}");
            assert_eq!(frame.native_focus, moved);
        }).unwrap();
    }
}

#[test]
fn an_element_that_is_hidden_loses_the_focus_without_an_event() {
    window("<style>a{display:block;height:30px}</style><a id=one href=/1>One</a><a id=two href=/2>Two</a><a id=three href=/3>Three</a>",
        &format!("{WATCH}by('two').addEventListener('keydown',function(e){{if(e.key==='h')this.style.display='none';if(e.key==='i')this.inert=true}});by('two').focus()"), |app| {
        logged(app, "+two");
        key(app, "h", 0x48);
        until(app, "no focus", |app| focused(app).is_none());
        key(app, "Tab", 9);
        logged(app, "+two +three");
    });
    for change in ["style.display='none'", "style.visibility='hidden'", "hidden=true", "inert=true", "disabled=true"] {
        window("<input id=one><input id=two><input id=three>",
            &format!("{WATCH}by('two').addEventListener('keydown',function(e){{e.preventDefault();this.{change}}},{{once:true}});by('two').focus()"), |app| {
            logged(app, "+two");
            key(app, "h", 0x48);
            until(app, change, |app| app.native_input_frame().is_some_and(|frame| frame.native_focus.is_none()));
            key(app, "Tab", 9);
            logged(app, "+two +three");
        });
    }
}

#[test]
fn a_control_without_a_size_keeps_the_focus() {
    window("<input type=checkbox id=box style='position:absolute;opacity:0;width:0;height:0;margin:0;padding:0;border:0'><p id=text>Text</p>",
        &format!("{WATCH}by('box').addEventListener('keydown',function(){{note('key')}});by('box').focus();by('box').addEventListener('click',function(){{by('text').textContent='Changed';note('click')}})"), |app| {
        logged(app, "+box");
        for _ in 0..3 { app.reflow(); until(app, "a new frame", |app| app.native_input_frame().is_some()); }
        key(app, " ", 0x20);
        logged(app, "+box key click *box");
        assert!(focused(app).is_some());
    });
}
