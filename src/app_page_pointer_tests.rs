use super::super::super::session::{Limits, Session};
use super::*;

const LOG: &str = "var log=[];function note(text){log.push(text);document.title=log.join(' ')}
    function by(id){return document.getElementById(id)}
    function name(node){return node===document?'document':node.id||node.localName}
    function watch(types,shown){types.split(' ').forEach(function(type){document.addEventListener(type,function(e){
        if(!e.isTrusted||!(e instanceof MouseEvent)||!e.bubbles||!e.cancelable||!e.composed)throw 'event';
        note(type+':'+name(e.target)+(shown?shown(e):''))})})}";

/// Opens a page in a window, with its own page worker.
pub(super) fn window(markup: &str, script: &str, action: impl FnOnce(&mut App)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let id = session.window_ids().next().unwrap();
    session.with_active(id, |app| {
        app.resize(400, 300);
        let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
        loaded.location = crate::navigation::address("https://example.test/pointer", &crate::navigation::Location::home()).unwrap();
        loaded.base = loaded.location.clone();
        let html = format!("<!DOCTYPE html><title>ready</title><style>body{{margin:0}}</style>{markup}");
        loaded.document = crate::html::parse_loaded_document_with_scripting(&html, true, &|| Ok(())).unwrap();
        loaded.raw = html.into();
        loaded.initial_viewport = None;
        loaded.scripts = vec![crate::loader::Script { node: 0, label: "Pointer".into(), source: format!("{LOG}\n{script}") }];
        assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
        until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
        action(app);
    }).unwrap();
}

pub(super) fn until(app: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ready(app) {
        assert!(Instant::now() < end, "Waiting for {what}: {:?} {}",
            app.native_page_frame().map(|frame| frame.title.clone()), app.status);
        if !(app.poll_native_page() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
    }
}

pub(super) fn logged(app: &mut App, wanted: &str) {
    until(app, wanted, |app| app.native_input_frame().is_some_and(|frame| frame.title == wanted));
}

pub(super) fn press(app: &mut App, x: i32, y: i32) { let top = app.content_top(); app.pointer_down(x, top + y, false); }
pub(super) fn release(app: &mut App, x: i32, y: i32) { let top = app.content_top(); app.pointer_up(x, top + y); }

#[test]
fn content_press_and_release_send_their_events_in_order_with_mouse_data() {
    window("<div id=box style='width:200px;height:100px;border:5px solid;box-sizing:border-box'><b id=inner style='display:block;width:50px;height:20px'>word</b></div>",
        "watch('mousedown mouseup click dblclick auxclick',function(e){
            return [e.detail,e.button,e.buttons,e.clientX,e.clientY,e.offsetX,e.offsetY,e.pageX,e.which,e.ctrlKey].join()})", |app| {
        app.set_press_mouse(AnchorMouseInput { ctrl: true, screen_x: 7.0, screen_y: 8.0, ..Default::default() });
        press(app, 20, 15);
        logged(app, "mousedown:inner1,0,1,20,15,15,10,20,1,true");
        release(app, 20, 15);
        logged(app, "mousedown:inner1,0,1,20,15,15,10,20,1,true mouseup:inner1,0,0,20,15,15,10,20,1,false click:inner1,0,0,20,15,15,10,20,1,false");
    });
}

#[test]
fn second_click_of_a_series_is_a_double_click() {
    window("<div id=box style='width:200px;height:100px'></div><button id=go style='display:block;width:100px;height:40px'>Go</button>",
        "watch('click dblclick',function(e){return e.detail})", |app| {
        for _ in 0..3 { press(app, 50, 50); release(app, 50, 50); }
        logged(app, "click:box1 click:box2 dblclick:box2 click:box3");
        // Another place starts another series.
        for _ in 0..2 { press(app, 50, 120); release(app, 50, 120); }
        logged(app, "click:box1 click:box2 dblclick:box2 click:box3 click:go1 click:go2 dblclick:go2");
    });
}

