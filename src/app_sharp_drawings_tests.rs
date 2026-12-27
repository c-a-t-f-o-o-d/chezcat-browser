//! Drawings of files at the size of their places.
use super::*;
use crate::app::session::{Limits, Session};
use crate::app::App;
use std::collections::HashMap;

/// The left half is red. The numbers are 24 by 24 pixels.
const HALF: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24'><rect width='12' height='24' fill='#f00'/></svg>";

struct Folder(std::path::PathBuf);
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn folder(name: &str, body: &str, files: &[(&str, &str)]) -> Folder {
    let path = std::env::temp_dir().join(format!("chezcat-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("index.html"), format!("<!DOCTYPE html><html><head><title>-</title><style>body{{margin:0}}.p{{position:absolute;left:0}}</style></head><body>{body}</body></html>")).unwrap();
    for (name, text) in files { std::fs::write(path.join(name), text).unwrap(); }
    Folder(path)
}

/// Runs in a window that keeps the page and in one with a thread for it.
fn in_both(folder: &Folder, run: impl Fn(&mut App) + Copy) {
    let open = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(640, 600);
        app.open(&folder.0.join("index.html"));
        run(app);
    };
    open(&mut App::new());
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, open).unwrap();
}

/// The runs of red, white and other pixels in a row of the page.
fn row(app: &App, y: i32) -> String {
    let canvas = app.draw();
    let start = (app.content_top() + y) as usize * canvas.width;
    let mut runs: Vec<(char, usize)> = Vec::new();
    for pixel in &canvas.pixels[start..start + 300] {
        let kind = match pixel & 0xffffff { 0xff0000 => 'r', 0xffffff => 'w', _ => '?' };
        match runs.last_mut() { Some(last) if last.0 == kind => last.1 += 1, _ => runs.push((kind, 1)) }
    }
    runs.iter().map(|(kind, count)| format!("{kind}{count} ")).collect::<String>().trim_end().into()
}

