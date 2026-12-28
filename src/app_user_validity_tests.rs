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
        ("b.type='hidden';b.name='n';b.value='x'", "a/"),
        ("b.type='text'", "ab/"),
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

#[test]
fn copies_of_controls_keep_their_state_and_not_the_marks_of_the_user() {
    let markup = "<!DOCTYPE html><title>t</title><body><form id=f novalidate><input id=text value=d><input id=pass type=password value=d><input id=box type=checkbox><input id=radio type=radio name=r><textarea id=area>d</textarea><select id=list><option>1<option id=two>2</select><input id=hidden type=hidden value=d></form><div id=place></div>";
    // The last script changes the default. Only state that nobody has changed follows it.
    for (id, change, reads, was, there, default, after) in [
        ("text", "e.value='x'", "[e.value,e.defaultValue]", "x,d", "x,d", "c.defaultValue='new'", "x,new"),
        ("pass", "e.value='x'", "[e.value,e.defaultValue]", "x,d", "x,d", "c.defaultValue='new'", "x,new"),
        ("area", "e.value='x'", "[e.value,e.defaultValue]", "x,d", "x,d", "c.defaultValue='new'", "x,new"),
        ("text", "", "[e.value,e.defaultValue]", "d,d", "d,d", "c.defaultValue='new'", "new,new"),
        ("box", "e.checked=true;e.indeterminate=true", "[e.checked,e.defaultChecked,e.indeterminate,e.matches(':indeterminate')]", "true,false,true,true", "true,false,true,true", "c.defaultChecked=true;c.defaultChecked=false", "true,false,true,true"),
        ("box", "e.indeterminate=true", "[e.checked,e.defaultChecked,e.indeterminate]", "false,false,true", "false,false,true", "c.defaultChecked=true", "true,true,true"),
        ("radio", "e.checked=true;e.indeterminate=true", "[e.checked,e.defaultChecked,e.indeterminate]", "true,false,true", "true,false,true", "c.defaultChecked=true;c.defaultChecked=false", "true,false,true"),
        // An input of another type has these states too.
        ("text", "e.checked=true;e.indeterminate=true", "[e.checked,e.defaultChecked,e.indeterminate]", "true,false,true", "true,false,true", "c.type='checkbox'", "true,false,true"),
        // A list has no steps of its own, so its options follow their attributes.
        ("list", "e.selectedIndex=1", "[e.selectedIndex,e.value]", "1,2", "0,1", "", "0,1"),
        ("hidden", "e.value='x'", "[e.value,e.defaultValue]", "x,x", "x,x", "c.defaultValue='new'", "new,new"),
    ] {
        for copy in ["e.cloneNode(true)", "e.cloneNode(false)", "document.importNode(e,true)", "f.cloneNode(true).querySelector('#'+e.id)",
            "document.importNode(document.cloneNode(true).getElementById(e.id),true)"] {
            // The default of these two is their content, which such a copy does not have.
            if matches!(id, "list" | "area") && copy.contains("false") { continue; }
            // These two cannot come from another document yet.
            if matches!(id, "radio" | "hidden") && copy.contains("getElementById") { continue; }
            let mut page = crate::scripting::Page::new();
            let mut doc = crate::html::parse(markup);
            doc.scripting_enabled = true;
            let mut forms = crate::forms::Forms::new(&doc);
            page.start(&mut doc, &mut forms, &[]);
            let source = format!("var f=document.getElementById('f'),e=document.getElementById('{id}');function read(e){{return {reads}.join()}}function marks(e){{return e.matches(':user-valid')||e.matches(':user-invalid')}}
                {change};f.onsubmit=function(){{return false}};f.requestSubmit();var was=read(e),own=marks(e),c={copy},there=read(c),mark=marks(c);document.getElementById('place').appendChild(c);
                mark=mark||marks(c);var placed=read(c);{default};document.title=[was,own,there,placed,mark,read(c),read(e)].join(' ')");
            let outcome = page.console_eval(&mut doc, &mut forms, &source);
            assert_eq!((outcome.errors, doc.title.clone()), (0, format!("{was} {} {there} {there} false {after} {was}", id != "hidden")), "{id} {change} {copy}\n{}", page.report());
        }
    }
}

#[test]
fn a_reset_sees_the_changes_that_its_listeners_make() {
    let markup = "<!DOCTYPE html><title>t</title><body><form id=f novalidate><input id=a value=d><input id=b type=checkbox checked><select id=s><option>1<option id=o selected>2</select><textarea id=t>d</textarea><output id=u>d</output></form><form id=g><input id=z value=d></form><input id=out value=d>";
    for (listener, script, wanted) in [
        // What a listener writes is reset too, and a new default counts.
        ("a.value='late';b.checked=false;s.selectedIndex=0;t.value='late';u.value='late'", "f.reset()", "d true 1 d d | x x | 1"),
        ("a.defaultValue='new';b.defaultChecked=false;t.defaultValue='new';u.defaultValue='new'", "f.reset()", "new false 1 new new | x x | 1"),
        // The form of a control is the one it has after the event.
        ("a.setAttribute('form','g');out.setAttribute('form','f')", "f.reset()", "x true 1 d d | x d | 1"),
        ("a.remove()", "f.reset()", "x true 1 d d | x x | 1"),
        // A reset inside of itself does nothing, and one of another form is complete at once.
        ("f.reset();log+=a.value", "f.reset()", "d true 1 d d | x x | 1x"),
        ("g.reset();log+=z.value+a.value", "f.reset()", "d true 1 d d | d x | 1dx"),
        // The next one runs after a canceled one.
        ("if(n===1)e.preventDefault()", "f.reset();log+=a.value;f.reset()", "d true 1 d d | x x | 1x2"),
    ] {
        let mut page = crate::scripting::Page::new();
        let mut doc = crate::html::parse(markup);
        doc.scripting_enabled = true;
        let mut forms = crate::forms::Forms::new(&doc);
        page.start(&mut doc, &mut forms, &[]);
        let source = format!("function by(id){{return document.getElementById(id)}}var f=by('f'),g=by('g'),a=by('a'),b=by('b'),s=by('s'),t=by('t'),u=by('u'),z=by('z'),out=by('out'),log='',n=0;
            a.value=z.value=out.value=t.value=u.value='x';b.checked=false;s.selectedIndex=0;
            f.onreset=function(e){{n++;log+=n;{listener}}};{script};
            document.title=[a.value,b.checked,s.selectedIndex,t.value,u.value].join(' ')+' | '+[z.value,out.value].join(' ')+' | '+log");
        let outcome = page.console_eval(&mut doc, &mut forms, &source);
        assert_eq!((outcome.errors, doc.title.as_str()), (0, wanted), "{listener}\n{}", page.report());
    }
}
