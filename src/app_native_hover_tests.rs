//! Real pointer hover uses the same clipped/topmost regions as native activation.
use super::*;

fn install_cursor_page(app: &mut App, html: &str) {
    app.scripts_enabled = true;
    let mut loaded = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
    loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
    loaded.raw = html.into();
    loaded.scripts.clear();
    loaded.initial_viewport = None;
    assert!(app.finish_navigation(NavigationKind::New, loaded, false));
    app.test_wait_for_native_page();
    assert!(app.native_page_active());
}

fn cursor_node(app: &mut App, id: &'static str) -> usize {
    app.test_page_read(move |document, _, _|
        (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap())
}

fn cursor_point(app: &App, node: usize) -> (i32, i32) {
    let frame = app.native_page_frame().unwrap();
    let rect = frame.viewport.border_rects[node].unwrap();
    (rect.x + rect.width - 5, app.content_top() + rect.y + rect.height - 5 - frame.scroll)
}

#[test]
fn native_hover_and_scroll_share_diagnostics_until_script_or_timer_execution() {
    use crate::app::session::{Limits, Session};
    use crate::app::page_worker::{Command, InspectorCommand};
    use std::sync::Arc;
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(640, 440);
        install_cursor_page(app, "<!doctype html><style>body{margin:0}p{height:1200px}p:hover{color:green}</style><p>Pointer test</p>");
        // The text that the page keeps. The window has a copy of its own.
        let report = |app: &mut App| {
            let page_key = app.native_page_key().unwrap();
            let (send, receive) = std::sync::mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |page| {
                send.send(page.script_report.clone()).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            let kept = receive.recv_timeout(std::time::Duration::from_secs(12)).unwrap();
            app.test_wait_for_native_page();
            kept
        };
        let shown = |app: &App| app.native_page_frame().unwrap().script_report.clone().unwrap();
        // Drain startup and resource collection before the first pure paint.
        assert!(app.request_visual_update());
        app.test_wait_for_native_page();
        let first = report(app).unwrap();
        assert_eq!(first, shown(app));
        app.pointer_move(30, app.content_top() + 50, false);
        app.test_wait_for_native_page();
        assert!(Arc::ptr_eq(&first, &report(app).unwrap()));
        app.scroll_by(60);
        app.test_wait_for_native_page();
        assert_eq!(app.native_page_frame().unwrap().scroll, 60);
        assert!(Arc::ptr_eq(&first, &report(app).unwrap()));

        let page_key = app.native_page_key().unwrap();
        app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(
            "console.log('direct'+' output');setTimeout(function(){console.log('timer'+' output');},0);".into()
        ))).map_err(|(reason, _)| reason).unwrap();
        app.try_native_page_command(Command::Timer(page_key)).map_err(|(reason, _)| reason).unwrap();
        app.test_wait_for_native_page();
        assert!(report(app).is_none_or(|kept| !Arc::ptr_eq(&first, &kept)));
        let changed = shown(app);
        assert!(changed.contains("direct output") && changed.contains("timer output"));
        assert!(!first.contains("direct output"));
    }).unwrap();
}