#[test]
fn click_goes_to_the_nearest_element_that_holds_press_and_release() {
    window("<div id=outer style='width:200px;height:100px'><div id=one style='height:40px'></div><div id=two style='height:40px'></div></div>",
        "watch('mousedown mouseup click')", |app| {
        press(app, 20, 20);
        release(app, 20, 60);
        logged(app, "mousedown:one mouseup:two click:outer");
        press(app, 20, 20);
        release(app, 20, 130);
        logged(app, "mousedown:one mouseup:two click:outer mousedown:one mouseup:html click:html");
        // The window holds the mouse outside of the page.
        press(app, 20, 20);
        release(app, 20, -10);
        logged(app, "mousedown:one mouseup:two click:outer mousedown:one mouseup:html click:html mousedown:one mouseup:html click:html");
    });
}

#[test]
fn stopped_press_keeps_focus_and_selection_and_still_clicks() {
    window("<input id=field style='display:block;width:100px;height:30px;box-sizing:border-box'><div id=tool style='height:40px'>Bold</div><div id=plain style='height:40px'></div>",
        "watch('mousedown click');by('tool').addEventListener('mousedown',function(e){e.preventDefault()});
        by('field').addEventListener('blur',function(){note('blur')});by('field').addEventListener('focus',function(){note('focus')})", |app| {
        press(app, 20, 15);
        release(app, 20, 15);
        logged(app, "mousedown:field focus click:field");
        press(app, 10, 50);
        release(app, 10, 50);
        logged(app, "mousedown:field focus click:field mousedown:tool click:tool");
        // A frame can overtake the answer to the press.
        until(app, "the old selection", |app| app.selection.is_none());
        press(app, 20, 90);
        logged(app, "mousedown:field focus click:field mousedown:tool click:tool mousedown:plain blur");
    });
}

#[test]
fn handlers_can_change_the_page_between_press_and_release() {
    window("<div id=box style='width:200px;height:50px'><i id=old style='display:block;height:50px'></i></div><button id=go style='display:block;width:100px;height:40px'>Go</button>",
        "watch('mousedown mouseup click');by('go').addEventListener('mousedown',function(){this.className='pressed'});
        by('box').addEventListener('mousedown',function(){this.innerHTML='<i id=new style=\"display:block;height:50px\"></i>'})", |app| {
        press(app, 20, 70);
        release(app, 20, 70);
        logged(app, "mousedown:go mouseup:go click:go");
        // The pressed element is gone, so nothing holds press and release.
        press(app, 20, 20);
        release(app, 20, 20);
        logged(app, "mousedown:go mouseup:go click:go mousedown:old mouseup:new");
        press(app, 150, 150);
        release(app, 150, 150);
        logged(app, "mousedown:go mouseup:go click:go mousedown:old mouseup:new mousedown:html mouseup:html click:html");
    });
}

#[test]
fn disabled_controls_and_inert_content_take_no_part() {
    window("<div id=box><button id=off disabled style='display:block;width:100px;height:40px'>Off</button>
        <div id=held style='height:40px'><div id=quiet inert style='height:40px'><b id=deep style='display:block;height:40px'>x</b></div></div></div>",
        "watch('mousedown mouseup click')", |app| {
        press(app, 20, 20);
        release(app, 20, 20);
        press(app, 20, 60);
        release(app, 20, 60);
        logged(app, "mousedown:held mouseup:held click:held");
    });
}

#[test]
fn control_and_label_clicks_carry_the_mouse_and_run_their_default_once() {
    window("<label id=label style='display:block;height:40px'><span id=words style='display:block;height:40px'>Words</span></label><input id=box type=checkbox style='display:block'>",
        "by('label').htmlFor='box';watch('mousedown mouseup click',function(e){return e.target.id=='words'?e.clientX:''});
        by('box').addEventListener('change',function(){note('change:'+this.checked)})", |app| {
        press(app, 20, 20);
        release(app, 20, 20);
        logged(app, "mousedown:words20 mouseup:words20 click:words20 click:box change:true");
    });
}

