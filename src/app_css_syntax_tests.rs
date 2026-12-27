//! Mistakes in the style sheets of a page, in a window that keeps its page and
//! in one whose page has a thread of its own.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Each box is 40 pixels wide if the rules behind a mistake still count.
const SHEET: &str = "<!-- #a{width:40px} -->\r\n\
    .none{background:url(it's/*.png)}\r\n#b{width:40px}\r\
    #c{width:9px;content:\"open\r\n;width:40px;height:url(a{b)}\n\
    @media screen{#d{width:40px} mistake; #e{width:9px;.x{width:1px} w\\69 dth:40p\\78}\0{}}\n\
    #f{width:40px} } #f{width:9px}\n@import url(it's;a.css);#g{width:[);width:9px];width:40px";

fn check(app: &mut App) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !app.document.title.starts_with("widths") {
        assert!(Instant::now() < limit, "{} {}", app.document.title, app.status);
        app.poll_load();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.document.title, "widths a40 b40 c40 d40 e40 f40 g40 h40 i40");
}

#[test]
fn a_page_keeps_the_rules_behind_a_mistake() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-syntax-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.css"), SHEET).unwrap();
    let boxes: String = ('a'..='g').map(|id| format!("<div id={id}>x</div>")).collect();
    for (name, sheet) in [("link", "<link rel=stylesheet href=a.css>".to_owned()), ("style", format!("<style>{SHEET}</style>"))] {
        let page = folder.join(format!("{name}.html"));
        std::fs::write(&page, format!("<!doctype html><html><head><title>-</title>{sheet}</head><body>{boxes}<div id=h style=\"width:40px;x{{width:9px}}@y;height:url(it's);}} width:9px\">x</div><div id=i>x</div><script>
            document.getElementById('i').style.cssText='width:40px;height:url(a b;width:9px);--x:{{a;b}}';
            var out='widths';for(var id of 'abcdefghi')out+=' '+id+document.getElementById(id).offsetWidth;document.title=out;</script></body></html>")).unwrap();
        let run = |app: &mut App| {
            app.scripts_enabled = true;
            app.resize(640, 480);
            app.open(&page);
            check(app);
        };
        run(&mut App::new());
        let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, run).unwrap();
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
