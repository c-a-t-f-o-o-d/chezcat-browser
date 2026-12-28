use super::*;
use crate::app::session::{Limits, Session};
use std::time::{Duration, Instant};

const PAGE: &str = "<!DOCTYPE html><title>none</title><style>body{margin:0}</style><div style='height:3000px'></div>";

fn open(app: &mut App, body: &str, script: &str) {
    app.resize(640, 400);
    let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
    loaded.location = crate::navigation::address("https://example.test/size", &crate::navigation::Location::home()).unwrap();
    loaded.base = loaded.location.clone();
    let html = format!("{PAGE}{body}");
    loaded.document = crate::html::parse_loaded_document_with_scripting(&html, true, &|| Ok(())).unwrap();
    loaded.raw = html.into();
    loaded.initial_viewport = None;
    loaded.scripts = vec![crate::loader::Script { node: 0, label: "Size".into(), source: script.into() }];
    assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
}

fn turn(app: &mut App) {
    if !(app.poll_native_page() | app.poll_viewport_reflow() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
}

#[track_caller]
fn wait(app: &mut App, title: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while app.document.title != title {
        assert!(Instant::now() < end, "waiting for {title:?}, got {:?} {}", app.document.title, app.scripting.as_ref().map(|page| page.report()).unwrap_or_default());
        turn(app);
    }
}

fn rest(app: &mut App) {
    let end = Instant::now() + Duration::from_millis(200);
    while Instant::now() < end { turn(app); }
}

/// Once with a page of the App, and once with one on its own thread.
fn both(run: impl Fn(&mut App)) {
    run(&mut App::new());
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| run(app)).unwrap();
}

#[test]
fn a_new_size_of_the_window_sends_one_resize_event() {
    both(|app| {
        open(app, "", "var n=0;document.title='ready '+innerWidth;addEventListener('resize',function(e){n++;\
            document.title=[n,innerWidth,document.documentElement.clientWidth,e.type,e.target===window,e.isTrusted,e.bubbles,e.cancelable,e.constructor.name].join()})");
        wait(app, "ready 640");
        rest(app);
        assert_eq!(app.document.title, "ready 640", "The first size is no change.");
        app.resize(500, 400);
        wait(app, "1,500,488,resize,true,true,false,false,Event");
        app.resize(500, 400);
        rest(app);
        assert_eq!(app.document.title, "1,500,488,resize,true,true,false,false,Event");
        app.resize(500, 300);
        wait(app, "2,500,488,resize,true,true,false,false,Event");
    });
}

#[test]
fn the_handlers_of_the_window_and_of_the_body_hear_of_a_new_size() {
    both(|app| {
        open(app, "", "document.title=typeof onresize+('onresize' in window);onresize=function(){document.title='window '+innerWidth}");
        wait(app, "objecttrue");
        app.resize(500, 400);
        wait(app, "window 500");
    });
    both(|app| {
        open(app, "<script></script>", "document.body.setAttribute('onresize','document.title=\"body \"+innerWidth+(this===window)');document.title='ready'");
        wait(app, "ready");
        app.resize(450, 400);
        wait(app, "body 450true");
    });
}

#[test]
fn lists_of_media_queries_hear_of_a_change_after_resize_and_before_frames() {
    both(|app| {
        open(app, "", "var log=[],wide=matchMedia('(min-width: 600px)'),low=matchMedia('(max-height: 10px)');\
            low.onchange=function(){log.push('low')};\
            wide.addListener(function(e){log.push('list '+[e.type,e.matches,e.media,e.target===wide,wide.matches,e.isTrusted,e.constructor.name,e instanceof MediaQueryListEvent].join())});\
            wide.onchange=function(){log.push('handler')};\
            addEventListener('resize',function(){log.push('resize');requestAnimationFrame(function(){log.push('frame');document.title=log.join(' ')})});document.title='ready'");
        wait(app, "ready");
        app.resize(500, 400);
        wait(app, "resize list change,false,(min-width: 600px),true,false,true,MediaQueryListEvent,true handler frame");
        app.resize(480, 400);
        wait(app, "resize list change,false,(min-width: 600px),true,false,true,MediaQueryListEvent,true handler frame resize frame");
    });
}

#[test]
fn the_size_of_the_window_follows_the_zoom_of_the_page() {
    both(|app| {
        open(app, "", "document.title=[innerWidth,matchMedia('(width: 640px)').matches].join();onresize=function(){document.title=[innerWidth,matchMedia('(width: 320px)').matches].join()}");
        wait(app, "640,true");
        app.set_zoom(2.0);
        wait(app, "320,true");
    });
}

#[test]
fn the_handler_and_the_events_of_a_media_query_list_have_the_shape_of_the_standard() {
    both(|app| {
        open(app, "", "var out=[],list=matchMedia('all'),d=Object.getOwnPropertyDescriptor(MediaQueryList.prototype,'onchange');\
            function f(){out.push('called')}\
            out.push(list.onchange,d.enumerable,d.configurable);list.onchange=f;out.push(list.onchange===f);\
            list.dispatchEvent(new Event('change'));list.onchange=null;out.push(list.onchange);list.dispatchEvent(new Event('change'));\
            list.onchange=f;list.onchange=5;out.push(list.onchange);\
            try{d.get.call(window)}catch(e){out.push(e.name)}\
            var e=new MediaQueryListEvent('x',{matches:1,media:'print',bubbles:true}),p=new MediaQueryListEvent('y');\
            out.push(e.type,e.matches,e.media,e.bubbles,e.cancelable,e.isTrusted,e instanceof Event,p.matches,p.media==='',Object.prototype.toString.call(e));\
            try{MediaQueryListEvent('x')}catch(e){out.push(e.name)}\
            try{new MediaQueryListEvent()}catch(e){out.push(e.name)}\
            try{new MediaQueryListEvent('x',1)}catch(e){out.push(e.name)}\
            document.title=out.map(String).join()");
        wait(app, "null,true,true,true,called,null,null,TypeError,x,true,print,true,false,false,true,false,true,[object MediaQueryListEvent],TypeError,TypeError,TypeError");
    });
}

#[test]
fn an_answer_that_a_script_has_read_already_is_still_reported_once() {
    both(|app| {
        open(app, "", "var n=0,list=matchMedia('(min-width: 600px)');addEventListener('resize',function(){\
            var fresh=matchMedia('(min-width: 600px)');fresh.onchange=function(){n+=100;document.title='changed '+n};list.matches});\
            list.onchange=function(){n++;document.title='changed '+n};document.title='ready'");
        wait(app, "ready");
        app.resize(500, 400);
        wait(app, "changed 1");
        rest(app);
        assert_eq!(app.document.title, "changed 1", "A list made with the new size has nothing to report.");
        app.resize(700, 400);
        wait(app, "changed 102");
    });
}

#[test]
fn a_script_sets_values_that_use_the_environment() {
    both(|app| {
        open(app, "<div id='a' style='width:0'></div>", "var a=document.querySelector('#a'),out=[];\
            a.style.setProperty('padding-left','env(none, 5px)');out.push(a.offsetWidth);\
            a.style.paddingLeft='calc(1px + env(none, 6px))';out.push(a.offsetWidth,a.style.paddingLeft);\
            a.style.paddingLeft='env(none, 9px';out.push(a.offsetWidth);\
            a.style.paddingLeft='nothing(none, 9px)';out.push(a.offsetWidth);\
            a.style.backgroundImage='env(none, none)';out.push(a.style.backgroundImage);document.title=out.join('|')");
        wait(app, "5|7|calc(1px + env(none, 6px))|9|9|env(none, none)");
    });
}