#[test]
fn button_content_receives_the_events_and_activates_the_button() {
    window("<form id=form><button id=go style='display:block;width:200px;height:60px;padding:0;border:0'><span id=text style='display:block;height:60px'>Send</span></button></form>",
        "watch('mousedown click');by('form').addEventListener('submit',function(e){note('submit');e.preventDefault()})", |app| {
        press(app, 100, 30);
        release(app, 100, 30);
        until(app, "one submission", |app| app.native_input_frame().is_some_and(|frame| frame.title.ends_with(" submit")));
        let title = app.native_input_frame().unwrap().title.clone();
        assert!(title == "mousedown:text click:text submit" || title == "mousedown:go click:go submit", "{title}");
    });
}

#[test]
fn summary_opens_after_its_press_changed_the_page() {
    window("<details id=more><summary id=sum style='height:30px'>More</summary><p>Text</details>",
        "watch('mousedown click');by('sum').addEventListener('mousedown',function(){this.className='down'});
        by('more').addEventListener('toggle',function(){note('open:'+this.open)})", |app| {
        press(app, 30, 10);
        release(app, 30, 10);
        logged(app, "mousedown:sum click:sum open:true");
        // A drag over the summary selects text. It does not close it.
        press(app, 30, 10);
        release(app, 60, 10);
        logged(app, "mousedown:sum click:sum open:true mousedown:sum click:sum");
    });
}

#[test]
fn middle_button_on_content_sends_auxclick() {
    window("<div id=box style='height:100px'></div>", "watch('mousedown mouseup click auxclick',function(e){return [e.button,e.buttons]})", |app| {
        let y = app.content_top() + 20;
        app.middle_anchor_down(20, y);
        app.release_anchor_pointer(None, 20, y, false, AnchorMouseInput { button: 1, ..Default::default() });
        logged(app, "mousedown:box1,4 mouseup:box1,0 auxclick:box1,0");
    });
}

#[test]
fn link_press_can_rewrite_its_address_and_the_click_names_the_inner_element() {
    let html = "<!DOCTYPE html><a id=link href=/before><b id=word>Go</b></a>";
    let mut doc = PageDocument::new(crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap());
    let node = |doc: &PageDocument, id: &str| (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n, "id") == Some(id)).unwrap();
    let (link, word) = (node(&doc, "link"), node(&doc, "word"));
    let script = crate::loader::Script { node: 0, label: "Link".into(), source: format!("{LOG}
        watch('mousedown mouseup click');by('link').onmousedown=function(){{this.href='/after'}}") };
    assert_eq!(doc.turn().start_before_load(crate::scripting::Page::new(), &[script], &crate::csp::PolicySet::default()).errors, 0);
    let page_key = super::super::tests::owner();
    let mut state = InputState::default();
    let pointer = Some(Pointer { node: Some(word), moved: false, mouse: NativeMouseEvent { input: AnchorMouseInput::default(), detail: 1 } });
    let id = |sequence| InputId { page_key, sequence };
    let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
    state.execute(&mut doc, id(1), PageInput::Press { generation, target: Target::Link(link), rect: None,
        x: 0, y: 0, shift: false, button: 0, pointer });
    let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
    let result = state.execute(&mut doc, id(2), PageInput::Anchor { generation, press: id(1), node: link,
        input: AnchorMouseInput::default(), pointer });
    assert_eq!(doc.document.title, "mousedown:word mouseup:word click:word");
    assert!(matches!(result.effect, Some(Effect::Anchor { href, .. }) if href == "/after"));
}

#[test]
fn page_without_scripts_keeps_its_defaults() {
    let mut doc = PageDocument::new(crate::html::parse("<!DOCTYPE html><details id=d><summary id=s>More</summary>Text</details>"));
    let summary = (0..doc.document.nodes.len()).find(|&n| doc.document.is_summary(n)).unwrap();
    let details = (0..doc.document.nodes.len()).find(|&n| doc.document.is_details(n)).unwrap();
    let page_key = super::super::tests::owner();
    let pointer = Some(Pointer { node: Some(summary), moved: false, mouse: NativeMouseEvent { input: AnchorMouseInput::default(), detail: 1 } });
    let mut state = InputState::default();
    let press = InputId { page_key, sequence: 1 };
    state.execute(&mut doc, press, PageInput::Press { generation: None, target: Target::Content(summary), rect: None,
        x: 0, y: 0, shift: false, button: 0, pointer });
    state.execute(&mut doc, InputId { page_key, sequence: 2 }, PageInput::Release { generation: None, press,
        target: Target::Content(summary), form: None, image_point: None, pointer });
    assert!(!doc.document.is_closed_details(details));
}

/// Two presses choose a word, and three a paragraph, in lines that run down or up.
#[test]
fn presses_in_vertical_text_choose_words_and_paragraphs() {
    for mode in ["vertical-rl", "sideways-lr"] {
        window(&format!("<div style='writing-mode:{mode};height:160px'><p>one two<b>three</b>, four</p><p>last</p></div>"), "", |app| {
            for (text, clicks, chosen) in [("three", 2, "twothree"), ("last", 2, "last"), ("three", 3, "one twothree, four")] {
                let frame = app.native_input_frame().unwrap();
                let letter = frame.viewport.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("{text}")).area(1, 2);
                let (x, y) = ((letter.left + letter.right) / 2, (letter.top + letter.bottom) / 2 + app.content_top());
                // A slow machine can end a series, and then it starts again.
                for _ in 0..50 {
                    app.end_series();
                    for _ in 0..clicks { app.pointer_down(x, y, false); app.pointer_up(x, y); }
                    if app.choosing(false) == Some(clicks) { break; }
                }
                assert_eq!(app.selected_text(), chosen, "{mode} {text}");
            }
        });
    }
}

