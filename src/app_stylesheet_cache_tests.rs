use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn stylesheet_cache_actual_app_report_views_preserve_document_cache_and_navigation_releases_it() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Files(PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let files = Files(std::env::temp_dir().join(format!(
        "chezcat-sheet-cache-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    std::fs::create_dir(&files.0).unwrap();
    let html="<!doctype html><title>Cache lifetime</title><style>body{margin:0}#box{width:40px;height:20px;background:#228844;opacity:1}</style><div id=box></div>";
    let first = files.0.join("first.html");
    let second = files.0.join("second.html");
    std::fs::write(&first, html).unwrap();
    std::fs::write(&second, html).unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.open(&first);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let original = app.stylesheet_cache.clone().unwrap();
    app.reflow();
    assert!(original.shares_rules(app.stylesheet_cache.as_ref().unwrap()));
    let canvas = app.draw();
    let top = app.content_top() as usize;
    assert_eq!(canvas.pixels[(top + 5) * canvas.width + 5], 0x228844);
    app.toggle_view(View::Resources);
    assert!(app.alternate.is_some());
    assert!(original.shares_rules(app.stylesheet_cache.as_ref().unwrap()));
    app.toggle_view(View::Resources);
    assert!(app.alternate.is_none());
    assert!(original.shares_rules(app.stylesheet_cache.as_ref().unwrap()));
    let restored = app.draw();
    assert_eq!(restored.pixels[(top + 5) * restored.width + 5], 0x228844);
    app.open(&second);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    assert!(
        !original.shares_rules(app.stylesheet_cache.as_ref().unwrap()),
        "an identical source in a new Document does not keep the prior document's generation"
    );
    assert_eq!(app.document.title, "Cache lifetime");
}

#[test]
fn stylesheet_cache_actual_app_large_auto_theme_paints_and_restyles_repository_rows() {
    let mut app = App::new();
    app.resize(640, 480);
    app.document = crate::html::parse(r#"<!doctype html><html data-color-mode="auto"><head>
        <link id=theme rel=stylesheet href="theme.css"></head><body>
        <div id=menu><a href="menu.html">Compact menu</a></div>
        <div id=files class=row>Files</div><div id=readme class=row>Readme</div>
        </body></html>"#);
    app.forms = Forms::new(&app.document);
    let id = |name: &str| (0..app.document.nodes.len())
        .find(|&node| app.document.attr(node, "id") == Some(name)).unwrap();
    let (theme, menu, files, readme) = (id("theme"), id("menu"), id("files"), id("readme"));
    let mut css = String::from("html,body{margin:0;padding:0}
        @media (prefers-color-scheme:light){html[data-color-mode=auto]{");
    for i in 0..1200 {
        css.push_str(&format!("--palette-{i}:#{:06x};", 0x204060 + i));
    }
    css.push_str("--surface:var(--palette-1199);--row-width:240px;--menu-display:none}}
        #menu{display:var(--menu-display)}
        .row{width:var(--row-width);height:32px;background-color:var(--surface)}
        #files{--surface:#235588}");
    app.styles.insert(theme, css);
    let check = |app: &App, surface| {
        assert!(app.page.border_rects[menu].is_none());
        assert!(app.page.link_targets().all(|href| href != "menu.html"));
        let canvas = app.draw();
        for (node, y, color) in [(files, 0, 0x235588), (readme, 32, surface)] {
            let rect = app.page.border_rects[node].unwrap();
            assert_eq!((rect.y, rect.width, rect.height), (y, 240, 32));
            let offset = (app.content_top() + y + 28) as usize * canvas.width;
            assert_eq!(canvas.pixels[offset + (rect.x + 236) as usize], color);
        }
    };
    app.reflow();
    check(&app, 0x204060 + 1199);
    let original = app.stylesheet_cache.clone().unwrap();
    app.reflow();
    assert!(original.shares_rules(app.stylesheet_cache.as_ref().unwrap()));
    check(&app, 0x204060 + 1199);
    app.styles.get_mut(&theme).unwrap().push_str("html[data-color-mode=auto]{--palette-1199:#f0f4f8}");
    app.reflow();
    assert!(!original.shares_rules(app.stylesheet_cache.as_ref().unwrap()));
    check(&app, 0xf0f4f8);
}
