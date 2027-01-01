//! Marks at the ends of lines in the window.
use super::tests::{until, window};
use crate::app::*;

const STYLE: &str = "<style>body{margin:0;background:#fff}.b{width:200px;height:30px;margin:0;font-size:20px;line-height:30px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;color:#000}</style>";

fn app(body: &str) -> App {
    let mut app = App::new();
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><html><head>{STYLE}</head><body>{body}</body></html>");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The columns of the first line that have some dark color.
fn columns(app: &App) -> Vec<usize> {
    let (canvas, top) = (app.draw(), app.content_top() as usize);
    (0..400).filter(|&x| (top..top + 30).any(|y| canvas.pixels[y * canvas.width + x] & 0xff < 0x80)).collect()
}

#[test]
fn a_line_ends_with_its_mark_and_not_with_half_a_letter() {
    let long = "mmmmmmmmmmmmmmmmmmmmmmmmm";
    let plain = columns(&app(&format!("<p class=b style='text-overflow:clip'>{long}</p>")));
    let marked = app(&format!("<p class=b>{long}</p>"));
    let ends = marked.page.seen_line_ends([0, 400], false);
    let (mark, run) = (&ends.marks[0], &marked.page.runs[0]);
    let found = columns(&marked);
    // Before the mark all is as it was, and the three points of it follow.
    let edge = mark.at[0] as usize;
    assert!(edge > 150 && edge + mark.run.width() as usize <= 200);
    assert!(plain.iter().filter(|&&x| x < edge).eq(found.iter().filter(|&&x| x < edge)));
    let after: Vec<usize> = found.iter().copied().filter(|&x| x >= edge).collect();
    assert_eq!(after.chunk_by(|one, other| one + 1 == *other).count(), 3, "{after:?}");
    assert!(after.iter().all(|&x| x < 200));
    // A short line has nothing more than its letters.
    assert_eq!(columns(&app("<p class=b>mmm</p>")), columns(&app("<p class=b style='text-overflow:clip'>mmm</p>")));
    assert_eq!(run.text.len(), long.len());
}

#[test]
fn a_fading_line_loses_its_color_evenly() {
    let solid = |style: &str| {
        let app = app(&format!("<p class=b style='{style}'><span style='display:inline-block;width:300px;height:30px;background:#000'></span></p>"));
        let (canvas, top) = (app.draw(), app.content_top() as usize);
        (0..220).map(|x| canvas.pixels[(top + 10) * canvas.width + x] & 0xff).collect::<Vec<u32>>()
    };
    let row = solid("text-overflow:fade(100px)");
    assert!(row[..100].iter().all(|&blue| blue == 0) && row[200..].iter().all(|&blue| blue == 255));
    assert!(row[100..200].windows(2).all(|two| two[0] <= two[1]));
    assert!((120..136).contains(&row[150]) && row[101] < 8 && row[199] > 250, "{:?}", &row[95..205]);
    // To the left in a block that reads from the right.
    let row = solid("text-overflow:fade(100px);direction:rtl");
    assert!(row[101..200].iter().all(|&blue| blue == 0) && row[0] > 250 && (120..136).contains(&row[50]));
    // What lies below the line shows through.
    let row = solid("text-overflow:fade(100px);background:#0000ff");
    assert!((120..136).contains(&row[150]) && row[199] > 250);
}

#[test]
fn a_mark_of_a_transparent_block_is_transparent() {
    let dark = |style: &str| {
        let app = app(&format!("<p class=b style='text-overflow:\"mm\";{style}'>mmmmmmmmmmmmmmmmmmmmmmmm</p>"));
        let x = app.page.seen_line_ends([0, 400], false).marks[0].at[0] as usize;
        let (canvas, top) = (app.draw(), app.content_top() as usize);
        (top..top + 30).flat_map(|y| (x..200).map(move |x| (x, y))).map(|(x, y)| canvas.pixels[y * canvas.width + x] & 0xff).min().unwrap()
    };
    let (full, half) = (dark(""), dark("opacity:.5"));
    assert!(full < 60 && half > full + 90 && half < 200, "{full} {half}");
    assert_eq!(dark("opacity:0"), 255);
}

#[test]
fn the_pointer_and_the_selection_find_the_text_below_a_mark() {
    let body = |mark: &str| format!("<p class=b style='text-overflow:{mark}'><a href='#x'>mmmmmmmmmmmmmmmmmmmmmmmm</a></p>");
    let (mut marked, plain) = (app(&body("ellipsis")), app(&body("clip")));
    let x = marked.page.seen_line_ends([0, 400], false).marks[0].at[0];
    for at in [5, x - 2, x + 3, 198, 205] {
        assert_eq!(marked.page.link_at(at, 15), plain.page.link_at(at, 15), "{at}");
        assert_eq!(marked.page.link_at(at, 15).is_some(), at < 200, "{at}");
    }
    let before = columns(&marked).len();
    marked.key(0x41, true, false, false);
    assert_eq!(marked.selected_text().trim(), "m".repeat(24));
    // The mark is selected with all that it stands for.
    let selected = |app: &App| { let (canvas, top) = (app.draw(), app.content_top() as usize); canvas.pixels[(top + 6) * canvas.width + x as usize + 1] };
    assert_eq!(selected(&marked), 0xb4d8fa);
    assert!(before > 0);
}

#[test]
fn scripts_change_what_is_marked() {
    window(&format!("{STYLE}<p class=b id=b>short</p>"), "
        var b=document.getElementById('b');
        document.addEventListener('keydown',function(e){
            if(e.key==='l')b.textContent='mmmmmmmmmmmmmmmmmmmmmmmmmmmmmm';
            if(e.key==='s')b.scrollLeft=40;
            if(e.key==='e')b.scrollLeft=10000;
            if(e.key==='w')b.style.width='390px';
            if(e.key==='c'){b.scrollLeft=0;b.style.textOverflow='clip'}
            if(e.key==='f'){b.style.textOverflow='fade(20px)'}
            document.title=e.key+' '+getComputedStyle(b).textOverflow+' '+b.style.textOverflow+' '+b.scrollLeft;
        });", |app| {
        let press = |app: &mut App, name: &str, wanted: &str| {
            for down in [true, false] {
                app.key_event(crate::scripting::KeyboardInput { down, key: name.into(), code: name.into(), key_code: name.to_ascii_uppercase().as_bytes()[0].into(), ..Default::default() });
            }
            until(app, wanted, |app| app.native_input_frame().is_some_and(|frame| frame.title == wanted));
        };
        // The layout of the last frame that the page has sent.
        let shown = |app: &App| app.native_page_frame().unwrap().viewport.clone();
        let marks = |app: &App| shown(app).seen_line_ends([0, 400], false).marks.iter().map(|mark| mark.at[0]).collect::<Vec<_>>();
        let changed = |app: &App| { let page = shown(app); let ends = page.seen_line_ends([0, 400], false); (0..page.items.len()).map(|item| (ends.clip(item).is_some(), !ends.fades(item).is_empty())).fold((false, false), |one, other| (one.0 || other.0, one.1 || other.1)) };
        press(app, "r", "r ellipsis 0");
        assert!(marks(app).is_empty());
        press(app, "l", "l ellipsis 0");
        until(app, "a mark", |app| marks(app).len() == 1);
        assert!((150..200).contains(&marks(app)[0]));
        press(app, "s", "s ellipsis 40");
        until(app, "a line that has moved", |app| shown(app).runs.iter().any(|run| run.x == -40));
        assert!(marks(app).len() == 1 && (150..200).contains(&marks(app)[0]));
        press(app, "f", "f fade(20px) fade(20px) 40");
        until(app, "a fade", |app| marks(app).is_empty() && changed(app) == (true, true));
        press(app, "c", "c clip clip 0");
        until(app, "a line without a mark", |app| changed(app) == (false, false));
    });
}