#[test]
fn native_hover_worker_cursor_and_link_status_follow_displayed_geometry() {
    use crate::app::session::{Limits, Session};
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(640, 440);
        install_cursor_page(app, "<!doctype html><title>Cursor geometry</title><style>html,body{margin:0}#link{position:absolute;left:50%;top:90px;display:block;width:120px;height:40px;padding:12px}#link:hover{background:#20a040}#clip{position:absolute;left:20px;top:180px;width:60px;height:35px;overflow:hidden}#clipped{display:block;width:100px;height:35px}#covered,#cover{position:absolute;left:20px;top:240px;width:100px;height:30px}#tail{position:absolute;top:1800px;height:20px}</style><a id=link href=#destination>Link</a><div id=clip><a id=clipped href=#clipped>Clipped</a></div><a id=covered href=#covered>Covered</a><div id=cover></div><div id=tail></div>");
        let link = cursor_node(app, "link");
        let old = cursor_point(app, link);
        assert!(app.wants_hand(old.0, old.1));
        app.pointer_move(old.0, old.1, false);
        assert_eq!(app.hover.as_deref(), Some("#destination"));
        app.test_wait_for_native_page();

        assert!(app.wants_hand(35, app.content_top() + 190));
        assert!(!app.wants_hand(95, app.content_top() + 190));
        assert!(!app.wants_hand(35, app.content_top() + 250));
        assert!(!app.wants_hand(app.width - 5, old.1));

        app.resize(1040, 440);
        assert!(!app.wants_hand(old.0, old.1), "The retired viewport cannot supply a cursor");
        app.test_wait_for_native_page();
        let resized = cursor_point(app, link);
        assert!(resized.0 > old.0 + 100);
        assert!(!app.wants_hand(old.0, old.1));
        assert!(app.wants_hand(resized.0, resized.1));
        app.pointer_move(resized.0, resized.1, false);
        assert_eq!(app.hover.as_deref(), Some("#destination"));
        app.test_wait_for_native_page();

        app.scroll_by(100);
        assert_eq!(app.scroll, 100);
        assert!(!app.wants_hand(resized.0, resized.1));
        assert!(app.wants_hand(resized.0, resized.1 - 100), "The cursor follows the shifted pixels");
        app.test_wait_for_native_page();
        let scrolled = cursor_point(app, link);
        assert_eq!(scrolled.1, resized.1 - 100);
        assert!(app.wants_hand(scrolled.0, scrolled.1));
        assert!(!app.wants_hand(resized.0, resized.1));
        app.pointer_move(scrolled.0, scrolled.1, false);
        assert_eq!(app.hover.as_deref(), Some("#destination"));
        app.pointer_move(35, app.content_top() + 150, false);
        assert!(app.hover.is_none());
    }).unwrap();
}

#[test]
fn native_hover_worker_cursor_preserves_current_control_eligibility() {
    use crate::app::session::{Limits, Session};
    use crate::app::page_worker::{Command, InspectorCommand};
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(640, 440);
        install_cursor_page(app, "<!doctype html><title>Cursor controls</title><style>html,body{margin:0}button,input,select,textarea{display:block;width:180px;height:30px;margin:8px}</style><a href=#outer><button id=button tabindex=-1>Button</button><button id=disabled disabled>Disabled</button><input id=text><textarea id=area>Text</textarea><select id=select><option>One</option></select></a>");
        let button = cursor_node(app, "button");
        let disabled = cursor_node(app, "disabled");
        for (id, expected) in [("button", true), ("disabled", false), ("text", false), ("area", false), ("select", true)] {
            let node = cursor_node(app, id);
            let point = cursor_point(app, node);
            assert_eq!(app.wants_hand(point.0, point.1), expected, "{id}");
        }
        app.test_wait_for_native_page();
        let page_key = app.native_page_key().unwrap();
        app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(
            "document.getElementById('button').disabled=true;document.getElementById('disabled').disabled=false;".into()
        ))).map_err(|(reason, _)| reason).unwrap();
        app.test_wait_for_native_page();
        let button_point = cursor_point(app, button);
        let enabled_point = cursor_point(app, disabled);
        assert!(!app.wants_hand(button_point.0, button_point.1));
        assert!(app.wants_hand(enabled_point.0, enabled_point.1));
    }).unwrap();
}

#[test]
fn native_hover_worker_resize_rechecks_stationary_pointer_and_keeps_real_editor_focus() {
    use crate::app::session::{Limits, Session};
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(640, 440);
        app.scripts_enabled = true;
        let mut loaded = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
        let html = "<!doctype html><title>Worker hover resize</title><style>html,body{margin:0}input{position:absolute;left:50%;top:40px;width:100px;height:30px}input:hover{background:#20a040}</style><input id=q value=seed>";
        loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        loaded.raw = html.into();
        loaded.scripts.clear();
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        app.test_wait_for_native_page();
        let node = app.test_page_read(|doc, _, _|
            (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("q")).unwrap());
        let rect = app.native_page_frame().unwrap().viewport.controls.iter()
            .find(|r| r.node == node).unwrap();
        let (old_x, y) = (rect.x + 10, app.content_top() + rect.y + 10);
        app.pointer_move(old_x, y, false);
        app.test_wait_for_native_page();
        assert_eq!(app.test_page_read(|doc, _, _| doc.native_hover.get()), Some(node));
        app.resize(1040, 440);
        app.test_wait_for_native_page();
        app.refresh_native_hover();
        app.test_wait_for_native_page();
        assert_ne!(app.test_page_read(|doc, _, _| doc.native_hover.get()), Some(node));
        let rect = app.native_page_frame().unwrap().viewport.controls.iter()
            .find(|r| r.node == node).unwrap();
        let new_x = rect.x + 10;
        assert!(new_x > old_x + 100);
        app.pointer_down(new_x, y, false);
        app.pointer_up(new_x, y);
        app.test_wait_for_native_page();
        let (hover, focus, value) = app.test_page_read(move |doc, forms, _|
            (doc.native_hover.get(), doc.native_focus.get(), forms.controls[&node].value.text().to_owned()));
        assert_eq!(hover, Some(node));
        assert_eq!(focus, Some(node));
        assert_eq!(value, "seed");
    }).unwrap();
}

