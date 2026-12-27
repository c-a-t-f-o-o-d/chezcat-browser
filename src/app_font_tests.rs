use super::*;
use std::sync::Arc;

#[path = "app_widths_tests.rs"]
mod widths;
#[path = "app_orthography_tests.rs"]
mod orthography;
#[path = "app_text_places_tests.rs"]
mod places;

fn app(markup: &str) -> App {
    let mut app = App::new();
    app.base_fonts
        .add(
            "Geometry".into(),
            400,
            false,
            Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap()),
        )
        .unwrap();
    app.fonts = app.base_fonts.clone();
    app.document = html::parse(&format!("<html><body>{markup}</body></html>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

#[test]
fn page_font_metrics_drive_pointer_selection_find_and_zoom() {
    let mut app =
        app("<style>body{margin:10px;font:40px Geometry}p{margin:0}</style><p>AV oé AV</p>");
    let index = app
        .page
        .runs
        .iter()
        .position(|run| run.text == "AV")
        .unwrap();
    let run = &app.page.runs[index];
    let shape = run.shaped.as_ref().unwrap();
    let (x, y, width, first) = (run.x, run.y, run.width(), shape.x(1));
    assert!(first < GLYPH_ADVANCE * run.scale);
    assert_eq!(
        app.point_at(x + first, y + app.content_top() + 5),
        Some(TextPoint {
            run: index,
            offset: 1
        })
    );
    app.selection = Some(Selection {
        start: TextPoint {
            run: index,
            offset: 0,
        },
        end: TextPoint {
            run: index,
            offset: 1,
        },
    });
    assert_eq!(app.selected_text(), "A");
    let canvas = app.draw();
    let highlight_y = (y + app.content_top() - 1) as usize;
    assert_eq!(
        canvas.pixels[highlight_y * canvas.width + x as usize],
        0xb4d8fa
    );
    assert_ne!(
        canvas.pixels[highlight_y * canvas.width + (x + first) as usize],
        0xb4d8fa
    );
    app.find.set("AV");
    app.find_open = true;
    app.update_find(false);
    assert_eq!(app.matches.len(), 2);
    app.set_zoom(1.5);
    let larger = app.page.runs.iter().find(|run| run.text == "AV").unwrap();
    assert!((larger.width() - (width as f32 * 1.5).round() as i32).abs() <= 1);
}

#[test]
fn normal_wrapping_preserves_unbroken_words_and_uses_real_space_opportunities() {
    let overflow = app("<style>body{font:100px Geometry}p{width:124px;margin:0}</style><p>oAV</p>");
    assert_eq!(overflow.page.runs.len(), 1);
    assert_eq!(overflow.page.runs[0].text, "oAV");
    assert!(overflow.page.runs[0].width() > 124);
    let wrapped = app("<style>body{font:100px Geometry}p{width:130px;margin:0}</style><p>o AV</p>");
    assert_eq!(wrapped.page.runs.len(), 2);
    assert_eq!(wrapped.page.runs[0].text, "o");
    assert_eq!(wrapped.page.runs[1].text, "AV");
    assert!(wrapped.page.runs[1].y > wrapped.page.runs[0].y);
    assert!(wrapped.page.runs.iter().all(|run| run.width() <= 130));
    assert_eq!(wrapped.page.runs[1].width(), 128);
}

#[test]
fn preserved_wrapping_keeps_fractional_font_advances() {
    let preserved = app("<style>body{font:20px Geometry}p{width:26px;white-space:pre-wrap;margin:0}</style><p>AV</p>");
    assert_eq!(preserved.page.runs.len(), 1);
    assert_eq!(preserved.page.runs[0].text, "AV");
    assert_eq!(preserved.page.runs[0].width(), 26);
}

#[test]
fn proportional_input_caret_scrolling_and_paint_use_the_same_positions() {
    let mut app = app(
        "<style>body{font:40px Geometry}input{width:92px}</style><input id=q value='AVAVAVAV'>",
    );
    let node = app.page.controls[0].node;
    let rect = &app.page.controls[0];
    let shape = rect.text_font.as_ref().unwrap().shape("AVAVAVAV");
    let x = rect.x + 6 + shape.x(1);
    let y = rect.y + app.content_top() + rect.height / 2;
    app.pointer_down(x, y, false);
    app.resize(app.width, app.height);
    app.pointer_up(x, y);
    assert_eq!(app.forms.controls[&node].value.cursor, 1);
    app.forms
        .controls
        .get_mut(&node)
        .unwrap()
        .value
        .move_to(8, false);
    app.sync_editors();
    let value = &app.forms.controls[&node].value;
    assert!(value.offset > 0);
    let rect = &app.page.controls[0];
    assert!(shape.x(value.cursor) - shape.x(value.offset) <= rect.width - 14);
    let mut canvas = Canvas::new(300, 100);
    canvas.fill_rect(0, 0, 300, 100, 0xabcdef);
    let clip = crate::paint::ClipRect::new(0, 0, 300, 100);
    canvas.set_clip(Some(clip));
    draw_control(
        &mut canvas,
        rect,
        10,
        &app.forms.controls[&node],
        "",
        true,
        None,
        None,
    );
    assert_eq!(canvas.clip(), clip);
    for (index, pixel) in canvas.pixels.iter().enumerate() {
        let (x, y) = ((index % canvas.width) as i32, (index / canvas.width) as i32);
        if x < rect.x || x >= rect.x + rect.width || y < 10 || y >= 10 + rect.height {
            assert_eq!(*pixel, 0xabcdef);
        }
    }
}

#[test]
fn text_from_right_to_left_is_selected_where_it_is_painted() {
    let mut app = app("<style>body{margin:10px;font:40px Geometry}p{margin:0}</style><p>oo <bdo dir=rtl>AoV</bdo></p>");
    let index = app.page.runs.iter().position(|run| run.text == "AoV").unwrap();
    let run = &app.page.runs[index];
    let (y, edges) = (run.y, [0, 1, 2, 3].map(|at| run.x + run.character_x(at)));
    assert!(edges.windows(2).all(|pair| pair[0] > pair[1]), "{edges:?}");
    for (offset, x) in edges.into_iter().enumerate() {
        assert_eq!(app.point_at(x.min(edges[0] - 1), y + app.content_top() + 5), Some(TextPoint { run: index, offset }));
    }
    app.selection = Some(Selection { start: TextPoint { run: index, offset: 0 }, end: TextPoint { run: index, offset: 1 } });
    assert_eq!(app.selected_text(), "A");
    let canvas = app.draw();
    let row = (y + app.content_top() - 1) as usize * canvas.width;
    let marked: Vec<i32> = (0..canvas.width).filter(|x| canvas.pixels[row + x] == 0xb4d8fa).map(|x| x as i32).collect();
    // The first letter stands on the right side.
    assert_eq!(marked, (edges[1]..edges[0]).collect::<Vec<_>>());
}

#[test]
fn capitals_in_the_picture_keep_the_letters_of_the_page() {
    // One font with small capitals of its own, and one without.
    for own in [false, true] {
        use crate::font::layout::tests::{lookup, single, table};
        let rules = if own { vec![(*b"GSUB", table(b"latn", &[(b"c2sc", &[0])], vec![lookup(1, 0, vec![single(&[(2, 7)])])]))] } else { Vec::new() };
        let file = crate::font::tests::fixture_font_with(&[(0x61, 4), (0xdf, 4), (0x53, 2)], rules);
        let mut app = App::new();
        app.base_fonts.add("Small".into(), 400, false, Arc::new(crate::font::Font::parse(&file).unwrap())).unwrap();
        app.fonts = app.base_fonts.clone();
        app.document = html::parse("<html><body><style>body{margin:10px;font:small-caps 100px Small}p{margin:0}input{font:small-caps 100px Small;width:400px}</style><p>a\u{df}A</p><input value='a\u{df}A'>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        let run = &app.page.runs[0];
        let (y, edges) = (run.y + app.content_top() + 20, [0, 1, 2, 3].map(|at| run.x + run.character_x(at)));
        // Capitals are drawn, two of them for one letter.
        let widths = if own { [0, 70, 210, 278] } else { [0, 48, 143, 211] };
        assert_eq!(edges.map(|x| x - edges[0]), widths);
        // Each character is selected as a whole, the one with two capitals too.
        for (at, expected) in ["a", "\u{df}", "A"].iter().enumerate() {
            app.end_series();
            app.pointer_down(edges[at] + 2, y, false);
            app.pointer_move(edges[at + 1] - 2, y, true);
            app.pointer_up(edges[at + 1] - 2, y);
            assert_eq!(app.selected_text(), *expected, "{own}");
        }
        app.find.set("\u{df}");
        app.find_open = true;
        app.update_find(false);
        assert_eq!(app.matches.len(), 1, "{own}");
        app.find_open = false;
        // An editor removes the letter of the page before its caret.
        let control = &app.page.controls[0];
        let node = control.node;
        let shape = control.text_font.as_ref().unwrap().shape("a\u{df}A");
        assert_eq!([0, 1, 2, 3].map(|at| shape.x(at)), widths);
        let (x, y) = (control.x + 6 + shape.x(2), control.y + app.content_top() + control.height / 2);
        app.end_series();
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
        assert_eq!((value.cursor, value.text()), (2, "a\u{df}A".into()), "{own}");
        value.backspace();
        assert_eq!(value.text(), "aA", "{own}");
    }
}

/// Characters that no other font has come from the emoji font in every kind of
/// text of a page.
#[cfg(windows)]
#[test]
fn pages_and_controls_show_emoji() {
    let colors = |markup: &str| {
        let mut app = App::new();
        app.base_fonts = crate::fonts::Book::system();
        app.fonts = app.base_fonts.clone();
        app.document = html::parse(&format!("<!DOCTYPE html><style>body{{margin:10px;font:24px Arial;color:#000}}</style><body>{markup}"));
        app.forms = Forms::new(&app.document);
        app.reflow();
        let canvas = app.draw();
        let low = app.content_top() as usize;
        canvas.pixels.chunks(canvas.width).skip(low).take(120).flatten().filter(|&&pixel| (pixel >> 16 & 255).abs_diff(pixel & 255) > 90).count()
    };
    for markup in ["<p>ab \u{1f680} cd", "<input value='\u{1f680}'>", "<button>\u{1f680}</button>", "<textarea>\u{1f680}</textarea>", "<svg width=80 height=60><text x=5 y=40>\u{1f680}</text></svg>"] {
        assert!(colors(markup) > colors(&markup.replace('\u{1f680}', "x")) + 40, "{markup}");
    }
}

/// The browser started before a font was installed. The page that is open keeps
/// what it has, and the next one has the new set.
#[cfg(windows)]
#[test]
fn the_next_page_has_the_fonts_that_are_installed_then() {
    use crate::fonts::Book;
    let folder = std::env::temp_dir().join(format!("chezcat-next-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let pages = ["one.html", "two.html"].map(|name| folder.join(name));
    for page in &pages { std::fs::write(page, "<!DOCTYPE html><style>p{font:20px Georgia}</style><p>Text of the page</p>").unwrap(); }
    let mut app = App::new();
    app.base_fonts = Book::earlier_system();
    let earlier = app.base_fonts.clone();
    app.fonts = earlier.clone();
    let font = |app: &App| app.page.runs[0].width();
    app.document = html::parse("<!DOCTYPE html><html><body><p style='font:20px Georgia'>Text of the page</p></body></html>");
    app.forms = Forms::new(&app.document);
    app.reflow();
    let width = font(&app);
    assert!(app.fonts.same_faces(&earlier) && !app.fonts.same_faces(&Book::system()));
    for page in &pages {
        app.open(page);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(12);
        while app.is_loading() && std::time::Instant::now() < until { app.poll_load(); std::thread::sleep(std::time::Duration::from_millis(1)); }
        assert_eq!(app.location.path.as_deref(), Some(page.as_path()));
        assert!(app.base_fonts.same_faces(&Book::system()) && app.fonts.same_faces(&Book::system()));
        assert_eq!(font(&app), width);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A page names a text font and then one with colors. Both have the sign.
#[cfg(windows)]
#[test]
fn pages_and_controls_follow_the_selector_behind_a_sign() {
    let colored = |markup: &str| {
        let mut app = App::new();
        app.base_fonts = crate::fonts::Book::system();
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/seguiemj.ttf");
        app.base_fonts.add("Colors".into(), 400, false, Arc::new(crate::font::Font::parse(&std::fs::read(path).unwrap()).unwrap())).unwrap();
        app.fonts = app.base_fonts.clone();
        app.document = html::parse(&format!("<!DOCTYPE html><style>body,input{{margin:10px;font:24px Arial,Colors;color:#000}}text{{font:24px Arial,Colors}}</style><body>{markup}"));
        app.forms = Forms::new(&app.document);
        app.reflow();
        let canvas = app.draw();
        let low = app.content_top() as usize;
        canvas.pixels.chunks(canvas.width).skip(low).take(120).flatten().filter(|&&pixel| (pixel >> 16 & 255).abs_diff(pixel & 255) > 90).count()
    };
    for markup in ["<p>ab SIGN cd", "<input value='SIGN'>", "<svg width=80 height=60><text x=5 y=40>SIGN</text></svg>"] {
        let [text, usual, emoji] = ["\u{263a}\u{fe0e}", "\u{263a}", "\u{263a}\u{fe0f}"].map(|sign| colored(&markup.replace("SIGN", sign)));
        assert_eq!(text, usual, "{markup}");
        assert!(emoji > usual + 40, "{markup}");
    }
}
