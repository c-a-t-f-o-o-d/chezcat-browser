//! Conditions of style sheets about what the browser supports, in a window that
//! keeps its page and in one whose page has a thread of its own.
use super::*;
use std::time::{Duration, Instant};

#[test]
fn a_page_gets_the_layout_that_its_conditions_allow() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-supports-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("page.css"), "@import 'yes.css' supports(display:grid);@import 'no.css' supports(float:middle);
        .row{width:200px}.row>i{display:block;height:20px;background:#0000ff}
        @supports not (display:grid){.row>i{width:10px}}
        @supports (display:grid) and (gap:10px){.row{display:grid;grid-template-columns:1fr 1fr;column-gap:20px}}
        @supports (transform:rotate(3deg)){.row>i{height:50px}}").unwrap();
    std::fs::write(folder.join("yes.css"), "#a{height:30px}").unwrap();
    std::fs::write(folder.join("no.css"), "#a{height:90px}").unwrap();
    let page = folder.join("page.html");
    std::fs::write(&page, "<!doctype html><html><head><title>-</title><link rel=stylesheet href=page.css><style>body{margin:0}
        @supports selector(:nothing){.row{width:100px}}@supports selector(p > i){.row{margin-left:40px}}</style></head>
        <body><div class=row><i></i><i id=b></i></div><p id=a>A</p><script>
        onload=function(){
            var box=function(id){return document.getElementById(id).getBoundingClientRect()},b=box('b'),out='sizes '+b.left+' '+b.top+' '+b.width+' '+b.height+' '+box('a').height;
            var sheet=document.createElement('style');sheet.textContent='@supports (display:grid){#a{height:33px}}@supports (float:middle){#a{height:3px}}';document.head.appendChild(sheet);
            document.title=out+' '+box('a').height;
        }</script></body></html>").unwrap();
    let run = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(640, 480);
        app.open(&page);
        let limit = Instant::now() + Duration::from_secs(20);
        while !app.document.title.starts_with("sizes") || app.is_loading() {
            assert!(Instant::now() < limit, "{} {}", app.document.title, app.status);
            app.poll_load();
            if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.document.title, "sizes 150 0 90 20 30 33");
        // The second column is blue, and the gap before it is not.
        let canvas = app.draw();
        let pixel = |x: usize| canvas.pixels[(app.content_top() as usize + 10) * canvas.width + x] & 0xffffff;
        assert_eq!([135, 155, 235].map(pixel), [0xffffff, 0x0000ff, 0x0000ff]);
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}
