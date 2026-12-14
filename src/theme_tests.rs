//! Focused browser-owned theme integration and optional actual-render captures.
use super::*;
use std::io::Write;

fn capture(canvas: &Canvas, name: &str) {
    let Some(folder) = std::env::var_os("CHEZCAT_THEME_SHOTS") else { return; };
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut file = std::io::BufWriter::new(std::fs::File::create(folder.join(name)).unwrap());
    write!(file, "P6\n{} {}\n255\n", canvas.width, canvas.height).unwrap();
    for pixel in &canvas.pixels {
        file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]).unwrap();
    }
}

#[test]
fn native_theme_gallery_routes_preserve_profile_and_reject_ordinary_page_links() {
    let mut app = App::new();
    let original = app.profile.data().clone();
    app.open_address("about:themes");
    assert_eq!(app.theme_preview_id(), Some(79));
    assert_eq!(app.profile.data(), &original);
    app.close_browser_panel();
    app.raw = "<!doctype html><title>Ordinary document</title>".into();
    assert!(app.anchor_default_href("about:themes".into(), None, anchor::AnchorTrigger::Context).is_err());
    assert!(app.theme_preview_id().is_none());
    assert_eq!(app.profile.data(), &original);
    // A crafted application URL is not a native Apply command.
    app.open_address("about:themes?apply=7");
    assert_eq!(app.profile.data(), &original);
}

#[test]
fn theme_address_command_keeps_the_displayed_pages_actual_address() {
    let path = std::env::temp_dir().join(format!("chezcat-theme-route-{}.html", std::process::id()));
    std::fs::write(&path, "<!doctype html><title>Original page</title><p>Keep this page.</p>").unwrap();
    let mut app = App::new();
    app.open(&path);
    app.test_wait_for_native_page();
    let location = app.location.clone();
    let epoch = app.script_epoch;
    let data = app.profile.data().clone();
    app.key(0x4c, true, false, false);
    app.paste("about:themes");
    app.key(0x0d, false, false, false);
    assert!(app.theme_preview_id().is_some());
    app.key(0x1b, false, false, false);
    assert!(app.theme_preview_id().is_none());
    assert_eq!(app.address.text(), location.display());
    assert_eq!(app.location, location);
    assert_eq!(app.script_epoch, epoch);
    assert_eq!(app.profile.data(), &data);
    drop(app);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn full_browser_themes_render_with_saved_palette_and_search_controls() {
    use session::{Session, Limits};
    use session::window_ui::SessionUi;
    for id in [79, 7, 41, 5] {
        let mut app = App::new();
        app.use_system_fonts();
        let mut data = app.profile.data().clone();
        data.settings.theme_id = id;
        data.settings.dark_mode = crate::themes::get(id).dark;
        app.profile.save(data).unwrap();
        app.use_home_file(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("pages/start.html"));
        app.test_wait_for_native_page();
        assert!(app.home_search_authorized());
        assert_eq!(app.browser_palette().chrome, crate::themes::get(id).palette.chrome);
        assert!(app.test_page_read(|doc, _, _| doc.nodes.iter().enumerate().any(|(node, _)|
            doc.attr(node, "id") == Some("chezcat-home-query"))));
        let mut session = match Session::adopt(Box::new(app), Limits::default()) {
            Ok(session) => session,
            Err((_, error)) => panic!("{error}"),
        };
        let window = session.window_ids().next().unwrap();
        let mut strip = SessionUi::new();
        strip.resize(&mut session, window, 1280, 900).unwrap();
        session.with_active(window, |app| {
            // Adoption attaches the owner; the following ordinary reload moves
            // the trusted document to that native page worker for this capture.
            app.reload();
            app.test_wait_for_native_page();
            assert!(app.native_page_active());
            let expected = format!("theme-assets/theme-{id:03}.svg");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
            loop {
                app.poll_load();
                app.poll_page_timer();
                let ready = app.native_input_frame().is_some_and(|frame| {
                    !app.is_loading() && app.pending_backgrounds.is_empty()
                        && frame.viewport.background_sources().any(|(node, source)| {
                            source.url == expected && app.backgrounds.get(&node).is_some_and(|bitmap|
                                (bitmap.width, bitmap.height) == if id == 79 { (144, 144) } else { (1600, 1000) })
                        })
                });
                if ready { break; }
                assert!(std::time::Instant::now() < deadline,
                    "Theme {id} did not load its actual bundled background: {:?}", app.events);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }).unwrap();
        let frame = strip.frame(&session, window).unwrap();
        assert_eq!((frame.width, frame.height), (1280, 900));
        if id == 79 {
            // The simple silhouette must paint in the lower-left content area,
            // away from the centered logo, search controls and footer text.
            let companion_visible = (600..870).any(|y| (16..132).any(|x| {
                let color = frame.pixels[y * frame.width + x];
                ((color >> 16) & 255) > 80 && ((color >> 16) & 255) < 130
                    && ((color >> 8) & 255) > 80 && (color & 255) > 80
            }));
            assert!(companion_visible, "Default theme companion did not paint in its safe area");
        }
        capture(&frame, &format!("theme-{id:02}-browser.ppm"));
        if id == 79 {
            session.with_active(window, |app| app.show_theme_catalog()).unwrap();
            capture(&strip.frame(&session, window).unwrap(), "theme-catalog.ppm");
        }
    }
}

#[test]
fn default_home_native_input_burst_keeps_every_character_and_small_artwork() {
    use session::{Session, Limits};
    let mut app = App::new();
    app.resize(1280, 900);
    app.use_home_file(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("pages/start.html"));
    let mut session = Session::adopt(Box::new(app), Limits::default()).map_err(|(_, e)| e).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.reload();
        app.test_wait_for_native_page();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        loop {
            app.poll_load();
            app.poll_page_timer();
            if !app.is_loading() && app.backgrounds.values().any(|image| (image.width, image.height) == (144, 144)) { break; }
            assert!(std::time::Instant::now() < deadline, "Default artwork did not settle");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let query = app.test_page_read(|doc, _, _| (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("chezcat-home-query")).unwrap());
        let rect = app.native_input_frame().unwrap().viewport.controls.iter().find(|rect| rect.node == query).unwrap();
        let point = (rect.x + rect.width / 2, app.content_top() + rect.y + rect.height / 2 - app.scroll);
        app.pointer_down(point.0, point.1, false);
        app.pointer_up(point.0, point.1);
        app.test_wait_for_native_page();
        let input = "Fast input café 123 ".repeat(8);
        // Eight instant multiword bursts exercise rapid typing without asking
        // a finite UI queue to accept an entire paragraph in a single turn.
        for _ in 0..8 {
            for ch in "Fast input café 123 ".chars() { app.text_input(ch); }
            app.test_wait_for_native_page();
        }
        assert_eq!(app.test_page_read(move |_, forms, _| forms.controls[&query].value.text()), input);
        // Hover and read-only chrome repaints must retain the same decoded art.
        let before: Vec<_> = app.backgrounds.iter().map(|(&node, image)| (node, image.clone())).collect();
        for x in [50, 400, 900, 640] {
            app.pointer_move(x, app.content_top() + 420, false);
            app.test_wait_for_native_page();
            assert!(!app.is_navigation_loading(), "Hover must not switch chrome back to Stop");
            let frame = app.draw();
            assert_eq!((frame.width, frame.height), (1280, 900));
        }
        for (node, image) in before {
            assert!(std::sync::Arc::ptr_eq(&image, &app.backgrounds[&node]));
        }
    }).unwrap();
}
