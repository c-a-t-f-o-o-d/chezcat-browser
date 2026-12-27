//! Pictures with size attributes beside the style sheets of a page, in a window
//! that keeps its page and in one whose page has a thread of its own.
use super::*;
use std::time::{Duration, Instant};

const DRAWING: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='160' height='120' viewBox='0 0 160 120'";

/// Until the title says that the page is done.
fn check(app: &mut App, expected: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !app.document.title.starts_with("sizes") {
        assert!(Instant::now() < limit, "{} {}", app.document.title, app.status);
        app.poll_load();
        if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.document.title, expected);
}

#[test]
fn pictures_of_a_page_keep_their_shape_in_narrow_places() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-size-hints-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.svg"), format!("{DRAWING}><rect width='160' height='120' fill='red'/></svg>")).unwrap();
    let page = folder.join("page.html");
    std::fs::write(&page, format!("<!doctype html><html><head><title>-</title><style>
        div{{width:80px}}img,svg{{max-width:100%;height:auto}}#f{{display:flex;align-items:flex-start}}#p{{position:relative;height:9px}}#p img{{position:absolute}}</style></head>
        <body><div><img id=a src=a.svg width=160 height=120 alt=''></div><div><img id=b src=none.svg width=160 height=120 alt=''></div>
        <div id=f><img id=c src=a.svg width=160 height=120 alt=''></div><div id=p><img id=d src=a.svg width=160 height=120 alt=''></div>
        <div>{DRAWING} id=e><rect width='160' height='120' fill='red'/></svg></div>
        <div><picture><source srcset=a.svg width=40 height=30><img id=g src=none.svg width=160 height=20 alt=''></picture></div>
        <div><img id=h src=a.svg width=50% alt=''></div><img id=i src=a.svg width=160 height=120 alt=''><script>
        onload=function(){{
            var by=id=>document.getElementById(id),out='sizes',size=id=>{{var box=by(id).getBoundingClientRect();out+=' '+id+Math.round(box.width)+'x'+Math.round(box.height)}};
            for(var id of 'abcdegh')size(id);
            by('i').setAttribute('width','40');size('i');
            by('i').style.height='90px';size('i');by('i').style.width='auto';size('i');by('i').removeAttribute('style');by('i').removeAttribute('width');size('i');
            document.title=out;
        }}</script></body></html>")).unwrap();
    in_both(&page, "sizes a80x60 b80x60 c80x60 d80x60 e80x60 g40x30 h40x30 i40x30 i40x90 i120x90 i160x120");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn drawings_without_a_size_fill_their_places_in_a_page() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-drawing-size-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let page = folder.join("page.html");
    let drawing = |id: &str| format!("<svg id={id} viewBox='0 0 40 30'><rect width='40' height='30' fill='red'/></svg>");
    std::fs::write(&page, format!("<!doctype html><html><head><title>-</title><style>div{{width:200px}}svg{{display:block}}#f{{display:flex;align-items:flex-start}}#g{{display:grid}}
        #p{{position:relative;height:9px}}#p svg{{position:absolute}}#e svg{{height:auto}}</style></head>
        <body><div>{}</div><div id=f>{}</div><div id=g>{}</div><div id=p>{}</div><div><svg id=e></svg></div><script>
        onload=function(){{
            var by=id=>document.getElementById(id),out='sizes',size=id=>{{var box=by(id).getBoundingClientRect();out+=' '+id+Math.round(box.width)+'x'+Math.round(box.height)}};
            for(var id of 'abcde')size(id);
            by('a').setAttribute('viewBox','0 0 40 10');size('a');by('a').style.height='20px';size('a');by('a').setAttribute('height','20');by('a').removeAttribute('style');size('a');
            by('a').removeAttribute('height');by('a').parentNode.style.width='100px';size('a');by('a').removeAttribute('viewBox');size('a');
            document.title=out;
        }}</script></body></html>", drawing("a"), drawing("b"), drawing("c"), drawing("d"))).unwrap();
    in_both(&page, "sizes a200x150 b200x150 c200x150 d200x150 e300x150 a200x50 a80x20 a80x20 a100x25 a300x150");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Opens a page in a window that keeps it and in one with a thread for it.
fn in_both(page: &std::path::Path, expected: &str) {
    let run = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(640, 480);
        app.open(page);
        check(app, expected);
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}
