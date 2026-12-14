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
                                bitmap.width == 1600 && bitmap.height == 1000)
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
            // The tuxedo cat's light bib must actually paint in the lower-left
            // content area, away from text, controls, and the centered logo.
            let companion_visible = (600..860).any(|y| (40..240).any(|x| {
                let color = frame.pixels[y * frame.width + x];
                ((color >> 16) & 255) > 180 && ((color >> 8) & 255) > 180 && (color & 255) > 170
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
