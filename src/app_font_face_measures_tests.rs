//! Measures and settings that a script gives to a font, in the text of a
//! window. The font advances 68 for an A at a size of 100.
use super::*;
use std::time::{Duration, Instant};

/// The right end of the red text in the window.
fn end_of_text(app: &App) -> usize {
    let own;
    let canvas = match app.native_page_frame() { Some(frame) => &frame.canvas, None => { own = app.draw(); &own } };
    let red = |pixel: u32| (pixel >> 16 & 255) > (pixel >> 8 & 255) + 60;
    canvas.pixels.iter().enumerate().filter(|(_, pixel)| red(**pixel)).map(|(at, _)| at % canvas.width).max().unwrap_or(0)
}

/// The limit only ends a run that hangs.
fn wait(app: &mut App, what: &str, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !condition(app) {
        assert!(Instant::now() < deadline, "{what}: {} {} {}", app.document.title, app.status, end_of_text(app));
        app.poll_load();
        if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn text_follows_the_measures_that_a_script_gives_to_its_font() {
    let font: String = crate::font::tests::fixture_font().iter().map(|byte| format!("%{byte:02x}")).collect();
    let source = format!("<!doctype html><title>Waiting</title><style>span{{display:inline-block;font-size:40px;color:#f00}}</style><p><span id=a style='font-family:Own'>AAAA</span></p>
        <p><span id=b style='font-family:Own'>AAAA</span></p><script>
        var face = new FontFace('Own', 'url(data:,{font})', {{ ascentOverride: '50%', descentOverride: '10%', lineGapOverride: '0%' }});
        var steps = [['sizeAdjust', '150%'], ['ascentOverride', 'normal'], ['descentOverride', '60%'], ['lineGapOverride', '50%'], ['sizeAdjust', '50%']], all = [];
        function next() {{
            var e = document.getElementById('a'); all.push(e.offsetWidth + 'x' + e.offsetHeight);
            var step = steps.shift(); if (!step) {{ document.title = all.join(' '); return; }}
            face[step[0]] = step[1]; setTimeout(next, 0);
        }}
        document.fonts.add(face); face.load().then(function() {{ setTimeout(next, 0); }}, function(e) {{ document.title = e.name; }});</script>");
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-font-measures-{}.html", std::process::id())));
    std::fs::write(&file.0, source).unwrap();
    with_and_without_a_page_thread(&file, |app| {
        // Lines of 60%, 60%, 100%, 150% and 200% of a size of 40, then 60, and 20 at the end.
        wait(app, "the sizes", |app| app.document.title == "109x24 163x36 163x60 163x90 163x120 54x40");
        // Every text before the last change is wider.
        wait(app, "the small text", |app| (45..70).contains(&end_of_text(app)));
    });
}

fn with_and_without_a_page_thread(file: &Fixture, check: impl Fn(&mut App)) {
    let run = |app: &mut App| {
        app.resize(640, 480);
        app.set_javascript_enabled(true);
        app.open(&file.0);
        check(app);
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}

/// One font has an axis for its weight, and the other one a wider o as small capitals.
#[test]
fn text_follows_the_settings_that_a_script_gives_to_its_font() {
    use crate::font::layout::tests::{lookup, single, table};
    let url = |data: &[u8]| data.iter().map(|byte| format!("%{byte:02x}")).collect::<String>();
    let wide = table(b"latn", &[(b"smcp", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]);
    let wide = url(&crate::font::tests::fixture_font_with(&[], vec![(*b"GSUB", wide)]));
    let axis = url(&crate::font::tests::variable_fixture());
    let source = format!("<!doctype html><title>Waiting</title><style>span{{display:inline-block;font-size:100px;color:#f00}}</style><p><span id=a style='font-family:Axis'>AA</span></p>
        <p><span id=b style='font-family:Wide'>oo</span></p><script>
        var axis = new FontFace('Axis', 'url(data:,{axis})', {{ weight: '100 900', variationSettings: \"'wght' 800\" }});
        var wide = new FontFace('Wide', 'url(data:,{wide})', {{ featureSettings: '\"smcp\"' }}), all = [];
        var a = document.getElementById('a'), b = document.getElementById('b');
        var steps = [function() {{ axis.variationSettings = '\"wght\" 900'; }}, function() {{ wide.featureSettings = 'normal'; }}, function() {{ axis.variationSettings = 'normal'; }},
            function() {{ b.style.fontFeatureSettings = \"'smcp'\"; }}, function() {{ a.style.cssText += \"font-variation-settings:'wght' 650\"; }}, function() {{ a.style.fontVariationSettings = b.style.fontFeatureSettings = ''; }}];
        function next() {{
            all.push(a.offsetWidth + ',' + b.offsetWidth);
            var step = steps.shift(); if (!step) {{ document.title = all.join(' '); return; }}
            step(); setTimeout(next, 0);
        }}
        document.fonts.add(axis); document.fonts.add(wide);
        Promise.all([axis.load(), wide.load()]).then(function() {{ setTimeout(next, 0); }}, function(e) {{ document.title = e.name; }});</script>");
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-font-settings-{}.html", std::process::id())));
    std::fs::write(&file.0, source).unwrap();
    with_and_without_a_page_thread(&file, |app| {
        wait(app, "the widths", |app| app.document.title == "152,140 156,140 156,120 136,120 136,140 146,140 136,120");
        // Every text before the last change is wider.
        wait(app, "the narrow text", |app| (130..150).contains(&end_of_text(app)));
    });
}
