//! The lines of text in the window.
use super::*;

#[path = "app_text_shadow_tests.rs"]
mod shadows;

const RED: u32 = 0xff0000;

fn app(markup: &str) -> App {
    let mut app = App::new();
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><style>body{{margin:10px;font:32px/50px serif}}p{{margin:0}}</style><body>{markup}");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The rows and the columns of the page that have a color.
fn area(app: &App, color: u32) -> Option<[i32; 4]> {
    let canvas = app.draw();
    let found: Vec<(i32, i32)> = (app.content_top()..app.content_bottom()).flat_map(|y| (0..app.width).map(move |x| (x, y))).filter(|&(x, y)| canvas.pixels[(y * app.width + x) as usize] & 0xffffff == color).collect();
    let top = app.content_top();
    Some([found.iter().map(|at| at.0).min()?, found.iter().map(|at| at.1).min()? - top, found.iter().map(|at| at.0).max()? + 1, found.iter().map(|at| at.1).max()? + 1 - top])
}

#[test]
fn the_window_shows_lines_where_the_layout_has_them() {
    for zoom in [1.0, 1.5] {
        for style in ["underline red", "overline red 5px", "line-through red double", "underline red 4px;text-underline-offset:60px", "overline red;writing-mode:vertical-rl;height:200px"] {
            let mut app = app(&format!("<p style='text-decoration:{style}'>abc"));
            app.set_zoom(zoom);
            let run = &app.page.runs[0];
            let line = &run.lines.as_ref().unwrap()[0];
            let [first, last] = line.rows();
            let wanted = run.quarters_at(run.y).out(crate::paint::ClipRect::new(run.x + line.from, run.y + first, line.to - line.from, last - first));
            assert_eq!(area(&app, RED), Some([wanted.left, wanted.top, wanted.right, wanted.bottom]), "{style} at {zoom}");
        }
    }
}

#[test]
fn the_window_shows_marks_where_the_layout_has_them() {
    // The letter H fills the room of a letter but for one column at its end
    // and two rows below it, each twice as large here.
    for zoom in [1.0, 1.5] {
        for style in ["", "text-emphasis-position:under", "writing-mode:vertical-rl;height:200px", "text-decoration:line-through"] {
            let mut app = app(&format!("<p style='text-emphasis:\"H\" red;{style}'>abc"));
            app.set_zoom(zoom);
            let run = &app.page.runs[0];
            let marks = run.marks.as_ref().unwrap();
            let [left, top, right, bottom] = marks.bounds();
            let scale = marks.shape.width() / 6;
            let wanted = run.quarters_at(run.y).out(crate::paint::ClipRect::new(run.x + left, run.y + top, right - left - scale, bottom - top - 2 * scale));
            assert_eq!(area(&app, RED), Some([wanted.left, wanted.top, wanted.right, wanted.bottom]), "{style} at {zoom}");
        }
    }
    // They show when the text below them has scrolled away, and follow the
    // color of links that the user chose.
    let mut app = app("<p style='text-emphasis:\"H\" red;text-emphasis-position:under'>abc<p style=height:2000px>");
    app.set_scroll(app.page.runs[0].y + app.page.runs[0].height());
    assert!(area(&app, RED).is_some());
}

#[test]
fn a_line_outside_of_its_text_shows_when_the_text_has_scrolled_away() {
    let mut app = app("<p style='text-decoration:underline red;text-underline-offset:90px'>abc<p style=height:2000px>");
    app.set_scroll(80);
    assert!(app.page.runs[0].y + app.page.runs[0].height() < 80);
    assert!(area(&app, RED).is_some());
}

#[test]
fn letters_cover_an_underline_and_a_line_through_covers_them() {
    // Both lines go through the letters here.
    let under = app("<p style='text-decoration:underline red 6px;text-decoration-skip-ink:none;text-underline-offset:-15px;color:#0000ff'>HHH");
    let through = app("<p style='text-decoration:line-through red 6px;color:#0000ff'>HHH");
    let blue = |app: &App| {
        let (canvas, run) = (app.draw(), &app.page.runs[0]);
        let line = &run.lines.as_ref().unwrap()[0];
        let y = run.y + line.top + 2 + app.content_top();
        (run.x..run.x + run.length()).filter(|x| canvas.pixels[(y * app.width + x) as usize] & 0xffffff == 0x0000ff).count()
    };
    assert!(blue(&under) > 20);
    assert_eq!(blue(&through), 0);
}

#[test]
fn a_selection_takes_its_part_of_the_lines() {
    let mut app = app("<p style='text-decoration:underline red 4px'>abcd");
    let whole = area(&app, RED).unwrap();
    let (x, y) = (app.page.runs[0].x, app.page.runs[0].y + 20 + app.content_top());
    let [left, _] = [app.page.runs[0].character_x(1), 0];
    app.pointer_down(x + left + 2, y, false);
    app.pointer_move(x + 3 * left - 2, y, true);
    app.pointer_up(x + 3 * left - 2, y);
    assert_eq!(app.selected_text(), "bc");
    let canvas = app.draw();
    let row = app.content_top() + whole[1] + 1;
    let colors: Vec<u32> = [0, 1, 2, 3].into_iter().map(|at| canvas.pixels[(row * app.width + x + at * left + 5) as usize] & 0xffffff).collect();
    assert_eq!(colors, [RED, 0x182b3b, 0x182b3b, RED]);
}

#[test]
fn lines_of_links_have_the_color_that_the_user_chose() {
    let mut app = app("<a href='https://example.com/one'>one</a> <a href='https://example.com/two' style='text-decoration-color:red;text-emphasis:\"H\"'>two</a>");
    let mut data = app.profile.data().clone();
    data.settings.link_color = Some(0x00ddaa);
    app.profile.save(data).unwrap();
    app.reflow();
    let canvas = app.draw();
    let colors: Vec<u32> = ["one", "two"].into_iter().map(|text| {
        let run = app.page.runs.iter().find(|run| run.text == text).unwrap();
        canvas.pixels[((run.y + run.lines.as_ref().unwrap()[0].top + app.content_top()) * app.width + run.x + 1) as usize] & 0xffffff
    }).collect();
    assert_eq!(colors, [0x00ddaa, RED]);
    // The marks have that color too.
    let run = app.page.runs.iter().find(|run| run.text == "two").unwrap();
    let marks = run.marks.as_ref().unwrap();
    let x = run.x + marks.middles[0] - marks.shape.width() / 2;
    assert_eq!(canvas.pixels[((run.y + marks.top + 2 + app.content_top()) * app.width + x) as usize] & 0xffffff, 0x00ddaa);
}