fn eval(app: &mut App, source: &str) {
    let p = app.scripting.as_mut().unwrap();
    let out = p.console_eval(&mut app.document, &mut app.forms, source);
    assert_eq!(out.errors, 0, "{}", p.report());
}
#[test]
fn native_hover_actual_app_transparent_cover_ancestors_clips_editor_and_leave() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-native-hover-app-{}.html",
        std::process::id()
    )));
    std::fs::write(&file.0,r#"<html><head><style>html,body{margin:0;background:#fff}#wrap{position:absolute;left:20px;top:110px;width:240px;height:80px;color:#e03040}#wrap:hover{color:#20a040}#under,#cover{position:absolute;left:10px;top:10px;width:100px;height:40px}#under{display:block;background:#2040e0}#cover:hover{background:#20a040}#empty{position:absolute;left:140px;top:10px;width:60px;height:40px}#empty:hover{background:#e03040}#clip{position:absolute;left:20px;top:220px;width:60px;height:40px;overflow:hidden}#inside{position:absolute;left:45px;top:0;display:block;width:50px;height:30px;background:#2040e0}#neighbor{position:absolute;left:300px;top:120px;width:140px;height:32px}</style></head><body><div id=wrap><a id=under href=#destination></a><div id=cover></div><div id=empty></div></div><div id=clip><a id=inside href=#destination></a></div><input id=neighbor value=seed><div id=destination></div></body></html>"#).unwrap();
    let mut app = App::new();
    app.resize(640, 440);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    eval(&mut app,"var wrap=document.getElementById('wrap'),under=document.getElementById('under'),cover=document.getElementById('cover'),empty=document.getElementById('empty'),inside=document.getElementById('inside');");
    let neighbor = (0..app.document.nodes.len())
        .find(|&n| app.document.attr(n, "id") == Some("neighbor"))
        .unwrap();
    let r = app
        .page
        .controls
        .iter()
        .find(|r| r.node == neighbor)
        .unwrap();
    let (x, y) = (r.x + 12, app.content_top() + r.y + 12 - app.scroll);
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    app.paste("edited native");
    let v = &app.forms.controls[&neighbor].value;
    let editor = (v.text(), v.cursor, v.anchor, v.offset);
    let y = app.content_top() + 135 - app.scroll;
    assert!(app.pointer_move(40, y, false));
    assert_eq!(app.page.link_node_at(40, 135), None);
    eval(&mut app,"if(!cover.matches(':hover')||!wrap.matches(':hover')||under.matches(':hover')||getComputedStyle(wrap).color!=='rgb(32, 160, 64)')throw 'paint-owned covered hover';under.dispatchEvent(new Event('mouseover',{bubbles:true}));if(!cover.matches(':hover')||under.matches(':hover'))throw 'synthetic hover changed native pointer';");
    let canvas = app.draw();
    assert_eq!(
        canvas.pixels[(app.content_top() + 135 - app.scroll) as usize * canvas.width + 40]
            & 0xffffff,
        0x20a040
    );
    let y = app.content_top() + 135 - app.scroll;
    app.pointer_move(175, y, false);
    eval(&mut app,"if(!empty.matches(':hover')||cover.matches(':hover')||!wrap.matches(':hover'))throw 'transparent ordinary box hover';");
    let canvas = app.draw();
    assert_eq!(
        canvas.pixels[(app.content_top() + 135 - app.scroll) as usize * canvas.width + 175]
            & 0xffffff,
        0xe03040
    );
    let y = app.content_top() + 230 - app.scroll;
    app.pointer_move(70, y, false);
    eval(
        &mut app,
        "if(!inside.matches(':hover'))throw 'clipped visible target';",
    );
    app.pointer_move(95, y, false);
    eval(
        &mut app,
        "if(inside.matches(':hover'))throw 'hover escaped overflow clip';",
    );
    assert_eq!(app.page.link_node_at(95, 230), None);
    assert!(app.pointer_leave());
    eval(&mut app,"if(cover.matches(':hover')||empty.matches(':hover')||wrap.matches(':hover')||inside.matches(':hover'))throw 'native window leave';");
    let v = &app.forms.controls[&neighbor].value;
    assert_eq!((v.text(), v.cursor, v.anchor, v.offset), editor);
}

