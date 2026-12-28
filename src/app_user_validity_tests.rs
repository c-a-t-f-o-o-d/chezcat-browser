//! `:user-valid` and `:user-invalid` in a window, with the input of a user.
use super::tests::{logged, press, release, until, window};
use super::*;
use super::super::super::session::{Limits, Session};

/// Controls are 100 pixels wide, 60 once they are right and 40 once they are wrong.
const LOOK: &str = "<style>*{border:0;padding:0;margin:0}input,textarea,select,button{display:block;box-sizing:border-box;width:100px;height:20px}
    :user-valid{width:60px}:user-invalid{width:40px}</style>";
const TELL: &str = "function tell(types){types.split(' ').forEach(function(type){document.addEventListener(type,function(e){
    var a=by('a');note(type+':'+name(e.target)+(a.matches(':user-valid')?'+':a.matches(':user-invalid')?'-':'')+a.offsetWidth)},true)})}";

fn key(app: &mut App, key: &str, code: u32) {
    for down in [true, false] {
        app.key_event(KeyboardInput { down, key: key.into(), code: key.into(), key_code: code, ..Default::default() });
    }
}

fn letter(app: &mut App, letter: char) {
    let input = |down| KeyboardInput { down, key: letter.into(), code: "Key".into(), key_code: letter.to_ascii_uppercase() as u32, ..Default::default() };
    app.key_event(input(true));
    let translation = app.take_native_translation().expect("a typed key");
    app.native_key_unit(translation.key, letter as u16);
    app.key_event(input(false));
}

/// Waits until the controls of the page have these widths.
fn widths(app: &mut App, wanted: &[i32], what: &str) {
    let found = |app: &App| app.native_input_frame().map(|frame| {
        let mut controls: Vec<_> = frame.viewport.controls.iter().map(|control| control.node).collect();
        controls.sort();
        controls.dedup();
        controls.iter().map(|&node| frame.viewport.border_rects[node].map_or(0, |rect| rect.width)).collect::<Vec<_>>()
    });
    let end = Instant::now() + Duration::from_secs(20);
    while app.native_input_pending() || found(app).as_deref() != Some(wanted) {
        assert!(Instant::now() < end, "{what}: {:?} is not {wanted:?}, {:?}", found(app), app.native_page_frame().map(|frame| frame.title.clone()));
        if !(app.poll_native_page() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
    }
}

/// Clicks an element in its middle.
fn click(app: &mut App, id: &'static str) {
    let node = app.test_page_read(move |doc, _, _| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap());
    let rect = app.native_page_frame().unwrap().viewport.border_rects[node].unwrap();
    let (x, y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    press(app, x, y);
    release(app, x, y);
}

/// Opens a page that has no scripts, in a window that allows none.
fn plain(markup: &str, action: impl FnOnce(&mut App)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let id = session.window_ids().next().unwrap();
    session.with_active(id, |app| {
        app.resize(400, 300);
        app.set_javascript_enabled(false);
        let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), false).unwrap();
        loaded.location = crate::navigation::address("https://example.test/plain", &crate::navigation::Location::home()).unwrap();
        loaded.base = loaded.location.clone();
        loaded.document = crate::html::parse_loaded_document_with_scripting(markup, false, &|| Ok(())).unwrap();
        loaded.raw = markup.into();
        loaded.initial_viewport = None;
        loaded.scripts = Vec::new();
        assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
        until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| !frame.viewport.controls.is_empty()));
        action(app);
    }).unwrap();
}

#[test]
fn a_field_tells_whether_it_is_right_when_the_user_leaves_it() {
    window(&format!("{LOOK}<input id=a type=email><input id=b required>"), &format!("{TELL}tell('input change blur')"), |app| {
        click(app, "a");
        letter(app, 'x');
        logged(app, "input:a100");
        widths(app, &[100, 100], "a field while the user types");
        key(app, "Tab", 9);
        logged(app, "input:a100 change:a-40 blur:a-40");
        widths(app, &[40, 100], "a wrong field that the user has left");
        // Nothing was changed in the second one.
        key(app, "Tab", 9);
        widths(app, &[40, 100], "a field that the user has only visited");
        // From now on the first one follows its text.
        click(app, "a");
        key(app, "End", 0x23);
        for part in ['@', 'y'] { letter(app, part); }
        widths(app, &[60, 100], "a field that is right now");
    });
}

#[test]
fn enter_and_a_chosen_option_complete_a_change() {
    window(&format!("{LOOK}<input id=a pattern=[0-9]><select id=s required><option value=''>-<option>1<option disabled>2</select>"),
        &format!("{TELL}tell('input change')"), |app| {
        click(app, "a");
        letter(app, 'x');
        key(app, "Enter", 13);
        logged(app, "input:a100 change:a-40");
        widths(app, &[40, 100], "a wrong field after Enter");
        key(app, "Tab", 9);
        key(app, "ArrowDown", 0x28);
        logged(app, "input:a100 change:a-40 input:s-40 change:s-40");
        widths(app, &[40, 60], "a list with a chosen option");
        key(app, "ArrowUp", 0x26);
        widths(app, &[40, 40], "a list without a value");
    });
}