fn wait(app: &mut App, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(app) {
        app.poll_load();
        if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        assert!(Instant::now() < deadline, "{} {:?}", app.document.title, app.events);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn files_are_drawn_at_the_size_that_the_page_shows() {
    let plain = HALF.replace(" viewBox='0 0 24 24'", "");
    let page = folder("sharp-files", "<img id=a class=p src=half.svg style='top:0;width:200px;height:20px;object-fit:cover'>
        <img class=p src=half.svg style='top:20px;width:200px;height:100px;object-fit:contain'>
        <img class=p src=half.svg style='top:120px;width:200px;height:100px'>
        <img class=p src=plain.svg style='top:220px;width:200px;height:20px'>
        <img class=p src=half.svg style='top:240px;width:200px;height:60px;object-fit:none'>
        <div class=p style='top:300px;width:200px;height:40px;background:url(half.svg) 0 0/100px'></div>
        <div class=p style='top:340px;width:200px;height:20px;background:#fff url(half.svg) no-repeat 50% 0/cover'></div>
        <input type=image class=p src=half.svg style='top:360px;width:100px;height:40px;padding:0;border:0'>
        <script>onload=function(){var i=document.getElementById('a');document.title='size '+i.naturalWidth+'x'+i.naturalHeight}</script>",
        &[("half.svg", HALF), ("plain.svg", &plain)]);
    in_both(&page, |app| {
        let expected = [
            (10, "r100 w200"),
            // The drawing keeps its shape in the box, also without object-fit.
            (70, "w50 r50 w200"),
            (170, "w50 r50 w200"),
            // Without a viewBox it is stretched.
            (230, "r100 w200"),
            (270, "w88 r12 w200"),
            (320, "r50 w50 r50 w150"),
            (350, "r100 w200"),
            (380, "w30 r20 w250"),
        ];
        wait(app, |app| app.document.title == "size 24x24" && expected.iter().all(|&(y, runs)| row(app, y) == runs)
            || app.document.title == "size 24x24" && !app.is_loading() && row(app, 350) != "w300" && row(app, 380) != "w300" && row(app, 320) != "w300");
        for (y, runs) in expected { assert_eq!(row(app, y), runs, "row {y}"); }
    });
}

#[test]
fn page_zoom_and_scripts_change_the_size_of_the_drawing() {
    let page = folder("sharp-zoom", "<img id=a class=p src=half.svg style='top:0;width:40px;height:40px'>
        <script>onload=function(){setTimeout(function(){document.getElementById('a').style.width=document.getElementById('a').style.height='140px';document.title='done'},0)}</script>",
        &[("half.svg", HALF)]);
    in_both(&page, |app| {
        wait(app, |app| app.document.title == "done" && row(app, 20).starts_with("r70 "));
        assert_eq!(row(app, 20), "r70 w230");
        app.set_zoom(1.5);
        wait(app, |app| row(app, 20).starts_with("r105 "));
        assert_eq!(row(app, 20), "r105 w195");
    });
}

fn film(source: &str) -> Arc<crate::image::Animation> {
    crate::image::decode_asset_checked(source.as_bytes(), &|| Ok(())).unwrap().animation.unwrap()
}

fn films(files: &[&Arc<crate::image::Animation>]) -> Films {
    files.iter().enumerate().map(|(node, file)| ((node, Layer::Image), ((*file).clone(), Instant::now()))).collect()
}

#[test]
fn drawings_are_kept_and_forgotten_with_the_frames_that_show_them() {
    let (file, prints) = (film(HALF), Prints::default());
    let films = films(&[&file, &file]);
    let first = file.frames[0].bitmap.clone();
    let frame = |sizes: &[f64]| {
        let sharp = Sharp::new(&films, &prints, 1.0, None);
        let pictures: Vec<_> = sizes.iter().map(|&size| sharp.picture(0, Layer::Image, &first, (size, size)).unwrap()).collect();
        sharp.finish();
        pictures
    };
    let pictures = frame(&[48.0, 96.0]);
    assert_eq!((pictures[0].width, pictures[1].height, prints.held()), (48, 96, 48 * 48 + 96 * 96));
    // The same place takes the same picture, also for another element.
    assert!(Arc::ptr_eq(&frame(&[48.0])[0], &pictures[0]));
    assert!(Arc::ptr_eq(&Sharp::new(&films, &prints, 1.0, None).picture(1, Layer::Image, &first, (48.2, 47.9)).unwrap(), &pictures[0]));
    // A size that grows leaves only the newest few behind.
    for size in 50..80 { frame(&[f64::from(size)]); }
    assert!(prints.held() <= 3 * 80 * 80, "{}", prints.held());
    // The size of the file needs no other picture, and other nodes have none.
    let sharp = Sharp::new(&films, &prints, 1.0, None);
    assert!(sharp.picture(0, Layer::Image, &first, (24.0, 24.0)).is_none());
    assert!(sharp.picture(0, Layer::Background, &first, (48.0, 48.0)).is_none() && !sharp.has(2, Layer::Image));
}

#[test]
fn large_places_and_many_drawings_stay_within_limits() {
    let (file, prints) = (film(HALF), Prints::default());
    let first = file.frames[0].bitmap.clone();
    let films = films(&[&file]);
    let sharp = Sharp::new(&films, &prints, 1.0, None);
    // The largest picture with the shape of the place.
    let large = sharp.picture(0, Layer::Image, &first, (8192.0, 4096.0)).unwrap();
    assert!(large.width * large.height <= MAX_PIXELS && large.width * large.height > MAX_PIXELS / 100 * 99);
    assert!((large.width as f64 / large.height as f64 - 2.0).abs() < 0.01);
    let long = sharp.picture(0, Layer::Image, &first, (40_000.0, 10.0)).unwrap();
    assert_eq!((long.width, long.height), (MAX_DIMENSION, 4));
    assert!(sharp.picture(0, Layer::Image, &first, (f64::INFINITY, 10.0)).is_none());
    // One frame uses a limited number of pixels, and the next one starts anew.
    let shown = (0..8).filter(|at| sharp.picture(0, Layer::Image, &first, (2000.0, 2000.0 - f64::from(*at))).is_some()).count();
    assert!((2..4).contains(&shown), "{shown}");
    sharp.finish();
    let next = Sharp::new(&films, &prints, 1.0, None);
    assert!(next.picture(0, Layer::Image, &first, (30.0, 30.0)).is_some());
    next.finish();
    // What no longer shows goes, except the newest two.
    assert!(prints.held() <= 2 * MAX_PIXELS + 900, "{}", prints.held());
}

#[test]
fn a_stopped_frame_does_not_decide_about_a_drawing() {
    let (file, prints) = (film(HALF), Prints::default());
    let first = file.frames[0].bitmap.clone();
    let films = films(&[&file]);
    let stop = ExecutionInterrupt::new();
    stop.cancel();
    assert!(Sharp::new(&films, &prints, 1.0, Some(&stop)).picture(0, Layer::Image, &first, (48.0, 48.0)).is_none());
    assert!(Sharp::new(&films, &prints, 1.0, None).picture(0, Layer::Image, &first, (48.0, 48.0)).is_some());
}

/// The left half is red, and the right half after a second.
fn jump() -> String { HALF.replace("/></svg>", "><animate attributeName='x' calcMode='discrete' values='0;12' dur='2s' fill='freeze'/></rect></svg>") }

#[test]
fn files_that_move_are_drawn_at_the_size_that_the_page_shows() {
    let page = folder("sharp-moving", "<img class=p src=jump.svg style='top:0;width:200px;height:200px'>
        <div class=p style='top:200px;width:200px;height:200px;background:url(jump.svg) 0 0/100px'></div>", &[("jump.svg", &jump())]);
    in_both(&page, |app| {
        // No frame has other colors, which an enlarged one would have.
        for expected in [["r100 w200", "r50 w50 r50 w150"], ["w100 r100 w100", "w50 r50 w50 r50 w100"]] {
            wait(app, |app| {
                let rows = [row(app, 100), row(app, 300)];
                // The window has another color before the page shows.
                assert!(rows.iter().all(|row| row == "?300" || !row.contains('?')), "{rows:?}");
                rows == expected
            });
        }
    });
}

#[test]
fn places_of_a_moving_file_show_their_own_times() {
    let (file, prints) = (film(&jump()), Prints::default());
    let own = file.film.as_ref().unwrap();
    assert!(own.moves());
    let films = films(&[&file, &file]);
    let first = file.frames[0].bitmap.clone();
    let frame = |time: f64| {
        let frame = Arc::new(own.frame(time, &Default::default(), &|| Ok(())).unwrap());
        prints.shows(&file, &frame, time);
        frame
    };
    let left = |picture: &Bitmap| picture.pixels[0] & 0xffffff == 0xff0000 && picture.pixels[0] >> 24 == 255;
    let (early, late) = (frame(0.5), frame(1.5));
    let draw = |shown: &Bitmap, size: f64| {
        let sharp = Sharp::new(&films, &prints, 1.0, None);
        let picture = sharp.picture(0, Layer::Image, shown, (size, size)).unwrap();
        sharp.finish();
        picture
    };
    assert!(left(&draw(&first, 48.0)) && left(&draw(&early, 48.0)) && !left(&draw(&late, 48.0)));
    // Each frame is drawn once.
    assert!(Arc::ptr_eq(&draw(&early, 48.0), &draw(&early, 48.0)) && !Arc::ptr_eq(&draw(&early, 48.0), &draw(&late, 48.0)));
    // The next frame waits for the page.
    assert!(prints.rest(&file).is_some());
    // Frames that no place shows any more go with the next one.
    drop((early, late));
    let next = frame(1.75);
    for _ in 0..3 { draw(&next, 48.0); }
    assert!(prints.held() <= 2 * 48 * 48, "{}", prints.held());
    // One that took too long goes on at its own size, and so do larger ones.
    prints.too_large(&file, 60 * 60);
    let sharp = Sharp::new(&films, &prints, 1.0, None);
    assert!(sharp.picture(0, Layer::Image, &next, (60.0, 60.0)).is_none() && sharp.picture(0, Layer::Image, &next, (90.0, 90.0)).is_none());
    assert!(sharp.picture(0, Layer::Image, &next, (59.0, 59.0)).is_some());
}

#[test]
fn a_frame_that_took_long_lets_the_page_work_first() {
    let page = folder("sharp-rest", "<img class=p src=jump.svg style='top:0;width:200px;height:200px'>", &[("jump.svg", &jump())]);
    let mut app = App::new();
    app.resize(640, 600);
    app.open(&page.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading() && app.next_svg_frame().is_some());
    let (film, began) = app.films().into_values().next().unwrap();
    let rest = Instant::now() + Duration::from_secs(60);
    app.svg_motions.prints.rest_until(&film, rest);
    assert_eq!(app.next_svg_frame(), Some(rest));
    assert!(!app.poll_svg_motions(began + Duration::from_secs(10)));
    assert!(app.poll_svg_motions(rest));
}

#[test]
fn a_moving_file_that_needs_too_long_keeps_its_own_size() {
    let dots: String = (0..6000).map(|at| format!("<circle cx='{}' cy='{}' r='9' fill='#f00' opacity='.5'/>", at % 24, at / 250)).collect();
    let slow = film(&jump().replace("</svg>", &format!("{dots}</svg>")));
    let prints = Prints::default();
    let films = films(&[&slow]);
    let begun = Instant::now();
    assert!(Sharp::new(&films, &prints, 1.0, None).picture(0, Layer::Image, &slow.frames[0].bitmap, (3000.0, 3000.0)).is_none());
    assert!(begun.elapsed() < Duration::from_secs(5) && !prints.keeps_up(&slow, 3000 * 3000));
}

#[test]
fn other_pictures_have_no_other_size() {
    let empty: Films = HashMap::new();
    assert!(!Sharp::new(&empty, &Prints::default(), 1.0, None).has(0, Layer::Image));
}

#[test]
fn files_without_a_size_fill_their_places() {
    let shape = HALF.replace(" width='24' height='24' viewBox", " viewBox");
    let none = "<svg xmlns='http://www.w3.org/2000/svg'><rect width='50%' height='100%' fill='#f00'/></svg>";
    let line = "<svg xmlns='http://www.w3.org/2000/svg' width='100%' height='10'><rect width='50%' height='100%' fill='#f00'/></svg>";
    let page = folder("sharp-no-size", "<div class=p style='top:0;width:100px'><img id=a src=shape.svg style='display:block'></div>
        <img class=p src=shape.svg style='top:100px;width:200px;height:100px;object-fit:none'>
        <div class=p style='top:200px;width:200px;height:40px;background:url(shape.svg) no-repeat'></div>
        <div class=p style='top:240px;width:200px;height:40px;background:url(none.svg)'></div>
        <div class=p style='top:280px;width:200px;height:40px;background:url(line.svg) no-repeat'></div>
        <div class=p style='top:320px;width:200px;height:40px;background:url(shape.svg) no-repeat 0 0/60px'></div>
        <img class=p src=none.svg style='top:360px;width:200px;height:40px;object-fit:contain'>
        <script>onload=function(){var i=document.getElementById('a'),b=i.getBoundingClientRect();document.title='size '+i.naturalWidth+'x'+i.naturalHeight+' '+b.width+'x'+b.height}</script>",
        &[("shape.svg", &shape), ("none.svg", none), ("line.svg", line)]);
    in_both(&page, |app| {
        let expected = [
            (10, "r50 w250"),
            (90, "r50 w250"),
            (150, "w50 r50 w200"),
            (220, "r20 w280"),
            (260, "r100 w200"),
            (285, "r100 w200"),
            (300, "w300"),
            (350, "r30 w270"),
            (380, "r100 w200"),
        ];
        wait(app, |app| app.document.title.starts_with("size") && !app.is_loading() && [220, 260, 285, 350].iter().all(|&y| row(app, y) != "w300"));
        for (y, runs) in expected { assert_eq!(row(app, y), runs, "row {y}"); }
        assert_eq!(app.document.title, "size 24x24 100x100");
    });
}

#[test]
fn pages_with_the_same_file_do_not_change_each_other() {
    let file = film(&jump());
    let (films, first) = (films(&[&file]), file.frames[0].bitmap.clone());
    let (one, other) = (Prints::default(), Prints::default());
    let draw = |prints: &Prints| {
        let sharp = Sharp::new(&films, prints, 1.0, None);
        let picture = sharp.picture(0, Layer::Image, &first, (48.0, 48.0));
        sharp.finish();
        picture
    };
    let drawn = draw(&one).unwrap();
    assert!(Arc::ptr_eq(&draw(&one).unwrap(), &drawn) && other.held() == 0 && other.rest(&file).is_none());
    // A frame that took too long in one page, and one that shows a later time.
    one.too_large(&file, 40 * 40);
    let late = Arc::new(file.film.as_ref().unwrap().frame(1.5, &Default::default(), &|| Ok(())).unwrap());
    one.shows(&file, &late, 1.5);
    assert_eq!((one.time_of(&file, &late), other.time_of(&file, &late)), (1.5, 0.0));
    assert!(draw(&one).is_none() && !Arc::ptr_eq(&draw(&other).unwrap(), &drawn));
    // What was drawn goes with the file, or with the page.
    let kept = Arc::downgrade(&drawn);
    drop((films, file, drawn));
    assert!(kept.strong_count() == 1);
    one.sweep();
    assert!(kept.strong_count() == 0 && one.0.borrow().is_empty());
}

/// Nothing in the file can change behind a shared reference.
#[test]
fn a_file_that_was_read_never_changes() {
    fn fixed<T: std::panic::RefUnwindSafe + Sync>() {}
    fixed::<Film>();
    let source = include_str!("image_svg_animation.rs");
    let film = &source[source.find("pub struct Film {").unwrap()..];
    let film = &film[..film.find("\n}").unwrap()];
    assert!(["Mutex", "RwLock", "Atomic", "Once", "Cell"].iter().all(|lock| !film.contains(lock)), "{film}");
}