#[test]
fn native_hover_without_hover_rules_tracks_queries_without_invalidating_native_geometry() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-native-hover-plain-{}.html",
        std::process::id()
    )));
    std::fs::write(&file.0,"<html><head><style>html,body{margin:0}p{height:40px}</style></head><body><p id=target>Plain native text</p></body></html>").unwrap();
    let mut app = App::new();
    app.resize(640, 400);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    let node = (0..app.document.nodes.len())
        .find(|&n| app.document.attr(n, "id") == Some("target"))
        .unwrap();
    let r = app.page.border_rects[node].unwrap();
    let scope = std::rc::Rc::clone(&app.anchor_geometry_scope);
    app.pointer_move(r.x + 3, app.content_top() + r.y + 3 - app.scroll, false);
    assert!(std::rc::Rc::ptr_eq(&scope, &app.anchor_geometry_scope));
    eval(&mut app,"if(!document.getElementById('target').matches(':hover'))throw 'real hover without CSS consumer';");
}
#[test]
fn native_hover_without_scripting_keeps_captured_text_selection_on_window_leave() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-native-hover-selection-{}.html",
        std::process::id()
    )));
    std::fs::write(&file.0,"<html><head><style>p{color:#e03040}p:hover{color:#20a040}</style></head><body><p>Selectable native words stay stable.</p></body></html>").unwrap();
    let mut app = App::new();
    app.resize(640, 400);
    app.set_javascript_enabled(false);
    app.open(&file.0);
    assert!(!app.document.scripting_enabled);
    let run = &app.page.runs[0];
    let (x, y, end) = (
        run.x + 2,
        app.content_top() + run.y + run.height() / 2 - app.scroll,
        run.x + run.width().min(60) - 2,
    );
    app.pointer_down(x, y, false);
    app.pointer_move(end, y, true);
    assert_eq!(app.page.runs[0].color, 0x20a040);
    let before = app.selection.map(|s| s.ordered());
    assert!(before.is_some());
    app.pointer_leave();
    assert!(matches!(app.drag, Drag::Text { .. }));
    assert_eq!(app.selection.map(|s| s.ordered()), before);
    assert_eq!(app.page.runs[0].color, 0xe03040);
}

#[test]
fn native_hover_rechecks_a_stationary_pointer_when_native_scroll_changes_the_displayed_target() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-native-hover-scroll-{}.html",
        std::process::id()
    )));
    std::fs::write(&file.0,"<html><head><style>html,body{margin:0}#target{position:absolute;left:20px;top:80px;width:100px;height:40px}#target:hover{background:#20a040}#tail{position:absolute;top:1000px;height:20px}</style></head><body><div id=target></div><div id=tail></div></body></html>").unwrap();
    let mut app = App::new();
    app.resize(640, 400);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    let y = app.content_top() + 95;
    app.pointer_move(40, y, false);
    eval(&mut app,"var target=document.getElementById('target');if(!target.matches(':hover'))throw 'initial native hover';");
    app.scroll_by(200);
    eval(
        &mut app,
        "if(target.matches(':hover'))throw 'scroll left stale hover';",
    );
    app.scroll_by(-200);
    eval(
        &mut app,
        "if(!target.matches(':hover'))throw 'scroll did not restore actual hover';",
    );
}
