//! The shadows of text in the window, which has no fonts here.
use super::*;

const RED: u32 = 0xff0000;

fn app(markup: &str) -> App {
    let mut app = App::new();
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><style>body{{margin:10px;font:32px/50px serif;color:#0000ff}}p{{margin:0}}</style><body>{markup}");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The places of the page that have a color.
fn places(app: &App, color: u32) -> Vec<(i32, i32)> {
    let canvas = app.draw();
    let top = app.content_top();
    (top..app.content_bottom()).flat_map(|y| (0..app.width).map(move |x| (x, y))).filter(|&(x, y)| canvas.pixels[(y * app.width + x) as usize] & 0xffffff == color).map(|(x, y)| (x, y - top)).collect()
}
fn moved(places: Vec<(i32, i32)>, x: i32, y: i32) -> Vec<(i32, i32)> { places.into_iter().map(|place| (place.0 + x, place.1 + y)).collect() }

#[test]
fn a_shadow_is_the_text_with_its_lines_and_marks_in_another_place() {
    for zoom in [1.0, 1.5] {
        for style in ["", "text-decoration:underline double", "text-emphasis:\"H\"", "writing-mode:vertical-rl;height:100px", "font-weight:bold;font-style:italic", "text-decoration:line-through;text-decoration-color:lime"] {
            // The shadow stands where no letters are.
            let [right, below] = if style.starts_with("writing") { [200, 0] } else { [0, 60] };
            let mut app = app(&format!("<p style='{style};text-shadow:{right}px {below}px red'>abc d"));
            app.set_zoom(zoom);
            let mut letters = places(&app, 0x0000ff);
            letters.extend(places(&app, 0x00ff00));
            letters.sort_unstable_by_key(|place| (place.1, place.0));
            assert!(letters.len() > 300, "{style}");
            assert_eq!(places(&app, RED), moved(letters, (right as f32 * zoom) as i32, (below as f32 * zoom) as i32), "{style} at {zoom}");
        }
    }
}

#[test]
fn no_shadow_covers_the_text_beside_it() {
    // Each text has its shadow on the next one, and the blue letters stay.
    let count = |markup: &str| places(&app(markup), 0x0000ff).len();
    let body = "<p>HH<b style=font-weight:normal>HH</b>HH<p>HH HH";
    let free = count(body);
    for shadow in ["24px 0 red", "-24px 3px red", "0 50px red", "0 -50px red", "0 0 9px red,24px 50px red"] { assert_eq!(count(&format!("<div style='text-shadow:{shadow}'>{body}")), free, "{shadow}"); }
    // The color of the first shadow is on top.
    let app = app("<p style='text-shadow:0 60px red,0 60px lime'>abc");
    assert!(places(&app, 0x00ff00).is_empty() && !places(&app, RED).is_empty());
}

#[test]
fn a_shadow_shows_when_its_text_has_scrolled_away() {
    let rows = "<p>x".repeat(200);
    for (shadow, scroll, text) in [("0 900px red", 800, 0), ("0 -900px red", 0, 1)] {
        let own = format!("<p style='text-shadow:{shadow}'>abc");
        let mut app = app(&if text == 0 { format!("{own}{rows}") } else { format!("<div style=height:1000px></div>{own}{rows}") });
        app.set_scroll(scroll);
        assert!(places(&app, 0x0000ff).len() < 20_000 && !places(&app, RED).is_empty(), "{shadow}");
    }
}

#[test]
fn a_shadow_goes_into_the_clip_and_the_opacity_of_its_text() {
    let clipped = app("<div style='overflow:hidden;height:50px'><p style='text-shadow:0 20px red'>abc");
    let y = places(&clipped, RED).into_iter().map(|place| place.1).max().unwrap();
    assert!(y < 60, "{y}");
    let faint = app("<p style='opacity:.5;text-shadow:0 60px red'>abc");
    assert!(places(&faint, RED).is_empty());
    let whole = app("<p style='text-shadow:0 60px red'>abc");
    assert_eq!(places(&faint, 0xff8080).len() + places(&faint, 0xff7f7f).len(), places(&whole, RED).len());
    // What comes after such a group has its own colors.
    let after = app("<p style='text-shadow:0 60px red'>a<span style=opacity:.5>b</span>c");
    assert!(!places(&after, RED).is_empty());
}

#[test]
fn a_shadow_inside_covers_only_letters() {
    let plain = places(&app("<p>HHH"), 0x0000ff);
    let inset = app("<p style='text-shadow:inset 3px 3px red'>HHH");
    let (mut blue, red) = (places(&inset, 0x0000ff), places(&inset, RED));
    assert!(!blue.is_empty() && !red.is_empty());
    blue.extend(red);
    blue.sort_unstable_by_key(|place| (place.1, place.0));
    assert_eq!(blue, plain);
}

#[test]
fn shadows_of_links_have_the_color_that_the_user_chose() {
    let mut app = app("<a href='https://example.com/one' style='text-shadow:0 60px'>one</a>");
    let mut data = app.profile.data().clone();
    data.settings.link_color = Some(0x00ddaa);
    app.profile.save(data).unwrap();
    app.reflow();
    let all = places(&app, 0x00ddaa);
    let (text, shadow): (Vec<_>, Vec<_>) = all.into_iter().partition(|place| place.1 < 62);
    assert!(text.len() > 300);
    assert_eq!(shadow, moved(text, 0, 60));
}

#[test]
fn selected_and_found_text_can_be_read_over_its_shadow() {
    let mut app = app("<p style='text-shadow:2px 2px red'>abcd");
    let run = &app.page.runs[0];
    let (x, y, end) = (run.x, run.y + 10 + app.content_top(), run.length());
    app.pointer_down(x + 1, y, false);
    app.pointer_move(x + end - 1, y, true);
    app.pointer_up(x + end - 1, y);
    assert_eq!(app.selected_text(), "abcd");
    assert!(places(&app, 0x182b3b).len() > 300);
    assert!(places(&app, RED).iter().all(|place| place.1 + app.content_top() < y - 11 || place.0 >= x + end || place.1 + app.content_top() > y + 20));
}

#[test]
fn mixed_pages_look_the_same_when_they_scroll() {
    let mut state = 11u32;
    let mut dice = |most: u32| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) % most };
    for round in 0..40 {
        let mut body = String::new();
        for _ in 0..14 {
            let shadows: Vec<String> = (0..1 + dice(3)).map(|_| format!("{}{}px {}px {}px {}px {}", if dice(4) == 0 { "inset " } else { "" }, dice(400) as i32 - 200, dice(500) as i32 - 250,
                [0, 2, 9, 40, 90][dice(5) as usize], [0, 0, 2, 7][dice(4) as usize], ["red", "lime", "#08f8", "currentcolor"][dice(4) as usize])).collect();
            let style = ["", "opacity:.6", "writing-mode:vertical-rl;height:90px", "overflow:hidden;height:40px", "position:relative;left:30px", "text-decoration:underline", "display:inline-block"][dice(7) as usize];
            body += &format!("<p style='text-shadow:{};{style}'>ab <b>cd</b> ef <i style='text-shadow:none'>gh</i> ij", shadows.join(","));
        }
        let mut app = app(&format!("<div style='height:1500px'>{body}</div>"));
        let (top, height) = (app.content_top(), app.content_bottom() - app.content_top());
        let view = |app: &App| { let canvas = app.draw(); canvas.pixels[(top * app.width) as usize..((top + height) * app.width) as usize].to_vec() };
        let first = 200 + dice(100) as i32;
        let by = 1 + dice(60) as i32;
        app.set_scroll(first);
        let before = view(&app);
        app.set_scroll(first + by);
        let after = view(&app);
        // The scroll bar is no part of the page.
        for y in 0..height - by { for x in 0..app.width - 20 {
            let (one, other) = (before[((y + by) * app.width + x) as usize], after[(y * app.width + x) as usize]);
            for shift in [0, 8, 16] { assert!((one >> shift & 255).abs_diff(other >> shift & 255) <= 3, "{round}: {x} {y} {one:x} {other:x}\n{body}"); }
        } }
    }
}
