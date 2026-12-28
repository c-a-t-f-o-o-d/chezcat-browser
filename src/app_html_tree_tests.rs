//! Real pages whose source depends on implied, moved and repaired elements.
use super::*;

struct Fixture(PathBuf);
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

fn open(name: &str, source: &str) -> (App, Fixture) {
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-html-tree-{name}-{}.html", std::process::id())));
    std::fs::write(&file.0, source).unwrap();
    let mut app = App::new();
    app.resize(480, 800);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    (app, file)
}

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap_or_else(|| panic!("missing {name}"))
}

#[test]
fn html_tree_actual_app_places_moved_content_and_owns_controls_and_links() {
    let (mut app, _file) = open("page", "<!DOCTYPE html><title>Tree</title><style>body{margin:0;font-size:16px}table{border-spacing:0}td{padding:0;width:200px;height:40px}</style>\
<table id=table><tr><td id=cell>Cell<div id=moved>Moved</div></table><table id=second><div id=foster>Foster</div><tr><td id=last>Last</table>\
<form id=first><input id=one value=1><form id=nested><input id=two value=2></form>\
<p><a id=outer href='#outer'>Outer <a id=inner href='#inner'>Inner</a></p><p id=bold><b>Bold<p id=next>Next</b>\
<button id=run type=button>Run</button>\
<script>document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'trusted';\
document.getElementById('second').innerHTML='<caption id=note>Note</caption><tr><td id=made>Made';document.title='owner '+document.getElementById('two').form.id;};</script>");
    assert_eq!(app.document.title, "Tree");
    assert!((0..app.document.nodes.len()).all(|node| app.document.attr(node, "id") != Some("nested")));
    let rect = |app: &App, name: &str| { let node = id(app, name); app.page.border_rects[node].unwrap() };
    let (table, foster, second) = (rect(&app, "table"), rect(&app, "foster"), rect(&app, "second"));
    assert!(table.y + table.height <= foster.y && foster.y + foster.height <= second.y, "{table:?} {foster:?} {second:?}");
    let (outer, inner) = (rect(&app, "outer"), rect(&app, "inner"));
    assert!(outer.x + outer.width <= inner.x + 1);
    assert_eq!(app.page.link_at(inner.x + 3, inner.y + inner.height / 2), Some("#inner"));
    let weight = |app: &App, text: &str| app.page.runs.iter().find(|run| run.text.trim() == text).map(|run| run.bold).unwrap();
    assert!(weight(&app, "Bold") && weight(&app, "Next") && !weight(&app, "Last"));
    let run = id(&app, "run");
    let button = app.page.controls.iter().find(|control| control.node == run).unwrap();
    let (x, y) = (button.x + 8, app.content_top() + button.y + 8 - app.scroll);
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    assert_eq!(app.document.title, "owner first", "{}", app.scripting.as_ref().unwrap().report());
    let (note, made) = (rect(&app, "note"), rect(&app, "made"));
    assert!(note.y + note.height <= made.y);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
    app.draw();
}

#[test]
fn html_tree_actual_app_opens_a_deeply_nested_document() {
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-html-tree-deep-{}.html", std::process::id())));
    std::fs::write(&file.0, format!("<title>Deep</title>{}", "<div>".repeat(5000))).unwrap();
    let mut app = App::new();
    app.resize(480, 360);
    app.open(&file.0);
    assert_eq!(app.document.title, "Deep", "{}", app.status);
    assert_eq!(app.document.nodes.len(), 5006);
    app.draw();
}

/// Run once with a page of the App and once with one on its own thread.
fn both(run: impl Fn(&mut App)) {
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| run(app)).unwrap();
}

/// Open a page with this many nested elements, and draw and scroll it.
fn deep(levels: usize, style: &str) {
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-html-tree-levels-{levels}-{}-{}.html", style.len(), std::process::id())));
    std::fs::write(&file.0, format!("<!DOCTYPE html><title>Waiting</title><style>{style}</style><p>Start</p>{}<b id=inner>Text</b>{}<p>End</p>\
        <script>var inner=document.querySelector('div > b'),count=document.querySelectorAll('div').length;\
        onload=function(){{document.title=count+' '+inner.id+' '+getComputedStyle(inner).color}};</script>",
        "<div>".repeat(levels), "</div>".repeat(levels))).unwrap();
    both(|app| {
        app.resize(480, 360);
        app.set_javascript_enabled(true);
        let start = std::time::Instant::now();
        app.open(&file.0);
        while app.document.title == "Waiting" || app.is_loading() {
            app.poll_load();
            app.poll_page_timer();
            assert!(start.elapsed().as_secs() < 100 && !app.failed, "{levels} {} {:?}", app.status, app.document.title);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(app.document.title, format!("{levels} inner rgb(1, 2, 3)"));
        app.draw();
        app.key(0x23, false, true, false);
        app.draw();
    });
}

#[test]
fn html_tree_actual_app_shows_pages_of_any_depth() {
    for levels in [150, 3000] {
        for style in ["div div b{color:rgb(1,2,3)}", "div{display:flex}b{color:rgb(1,2,3)}", "div{display:grid}b{color:rgb(1,2,3)}", "div{display:inline}b{color:rgb(1,2,3)}",
            "div{position:relative;opacity:.99}b{color:rgb(1,2,3)}", "div{display:table}b{color:rgb(1,2,3)}", "div{float:left;overflow:auto}b{color:rgb(1,2,3)}"] { deep(levels, style); }
    }
}
