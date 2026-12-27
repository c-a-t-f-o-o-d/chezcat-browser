//! Actual App/layout/pixel controls over original local markup, no OS input,
//! JavaScript, public service, external asset, audio device or reference renderer.
use super::*;
use std::sync::atomic::{AtomicUsize,Ordering};

const PAGE:&str=r#"<!doctype html><html><head><title>Original media layout</title><style>
html,body{margin:0;padding:0}#navigation{padding-left:120px;background:#eeeeee}
#navigation ul{margin:0;padding:0}#navigation li{display:block;height:24px}
#result{width:160px;height:32px;background:#aa2200;color:white}#after{height:16px;background:#224488}
@media screen and (min-width:1024px) and (hover:hover){#navigation{display:none}#result{background:#008844}}
@media screen and (max-width:1023px){#result{width:96px}}
@media print{#result{display:none}}@media screen and (original-unknown:1){#after{height:300px}}
</style></head><body><nav id=navigation><ul><li><a href=#result>First original link</a></li><li><a href=#after>Second original link</a></li></ul></nav>
<div id=result>Conditional paint</div><div id=after>Following content</div></body></html>"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {Self::from_source(PAGE)}
    fn from_source(source:&str)->Self {
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let folder=std::env::temp_dir().join(format!("chezcat-media-query-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&folder).unwrap();std::fs::write(folder.join("page.html"),source).unwrap();Self(folder)
    }
    fn open(&self)->App {let mut app=App::new();app.scripts_enabled=false;app.open(&self.0.join("page.html"));assert!(!app.failed,"{}",app.status);assert!(!app.is_loading());app}
}
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn id(app:&App,value:&str)->usize {(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(value)).unwrap()}
fn sample(app:&App,node:usize)->u32 {
    let rect=app.page.border_rects[node].unwrap();let canvas=app.draw();
    let x=rect.x+rect.width-2;let y=app.content_top()+rect.y+rect.height-2;
    assert!(x>=0&&y>=0&&(x as usize)<canvas.width&&(y as usize)<canvas.height);
    canvas.pixels[y as usize*canvas.width+x as usize]
}

// Normal whitespace creates separate native text runs. Bind every expected
// piece and actual hit to the one genuine href/DOM owner; do not join arbitrary
// page text or substitute a presence-only link-target assertion.
fn visible_link(app:&App,href:&str,owner:usize,words:&[&str])->(i32,i32) {
    let target=app.page.link_targets().position(|value|value==href).unwrap();
    let runs:Vec<_>=app.page.runs.iter().filter(|run|run.link==Some(target)).collect();
    assert_eq!(runs.iter().map(|run|run.text.as_str()).collect::<Vec<_>>(),words);
    for run in &runs {
        assert!(run.width()>1&&run.height()>1);
        assert_eq!(app.page.link_at(run.x+1,run.y+1),Some(href));
        assert_eq!(app.page.link_node_at(run.x+1,run.y+1),Some(owner));
    }
    (runs[0].x+1,runs[0].y+1)
}
fn hidden_navigation(app:&App) {
    assert!(app.page.link_targets().all(|href|href!="#result"&&href!="#after"));
    assert!(app.page.runs.iter().all(|run|run.link.is_none()));
}

#[test]
fn css_media_actual_app_resize_uses_full_viewport_and_preserves_document_and_pixels(){
    let fixture=Fixture::new();let mut app=fixture.open();
    let result=id(&app,"result");let navigation=id(&app,"navigation");let after=id(&app,"after");
    let anchor=|href:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"href")==Some(href)).unwrap();
    let first=anchor("#result");let second=anchor("#after");
    let nodes=app.document.nodes.as_ptr();let raw=app.raw.clone();let location=app.location.display();let events=app.events.clone();
    app.resize(1024,760);
    assert_eq!(app.document.media_environment.unwrap().width,1024.0);
    assert!(app.page.border_rects[navigation].is_none(),"line width1012 must not replace media viewport1024");
    let wide=app.page.border_rects[result].unwrap();assert_eq!((wide.y,wide.width,wide.height),(0,160,32));
    assert_eq!(app.page.border_rects[after].unwrap().y,32);assert_eq!(sample(&app,result),0x008844);
    hidden_navigation(&app);
    app.resize(1023,760);
    let narrow=app.page.border_rects[result].unwrap();assert_eq!((narrow.y,narrow.width,narrow.height),(48,96,32));
    assert_eq!(app.page.border_rects[after].unwrap().y,80);assert_eq!(sample(&app,result),0xaa2200);
    let old_hit=visible_link(&app,"#result",first,&["First","original","link"]);
    visible_link(&app,"#after",second,&["Second","original","link"]);
    app.resize(1024,760);assert_eq!(sample(&app,result),0x008844);assert_eq!(app.page.border_rects[result].unwrap().y,0);
    hidden_navigation(&app);
    assert_eq!(app.page.link_at(old_hit.0,old_hit.1),None);
    assert_eq!(app.page.link_node_at(old_hit.0,old_hit.1),None);
    assert_eq!(app.document.attr(first,"href"),Some("#result"));assert_eq!(app.document.attr(second,"href"),Some("#after"));
    assert_eq!(app.document.nodes.as_ptr(),nodes);assert_eq!(app.raw,raw);assert_eq!(app.location.display(),location);assert_eq!(app.events,events);
    assert!(app.scripting.is_none());assert!(app.styles.is_empty());assert!(!app.is_loading());
}

#[test]
fn css_media_actual_app_paints_linked_auto_palette_and_resizes_at_initial_rem_breakpoint() {
    let fixture = Fixture::from_source(r#"<!doctype html><html data-mode="auto" data-palette="light"><head>
        <style>html{font-size:32px}#panel{height:32px;width:96px;background:#992200}</style>
        <link rel="stylesheet" media="(prefers-color-scheme:light)" href="palette.css">
        <style media="(prefers-color-scheme:light)">#panel{height:40px}</style>
        <style media="(prefers-color-scheme:dark)">#panel{height:88px}</style>
        </head><body><div id="panel"></div></body></html>"#);
    std::fs::write(fixture.0.join("palette.css"), r#"
        @media (prefers-color-scheme:light) {
            :root[data-mode=auto][data-palette=light] { --surface:#176954 }
            #panel { background-color:var(--surface) }
            @media (min-width:64rem) { #panel { width:208px } }
        }
        @media (prefers-color-scheme:dark) { #panel { background:#332211 } }"#).unwrap();
    let mut app = fixture.open();
    assert_eq!(app.styles.len(), 1, "{:?}", app.events);
    let panel = id(&app, "panel");
    for (viewport, width) in [(1023, 96), (1024, 208), (1023, 96)] {
        app.resize(viewport, 760);
        let rect = app.page.border_rects[panel].unwrap();
        assert_eq!((rect.width, rect.height), (width, 40));
        assert_eq!(sample(&app, panel), 0x176954);
    }
}

/// Sheets for two sizes of the window, one that needs a third size, one for paper
/// and one whose condition nobody knows.
const SHEETS: &str = r#"<link rel=stylesheet media="screen and (min-width: 900px)" href=wide.css>
    <link rel=stylesheet media="not ((min-width: 900px) or (max-width: 500px))" href=middle.css>
    <link rel=stylesheet media="(width <= 500px)" href=narrow.css><link rel=stylesheet media=print href=print.css>
    <link rel=stylesheet media="(future: 1)" href=future.css><style media="(min-width: 60em)">#panel{height:60px}</style>"#;

fn sheets(page: &str) -> Fixture {
    let fixture = Fixture::from_source(page);
    for (name, width) in [("wide", 300), ("middle", 200), ("narrow", 100), ("print", 40), ("future", 50)] {
        std::fs::write(fixture.0.join(format!("{name}.css")), format!("#panel{{width:{width}px}}")).unwrap();
    }
    fixture
}

#[test]
fn style_sheets_apply_for_the_size_that_their_media_names() {
    let page = format!("<!doctype html><html><head><style>#panel{{height:30px;background:#176954}}</style>{SHEETS}</head><body><div id=panel></div></body></html>");
    let fixture = sheets(&page);
    let mut app = fixture.open();
    // All that can apply are there, so a change of the window asks for nothing.
    assert_eq!(app.styles.len(), 3, "{:?}", app.events);
    for name in ["wide", "middle", "narrow", "print", "future"] { std::fs::remove_file(fixture.0.join(format!("{name}.css"))).unwrap(); }
    let (panel, events) = (id(&app, "panel"), app.events.clone());
    for (window, width, height) in [(1000, 300, 60), (960, 300, 60), (959, 300, 30), (900, 300, 30), (899, 200, 30), (501, 200, 30), (500, 100, 30), (1200, 300, 60)] {
        app.resize(window, 760);
        let rect = app.page.border_rects[panel].unwrap();
        assert_eq!((rect.width, rect.height), (width, height), "{window}");
        assert_eq!(sample(&app, panel), 0x176954);
    }
    // The zoom changes the size in the units of the page.
    app.set_zoom(1.5);
    assert_eq!(app.page.border_rects[panel].unwrap().width, 300);
    assert_eq!(app.events, events);
}

#[test]
fn scripts_see_the_sheets_of_the_present_window() {
    let page = format!("<!doctype html><html><head><title>Waiting</title>{SHEETS}</head><body><div id=panel></div><script>
        var links = document.querySelectorAll('link'), panel = document.getElementById('panel');
        setInterval(function() {{
            document.title = panel.offsetWidth + ' ' + links.length + ' ' + Array.from(links).map(link => matchMedia(link.media).matches ? 1 : 0).join('');
        }}, 10);</script></body></html>");
    let fixture = sheets(&page);
    let run = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(1000, 700);
        app.open(&fixture.0.join("page.html"));
        for (window, expected) in [(1000, "300 5 10000"), (700, "200 5 01000"), (400, "100 5 00100"), (900, "300 5 10000")] {
            app.resize(window, 700);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(40);
            while app.document.title != expected {
                assert!(std::time::Instant::now() < until, "{window}: {} {:?}", app.document.title, app.events);
                app.poll_load();
                if app.next_page_timer().is_some_and(|due| due <= std::time::Instant::now()) { app.poll_page_timer(); }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}

#[test]
fn css_media_actual_app_zoom_recomputes_css_viewport_without_reloading_source(){
    let fixture=Fixture::new();let mut app=fixture.open();let result=id(&app,"result");
    app.resize(1280,760);let nodes=app.document.nodes.as_ptr();let raw=app.raw.clone();let events=app.events.clone();
    app.set_zoom(1.25);assert_eq!(app.document.media_environment.unwrap().width,1024.0);
    assert_eq!(sample(&app,result),0x008844);assert_eq!(app.page.border_rects[result].unwrap().y,0);
    app.resize(1279,760);assert!(app.document.media_environment.unwrap().width<1024.0);
    assert_eq!(sample(&app,result),0xaa2200);assert!(app.page.border_rects[result].unwrap().y>0);
    app.set_zoom(1.0);assert_eq!(sample(&app,result),0x008844);assert_eq!(app.page.border_rects[result].unwrap().y,0);
    assert_eq!(app.document.nodes.as_ptr(),nodes);assert_eq!(app.raw,raw);assert_eq!(app.events,events);assert!(app.scripting.is_none());
}

// Original local CSS-only App acceptance. This uses no third-party CSS, scripts,
// service, reference renderer, OS input or device. Layout/paint/hits are genuine.
const RESPONSIVE: &str = r#"<!doctype html><html><head><title>Original responsive CSS gates</title><style>
html{font-size:32px;box-sizing:border-box}body{margin:0;font-size:18px}
*,::before,::after{box-sizing:inherit}
.row{display:flex;flex-flow:row wrap;width:100%}
.panel{width:100%;height:40px;padding:4px;border:2px solid #264b73;flex:0 0 auto;min-width:0}
@media print,screen and (min-width:64em){.panel{width:50%}}
#first{background:#aa2200}#second{background:#008844}
.panel::before,.panel::after{display:block;width:9000px;height:9000px;background:#ff0000}
#guard{width:16px;height:16px;background:#168048}
#guard,::original-unsupported{background:#ff0000}
</style></head><body><div id=row class=row><div id=first class=panel><a id=link href=#destination>Original result</a></div><div id=second class=panel>Second panel</div></div><div id=guard></div><div id=destination></div></body></html>"#;

fn responsive_pixels(app:&App,node:usize,color:u32) {
    let rect=app.page.border_rects[node].unwrap();let canvas=app.draw();
    // Inside actual padding, clear of both the solid border and text glyphs.
    let x=rect.x+3;let y=app.content_top()+rect.y+3;
    assert!(x>=0&&y>=0&&(x as usize)<canvas.width&&(y as usize)<canvas.height);
    assert_eq!(canvas.pixels[y as usize*canvas.width+x as usize],color);
}
fn responsive_state(app:&App,wide:bool) {
    let styles=crate::css::compute(&app.document,&app.styles);
    for name in ["row","first","second"] {
        let node=id(app,name);
        assert!(styles[node].border_box,"{name} must inherit the root border-box through the universal rule: {:?}",styles[node]);
    }
    let expected=crate::css::Length::Percent(if wide {50.0}else{100.0});
    assert_eq!(styles[id(app,"first")].width,expected,"Actual App media environment must choose the panel width");
    let row=app.page.border_rects[id(app,"row")].unwrap();
    let first=app.page.border_rects[id(app,"first")].unwrap();
    let second=app.page.border_rects[id(app,"second")].unwrap();
    if wide {
        assert_eq!(first.y,second.y,"Admitted 64em plus inherited border-box must actually form one row: row={row:?}, first={first:?}, second={second:?}, style={:?}",styles[id(app,"first")]);
        assert!((second.x-first.x-first.width).abs()<=1);
        assert!((first.width+second.width-row.width).abs()<=1);
    } else {
        assert!(second.y>=first.y+first.height,"Below the initial-font threshold, actual panels stack");
        assert!((first.width-row.width).abs()<=1);assert!((second.width-row.width).abs()<=1);
    }
    responsive_pixels(app,id(app,"first"),0xaa2200);responsive_pixels(app,id(app,"second"),0x008844);
    responsive_pixels(app,id(app,"guard"),0x168048);
    assert!(app.page.height<200,"Pseudo target rules must not create or restyle ordinary boxes");
    visible_link(app,"#destination",id(app,"link"),&["Original","result"]);
}

#[test]
fn css_responsive_actual_app_em_pseudo_inherit_wide_narrow_zoom_and_owned_pixels() {
    let fixture=Fixture::from_source(RESPONSIVE);let mut app=fixture.open();
    let nodes=app.document.nodes.as_ptr();let raw=app.raw.clone();let location=app.location.display();let epoch=app.script_epoch;
    app.resize(1023,760);responsive_state(&app,false);
    app.resize(1024,760);assert_eq!(app.document.media_environment.unwrap().width,1024.0);responsive_state(&app,true);
    app.resize(640,760);responsive_state(&app,false);
    app.resize(1280,760);responsive_state(&app,true);
    app.set_zoom(1.25);assert_eq!(app.document.media_environment.unwrap().width,1024.0);responsive_state(&app,true);
    app.resize(1279,760);assert!(app.document.media_environment.unwrap().width<1024.0);responsive_state(&app,false);
    app.set_zoom(1.0);responsive_state(&app,true);
    assert_eq!(app.document.nodes.as_ptr(),nodes);assert_eq!(app.raw,raw);assert_eq!(app.location.display(),location);assert_eq!(app.script_epoch,epoch);
    assert!(!app.failed);assert!(!app.is_loading());assert!(app.scripting.is_none());
}