#[test]
fn a_form_that_the_user_sends_shows_all_that_is_wrong_and_reset_clears_it() {
    let form = "<input id=a required><textarea id=b required>x</textarea><input id=c type=checkbox required><select id=s required><option value=''>-</select><button id=go>Go</button><button id=back type=reset>Back</button></form>";
    for (attribute, events) in [("", "invalid:a-40 invalid:c-40 invalid:s-40"), ("novalidate", "submit:f-40")] {
        window(&format!("{LOOK}<form id=f {attribute}>{form}<input id=other required>"),
            &format!("{TELL}tell('invalid submit reset keydown');by('f').addEventListener('submit',function(e){{e.preventDefault()}})"), |app| {
            widths(app, &[100; 7], "a form that nobody has touched");
            click(app, "go");
            logged(app, events);
            widths(app, &[40, 60, 40, 40, 100, 100, 100], "a form that was sent");
            click(app, "back");
            logged(app, &format!("{events} reset:f-40"));
            widths(app, &[100; 7], "a form after its reset");
            key(app, "Shift", 0x10);
            logged(app, &format!("{events} reset:f-40 keydown:back100"));
        });
    }
}

#[test]
fn a_page_without_scripts_shows_what_is_wrong_too() {
    plain(&format!("<!DOCTYPE html>{LOOK}<form><input id=a pattern=[0-9]><input id=b required><button>Go</button></form>"), |app| {
        click(app, "a");
        letter(app, 'x');
        widths(app, &[100, 100, 100], "a field while the user types");
        key(app, "Tab", 9);
        widths(app, &[40, 100, 100], "a wrong field that the user has left");
        click(app, "a");
        key(app, "Backspace", 8);
        letter(app, '1');
        key(app, "Enter", 13);
        widths(app, &[60, 40, 100], "a form that the user has sent");
    });
}

#[test]
fn enter_completes_a_change_without_scripts_and_without_a_form() {
    plain(&format!("<!DOCTYPE html>{LOOK}<input id=a pattern=[0-9]><textarea id=b maxlength=1></textarea>"), |app| {
        click(app, "a");
        letter(app, 'x');
        key(app, "Enter", 13);
        widths(app, &[40, 100], "a wrong field after Enter");
        // A script is not needed to follow the text from there on.
        key(app, "Backspace", 8);
        letter(app, '1');
        widths(app, &[60, 100], "a field that is right now");
        key(app, "Tab", 9);
        letter(app, 'y');
        key(app, "Tab", 9);
        widths(app, &[60, 60], "a text area that the user has left");
    });
}

#[test]
fn a_filled_password_stays_marked_when_the_page_shows_it() {
    let mut page = crate::scripting::Page::new();
    let mut doc = crate::html::parse("<!DOCTYPE html><title>t</title><body><input id=a type=password>");
    doc.scripting_enabled = true;
    let mut forms = crate::forms::Forms::new(&doc);
    page.start(&mut doc, &mut forms, &[]);
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    forms.fill(node, "secret").unwrap();
    for (source, wanted) in [("a.type='text'", "true"), ("a.type='password';a.value=a.value", "true"), ("a.value='other'", "false")] {
        let outcome = page.console_eval(&mut doc, &mut forms, &format!("var a=document.getElementById('a');{source};document.title=String(a.matches(':autofill'))"));
        assert_eq!((outcome.errors, doc.title.as_str()), (0, wanted), "{source}\n{}", page.report());
    }
}

#[test]
fn scripts_send_forms_and_change_controls() {
    let mut page = crate::scripting::Page::new();
    let mut doc = crate::html::parse("<!DOCTYPE html><title>t</title><body><form id=f novalidate><input id=a required><input id=b type=email></form>");
    doc.scripting_enabled = true;
    let mut forms = crate::forms::Forms::new(&doc);
    page.start(&mut doc, &mut forms, &[]);
    for (source, wanted) in [
        ("a.checkValidity();a.reportValidity();a.value='x';a.value='';f.checkValidity();", "/"),
        // submit() sends the form without a check, and the page may go on.
        ("f.onsubmit=function(){return false};f.requestSubmit();", "b/a"),
        ("a.value='x';b.value='x'", "a/b"),
        // The mark belongs to the element and not to its type.
        ("b.type='password'", "ab/"),
        ("b.type='checkbox';b.required=true", "a/b"),
        ("b.type='text';b.required=false", "ab/"),
        ("a.disabled=true", "b/"),
        ("a.disabled=false;f.onreset=function(){return false};f.reset()", "ab/"),
        ("f.onreset=null;f.reset()", "/"),
    ] {
        let source = format!("var f=document.getElementById('f'),a=document.getElementById('a'),b=document.getElementById('b');{source};
            document.title=[':user-valid',':user-invalid'].map(function(s){{return Array.prototype.map.call(document.querySelectorAll(s),function(e){{return e.id}}).join('')}}).join('/')");
        let outcome = page.console_eval(&mut doc, &mut forms, &source);
        assert_eq!((outcome.errors, doc.title.as_str()), (0, wanted), "{source}\n{}", page.report());
    }
}