/// The page thread moves the caret of a text area by rows, in level lines and
/// in others.
#[test]
fn keys_move_the_caret_by_rows_of_a_text_area() {
    let [left, up, right, down]: [u32; 4] = [0x25, 0x26, 0x27, 0x28];
    for (mode, [next, row, back]) in [("horizontal-tb", [right, down, up]), ("vertical-rl", [down, left, right]), ("vertical-lr", [down, right, left]), ("sideways-lr", [up, right, left])] {
        window(&format!("<textarea id=t style='writing-mode:{mode};inline-size:120px;block-size:90px'>one\ntwo\nthree</textarea>"),
            "var t=document.getElementById('t');document.addEventListener('selectionchange',function(){});t.focus();t.setSelectionRange(0,0);\
             t.addEventListener('keyup',function(){document.title=t.selectionStart+'-'+t.selectionEnd});", |app| {
            until(app, "the focus", |app| app.native_input_frame().is_some_and(|frame| frame.input_control.is_some()));
            for (key, ctrl, wanted) in [(next, false, "1-1"), (row, false, "5-5"), (row, false, "9-9"), (0x23, false, "13-13"), (0x24, false, "8-8"), (back, false, "4-4"), (0x23, true, "13-13"), (0x24, true, "0-0")] {
                for down in [true, false] {
                    app.key_event(crate::scripting::KeyboardInput { key_code: key, down, ctrl, ..Default::default() });
                }
                until(app, wanted, |app| app.title().contains(wanted));
            }
        });
    }
}

/// Typing and keys scroll a field of the page thread to its caret.
#[test]
fn keys_and_letters_keep_the_caret_of_a_field_in_view() {
    for mode in ["horizontal-tb", "vertical-rl", "vertical-lr", "sideways-lr"] {
        for (markup, enter) in [("<input id=t", false), ("<textarea id=t", true)] {
            window(&format!("{markup} style='writing-mode:{mode};inline-size:90px;block-size:50px'>"), "document.getElementById('t').focus();", |app| {
                until(app, "the focus", |app| app.native_input_frame().is_some_and(|frame| frame.input_control.is_some()));
                let node = app.test_page_read(|doc, _, _| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap());
                let tap = |app: &mut App, code: u32| for down in [true, false] {
                    app.key_event(crate::scripting::KeyboardInput { key_code: code, down, ..Default::default() });
                };
                for _ in 0..30 {
                    app.text_input('m');
                    if enter { tap(app, 0x0d); }
                }
                let read = |app: &mut App| app.test_page_read(move |_, forms, _| { let value = &forms.controls[&node].value; (value.chars.len(), value.cursor, value.offset) });
                until(app, "the text", |app| !app.native_input_pending());
                let (length, cursor, offset) = read(app);
                assert_eq!((length, cursor), if enter { (60, 60) } else { (30, 30) }, "{mode}");
                assert!(offset > 20, "{mode} {markup}: {offset}");
                app.key_event(crate::scripting::KeyboardInput { key_code: 0x24, down: true, ctrl: true, ..Default::default() });
                until(app, "the first letter", |app| !app.native_input_pending());
                assert_eq!(read(app), (length, 0, 0), "{mode} {markup}");
            });
        }
    }
}

