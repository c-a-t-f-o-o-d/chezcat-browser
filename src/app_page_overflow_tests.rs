//! The overflow of a page in its window, with and without a page process.
use super::tests::{until, window};
use crate::app::*;
use crate::scripting::KeyboardInput;

const TALL: &str = "<p>first</p><div style='width:1500px;height:1500px'></div><p>last</p>";

fn plain(style: &str) -> App {
    let mut app = App::new();
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><html><body style='{style}'>{TALL}</body></html>");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
/// All ways of the user to scroll down and to the right.
fn push(app: &mut App) {
    app.wheel(-240, false);
    app.wheel_with_target(-240, false, None, true);
    for key in [0x28, 0x22, 0x20, 0x23] { app.key(key, false, false, false); }
    app.key(0x23, true, false, false);
    let (x, y) = (app.width - 5, app.content_bottom() - 5);
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
}

#[test]
fn hidden_content_of_a_page_stays_where_it_is_for_the_user() {
    for (style, sideways, down) in [("", true, true), ("overflow:auto", true, true), ("overflow:hidden", false, false), ("overflow-x:hidden", false, true), ("overflow:visible clip", true, false)] {
        let mut app = plain(style);
        assert!(app.max_scroll() > 1000);
        push(&mut app);
        assert_eq!((app.scroll_x > 0, app.scroll > 0), (sideways, down), "{style}");
        // The bar is only there if it does something.
        assert_eq!(app.has_scrollbar(), down, "{style}");
        let canvas = app.draw();
        let bar = canvas.pixels[(app.content_top() as usize + 40) * app.width as usize + app.width as usize - 11];
        let side = canvas.pixels[(app.content_top() as usize + 40) * app.width as usize + app.width as usize - 20];
        assert_eq!(bar != side, down, "{style}");
    }
}

#[test]
fn scripts_scroll_and_measure_a_page_that_the_user_cannot_scroll() {
    window("<style>body{margin:0;overflow:hidden;height:100%}</style><div id=tall style='width:900px;height:1500px'></div><p id=end>end</p>", "
        window.read=function(){var r=document.documentElement;return [r.scrollWidth,r.scrollHeight>1500,r.scrollTop,r.scrollLeft,document.body.scrollTop,getComputedStyle(document.body).overflow].join()};
        document.addEventListener('keydown',function(e){
            if(e.key==='d')scrollTo(50,700);
            if(e.key==='e')document.getElementById('end').scrollIntoView();
            if(e.key==='o')document.body.style.overflow='visible';
            document.title=e.key+' '+read();
        });", |app| {
        let press = |app: &mut App, name: &str, code: u32| for down in [true, false] {
            app.key_event(KeyboardInput { down, key: name.into(), code: name.into(), key_code: code, ..Default::default() });
        };
        let title = |app: &App| app.native_input_frame().map_or(String::new(), |frame| frame.title.clone());
        press(app, "End", 0x23);
        press(app, "r", 0x52);
        until(app, "the sizes", |app| title(app).starts_with("r "));
        assert_eq!(title(app), "r 900,true,0,0,0,hidden");
        assert_eq!((app.scroll, app.scroll_x), (0, 0));
        assert!(!app.has_scrollbar() && app.max_scroll() > 1000);
        press(app, "d", 0x44);
        until(app, "a scroll by a script", |app| (app.scroll, app.scroll_x) == (700, 50));
        app.wheel(-240, false);
        assert_eq!(app.scroll, 700);
        press(app, "e", 0x45);
        until(app, "the end", |app| app.scroll > 1000);
        let before = app.scroll;
        press(app, "o", 0x4f);
        until(app, "a page that scrolls", |app| app.has_scrollbar());
        app.wheel(240, false);
        assert!(app.scroll < before);
    });
}

#[test]
fn boxes_with_hidden_content_do_not_follow_the_wheel() {
    for (overflow, moves) in [("hidden", false), ("auto", true), ("scroll", true)] {
        let mut app = plain("margin:0");
        app.raw = format!("<!DOCTYPE html><body style='margin:0'><div style='height:100px;overflow:{overflow}'><div style='height:400px'>text</div></div>{TALL}");
        app.document = html::parse(&app.raw);
        app.reflow();
        let y = app.content_top() + 30;
        app.wheel_with_target(-120, false, Some((20, y)), false);
        assert_eq!((app.page.nested_scrolls().is_empty(), app.scroll > 0), (!moves, !moves), "{overflow}");
    }
}

#[test]
fn a_page_as_high_as_the_window_has_no_bar() {
    let mut app = plain("margin:0");
    for (body, rest) in [
        ("<div style='height:100vh;text-shadow:0 9px red'>text</div>", 0),
        ("<div style='height:100vh'></div><div style='height:7px'></div>", 7),
        ("<div style='height:100vh'><p style='position:absolute;bottom:0;margin:0;text-decoration:underline 40px'>text</p></div>", 0),
    ] {
        app.raw = format!("<!DOCTYPE html><body style='margin:0'>{body}</body>");
        app.document = html::parse(&app.raw);
        for zoom in [1.0, 1.5] {
            app.set_zoom(zoom);
            app.reflow();
            let rest = (rest as f32 * zoom).round() as i32;
            assert!((app.max_scroll() - rest).abs() <= i32::from(rest != 0), "{body} {zoom}: {}", app.max_scroll());
            assert_eq!(app.has_scrollbar(), rest != 0, "{body} {zoom}");
        }
    }
}
