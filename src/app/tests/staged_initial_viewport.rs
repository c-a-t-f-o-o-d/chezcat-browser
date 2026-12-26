use super::*;
use std::time::{Duration, Instant};

fn document_delivery(app: &mut App) -> loader::Poll {
    let start = Instant::now();
    loop {
        let poll = app.worker.as_ref().expect("network loader").poll();
        if poll.document.is_some() { return poll; }
        assert!(poll.completed.is_none(), "loader finished without delivering a document");
        app.apply_loader_poll(poll);
        assert!(start.elapsed() < Duration::from_secs(5), "{}", app.status);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn staged_initial_viewport_app_adopts_exact_geometry_and_rejects_a_resize() {
    let site = LiveSite::new();
    for resize in [false, true] {
        let mut app = App::new();
        app.resize(640, 480);
        app.open_address(&format!("{}/initial-viewport", site.url));
        let poll = document_delivery(&mut app);
        let loaded = &poll.document.as_ref().unwrap().1;
        let snapshot = loaded.initial_viewport.as_ref().expect("worker prepared initial layout").computed_snapshot();
        if resize { app.resize(900, 480); }
        assert!(app.apply_loader_poll(poll));
        let node = |name| (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(name)).unwrap();
        let link = node("probe");
        assert_eq!(snapshot.shares_snapshot(&app.page.computed_properties), !resize);
        assert_eq!(app.page.border_rects[link].unwrap().width, if resize { 120 } else { 40 });
        assert!(app.forms.controls[&node("option")].checked);
        assert_eq!(app.page.link_node_at(24, 10), Some(link));
        let frame = app.draw();
        assert_eq!(frame.pixels[(app.content_top() as usize + 10) * frame.width + 32], 0x228844);
    }
}

#[test]
fn staged_initial_viewport_skips_authored_startup_before_computing_layout() {
    let site = LiveSite::new();
    let mut app = App::new();
    let address = format!("{}/location-page", site.url);
    app.open_address(&address);
    let poll = document_delivery(&mut app);
    let loaded = &poll.document.as_ref().unwrap().1;
    assert!(!loaded.scripts.is_empty());
    assert!(loaded.initial_viewport.is_none());
    app.apply_loader_poll(poll);
    assert_eq!(app.document.title, address);
}

#[test]
fn native_resize_keeps_painted_hits_then_adopts_worker_layout_of_the_live_scripted_document() {
    let site = LiveSite::new();
    let mut app = App::new();
    app.resize(640, 480);
    app.open_address(&format!("{}/resize-script", site.url));
    app.wait_for_load();
    assert_eq!(app.document.title, "scripted resize");
    let target = (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some("probe")).unwrap();
    assert_eq!(app.page.border_rects[target].unwrap().width, 40);
    app.enable_worker_reflow();
    app.resize(900, 480);
    assert!(app.viewport_reflow_pending());
    assert_eq!(app.page.border_rects[target].unwrap().width, 40);
    assert_eq!(app.page.link_node_at(100, 10), None);
    let before = app.draw();
    assert_ne!(before.pixels[(app.content_top() as usize + 10) * before.width + 100], 0x228844);
    let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms,
        "if(document.getElementById('probe').getBoundingClientRect().width!==120)throw 'stale synchronous geometry';");
    assert_eq!(outcome.errors, 0, "{}", app.scripting.as_ref().unwrap().report());
    let start = Instant::now();
    while app.viewport_reflow_pending() {
        app.poll_viewport_reflow();
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(app.page.border_rects[target].unwrap().width, 120);
    assert_eq!(app.page.link_node_at(100, 10), Some(target));
    let after = app.draw();
    assert_eq!(after.pixels[(app.content_top() as usize + 10) * after.width + 100], 0x228844);

    app.resize(640, 480);
    app.poll_viewport_reflow();
    app.open_address(&format!("{}/next", site.url));
    app.wait_for_load();
    while app.viewport_reflow_pending() {
        app.poll_viewport_reflow();
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(app.document.title, "Next page");
    assert!(app.page.runs.iter().any(|r| r.text == "Fast"));
    assert!(app.page.runs.iter().all(|r| r.text != "Go"));
}

#[test]
fn a_page_with_its_own_thread_is_not_laid_out_by_the_loader() {
    let site = LiveSite::new();
    let address = format!("{}/initial-viewport", site.url);
    let colored = |pixels: &[u32]| pixels.iter().filter(|pixel| **pixel & 0xffffff == 0x228844).count();
    let mut inline = App::new();
    inline.resize(640, 480);
    inline.open_address(&address);
    inline.wait_for_load();
    let expected = colored(&inline.draw().pixels);
    assert!(expected > 400);
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(640, 480);
        app.open_address(&address);
        let poll = document_delivery(app);
        let loaded = &poll.document.as_ref().unwrap().1;
        assert!(loaded.initial_viewport.is_none() && loaded.stylesheet_cache.is_none());
        assert!(app.apply_loader_poll(poll));
        app.wait_for_load();
        // The page thread makes the only layout, with the same result.
        assert_eq!(colored(&app.native_page_frame().expect("a painted page").canvas.pixels), expected);
    }).unwrap();
}