/// A page that is busy hears of a click after the window has scrolled on, and
/// its scripts have changed the page meanwhile.
#[test]
fn a_click_reaches_a_busy_page_that_has_scrolled_since() {
    let body = "<style>body{margin:0}button,a{display:block;position:absolute;left:20px;width:120px;height:40px}</style>\
        <button id=still style='position:fixed;top:120px'>fixed</button><button id=moves style='top:40px'>moves</button>\
        <a id=link href='#there' style='top:40px;left:180px'>link</a><p style='position:absolute;top:90px;left:20px' id=plain>plain text</p>\
        <div style='width:1200px;height:3000px'></div>";
    let script = "var log='';for(const id of ['still','moves','link','plain'])document.getElementById(id).addEventListener('click',function(e){log+=' '+id;e.preventDefault();});\
        document.addEventListener('mousedown',function(e){log+=' down'});setInterval(function(){document.title=log+'|'+Math.random();},20);\
        function busy(){var end=Date.now()+300;while(Date.now()<end);}addEventListener('keydown',busy);";
    for (id, name) in [("still", " still"), ("moves", " moves"), ("link", " link"), ("plain", " plain")] {
        for (across, down) in [(0, 25), (30, 0), (15, 60), (0, 0)] {
            window(body, script, |app| {
                until(app, "the page", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
                let node = app.test_page_read(move |doc, _, _| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap());
                let frame = app.native_input_frame().unwrap();
                let rect = frame.viewport.border_rects[node].unwrap();
                let (x, y) = (rect.x + 30, rect.y + rect.height / 2 + app.content_top());
                app.key_event(crate::scripting::KeyboardInput { key_code: 0x10, down: true, shift: true, ..Default::default() });
                app.pointer_down(x, y, false);
                // The window has a way of its own for links.
                if id == "link" { app.release_anchor_pointer(None, x, y, false, AnchorMouseInput::default()); } else { app.pointer_up(x, y); }
                app.set_scroll(down);
                app.set_scroll_x(across);
                until(app, name, |app| app.title().contains(name));
                assert!(app.title().starts_with(&format!("down{name}|")), "{id} {across} {down}: {}", app.title());
            });
        }
    }
}

/// What comes to the place of a click later does not get it.
#[test]
fn a_late_click_does_not_reach_what_came_to_its_place() {
    window("<style>body{margin:0}button{position:absolute;left:20px;width:120px;height:40px}</style><button id=old style='top:40px'>old</button><button id=new style='top:140px'>new</button><div style='height:3000px'></div>",
        "var log='';for(const id of ['old','new'])document.getElementById(id).addEventListener('click',function(){log+=' '+id;});var turns=0;\
         setInterval(function(){turns+=1;document.title=log+'|'+turns;},20);\
         addEventListener('keydown',function(){var a=document.getElementById('old').style,b=document.getElementById('new').style;a.top='140px';b.top='40px';b.width;log+=' changed';var end=Date.now()+300;while(Date.now()<end);});", |app| {
        until(app, "the page", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
        let y = app.content_top() + 60;
        app.key_event(crate::scripting::KeyboardInput { key_code: 0x10, down: true, shift: true, ..Default::default() });
        app.pointer_down(60, y, false);
        app.pointer_up(60, y);
        app.set_scroll(20);
        until(app, "the change", |app| app.title().contains("changed"));
        let turns = |app: &App| app.title().split('|').nth(1).and_then(|count| count.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()).unwrap_or(0);
        let now = turns(app);
        until(app, "more turns", |app| turns(app) > now + 5 && !app.native_input_pending());
        assert!(!app.title().contains("new") && !app.title().contains("old"), "{}", app.title());
    });
}
