//! Generated content in the window.
use super::tests::{logged, press, release, until, window};
use crate::app::*;

const RED: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
const BLUE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYPgPAAEDAQAIicLsAAAAAElFTkSuQmCC";

fn app(sheet: &str, body: &str) -> App {
    let mut app = App::new();
    app.resize(500, 420);
    app.raw = format!("<!DOCTYPE html><html><head><style>body,p{{margin:0}}{sheet}</style></head><body>{body}</body></html>");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// A box looks the same as an element with the same style and the same text.
#[test]
fn a_box_is_drawn_like_an_element() {
    for style in [
        "", "color:red;font-weight:bold;text-decoration:underline wavy", "font-size:30px;letter-spacing:2px;text-shadow:2px 2px 3px red", "display:block;background:#0000ff;padding:5px;border:2px solid red;margin:3px",
        "display:inline-block;width:80px;height:40px;background:#00ff00;border-radius:12px;text-align:center", "float:right;border:1px solid", "position:absolute;right:5px;top:9px;background:#ffff00;z-index:-1",
        "position:absolute;inset:0;background:#00ffff;opacity:.5", "display:flex;justify-content:center;gap:4px", "display:inline-block;transform:translate(20px,10px);background:#ff00ff", "translate:5px 6px;display:block;background:#ff00ff",
        "display:block;overflow:hidden;width:30px;white-space:nowrap;text-overflow:ellipsis", "text-transform:uppercase;vertical-align:super;font-size:10px", "display:block;writing-mode:vertical-rl;height:60px", "visibility:hidden", "display:table;border:1px solid;border-spacing:4px",
        "text-emphasis:dot;line-height:40px", "opacity:.3;position:relative;left:10px",
    ] {
        for (before, after) in [(true, false), (false, true), (true, true)] {
            let host = "#p{position:relative;width:300px;font-size:18px}";
            let (sides, parts) = ([(before, "before"), (after, "after")], ["<s>Word one</s>", ""]);
            let sheet: String = sides.iter().filter(|side| side.0).map(|side| format!("#p::{}{{content:'Word one';{style}}}", side.1)).collect();
            let own = app(&format!("{host}{sheet}"), "<p id=p>some text</p>");
            let part = |shown: bool| parts[usize::from(!shown)];
            let like = app(&format!("{host}s{{text-decoration:none;{style}}}"), &format!("<p id=p>{}some text{}</p>", part(before), part(after)));
            assert!(own.draw().pixels == like.draw().pixels, "{style} {before} {after}");
        }
    }
}

#[test]
fn background_pictures_of_a_box_and_of_its_element_are_different_ones() {
    window(&format!("<style>#p{{width:60px;height:40px;background:url({RED})}}#p::before{{content:'';display:block;width:20px;height:20px;background:url({BLUE})}}</style><div id=p></div>"), "", |app| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            app.poll_native_page();
            app.poll_dynamic_images();
            let (canvas, top) = (app.draw(), app.content_top() as usize);
            let colors = [(5, 5), (30, 5), (5, 30)].map(|(x, y)| canvas.pixels[(top + y) * canvas.width + x]);
            if colors == [0x0000ff, 0xff0000, 0xff0000] { break; }
            assert!(std::time::Instant::now() < end, "{colors:x?} {} {:?}", app.backgrounds.len(), app.events);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
}

fn drawing(width: i32, height: i32, color: &str, more: &str) -> String {
    format!("url(\"data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='100%25' height='100%25' fill='{color}'>{more}</rect></svg>\")")
}

/// What a page shows at some places once everything has come.
fn shows(app: &mut App, places: &[(usize, usize)], wanted: &[u32]) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.poll_native_page();
        app.poll_dynamic_images();
        let (canvas, top) = (app.draw(), app.content_top() as usize);
        let colors: Vec<u32> = places.iter().map(|(x, y)| canvas.pixels[(top + y) * canvas.width + x]).collect();
        if colors == wanted { return; }
        assert!(std::time::Instant::now() < end, "{colors:x?} {} {:?}", app.backgrounds.len(), app.events);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// An element shows its picture when it has come, and its own content again
/// when the value is gone. Its links and its label work all the time.
#[test]
fn a_picture_replaces_an_element_in_a_window() {
    let (red, blue) = (drawing(40, 30, "red", ""), drawing(20, 50, "blue", ""));
    window(&format!("<style>body{{margin:0;background:white}}p{{margin:0;height:60px}}#l{{content:{red}}}#l.on{{content:{blue}}}#l.off{{content:none}}</style><p><label id=l for=c>text</label></p><input type=checkbox id=c>"), "
        var l=by('l'),seen=[];
        by('c').addEventListener('change',function(){seen.push(l.offsetWidth+'x'+l.offsetHeight);l.className=l.className===''?'on':l.className==='on'?'off':'';document.title=seen.join(' ')});", |app| {
        shows(app, &[(5, 5), (35, 25), (45, 5), (5, 35)], &[0xff0000, 0xff0000, 0xffffff, 0xffffff]);
        let click = |app: &mut App, title: &str| {
            press(app, 5, 5);
            release(app, 5, 5);
            until(app, title, |app| app.native_input_frame().is_some_and(|frame| frame.title.starts_with(title)));
        };
        click(app, "40x30");
        shows(app, &[(5, 5), (15, 45), (25, 5)], &[0x0000ff, 0x0000ff, 0xffffff]);
        click(app, "40x30 20x50");
        until(app, "text", |app| app.native_page_frame().is_some_and(|frame| frame.viewport.runs.iter().any(|run| run.text == "text")));
    });
}

/// The picture makes room for itself when it comes, and scripts measure that.
#[test]
fn a_picture_in_a_box_loads_and_takes_its_room() {
    let (red, blue) = (drawing(40, 30, "red", ""), drawing(60, 20, "blue", ""));
    window(&format!("<style>body{{margin:0}}#p{{display:inline-block;vertical-align:top;line-height:0;background:#00ff00}}#p::before{{content:{red}}}#p::after{{content:url(missing:x)}}#p.on::before{{content:{blue} {red}}}#p.off::before{{content:none}}</style><div id=p><b style='display:inline-block;width:10px;height:5px'></b></div>"), "
        var p=by('p');
        document.addEventListener('keydown',function(e){p.className=e.key==='a'?'on':e.key==='b'?'off':p.className;document.title=e.key+' '+p.offsetWidth+' '+p.offsetHeight});", |app| {
        let key = |app: &mut App, key: &str, wanted: &str| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                app.key_event(crate::scripting::KeyboardInput { down: true, key: key.into(), code: key.into(), key_code: key.to_ascii_uppercase().as_bytes()[0].into(), ..Default::default() });
                let until = std::time::Instant::now() + std::time::Duration::from_millis(100);
                while std::time::Instant::now() < until { app.poll_native_page(); app.poll_dynamic_images(); std::thread::sleep(std::time::Duration::from_millis(2)); }
                let title = app.native_input_frame().map(|frame| frame.title.clone()).unwrap_or_default();
                if title == wanted { return; }
                assert!(std::time::Instant::now() < end, "{title} {wanted}");
            }
        };
        shows(app, &[(5, 5), (35, 25), (45, 5)], &[0xff0000, 0xff0000, 0x00ff00]);
        key(app, "x", "x 50 30");
        key(app, "a", "a 110 30");
        shows(app, &[(5, 15), (55, 25), (65, 5), (105, 5)], &[0x0000ff, 0x0000ff, 0xff0000, 0x00ff00]);
        key(app, "b", "b 10 5");
        shows(app, &[(5, 2), (15, 2)], &[0x00ff00, 0xffffff]);
    });
}

/// A page waits with its `load` event for these pictures.
#[test]
fn the_load_event_comes_after_the_picture() {
    let red = drawing(40, 30, "red", "");
    window(&format!("<style>#p{{display:inline-block;line-height:0}}#p::before{{content:{red}}}</style><div id=p></div>"), "addEventListener('load',function(){document.title='loaded '+by('p').offsetWidth})", |app| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.native_input_frame().is_some_and(|frame| frame.title.starts_with("loaded")) {
            assert!(std::time::Instant::now() < end, "{:?}", app.events);
            app.poll_native_page(); app.poll_dynamic_images(); app.poll_page_timer();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(app.native_input_frame().unwrap().title, "loaded 40");
    });
}

#[test]
fn a_moving_picture_in_a_box_moves() {
    let moving = drawing(40, 30, "red", "<animate attributeName='fill' begin='0.2s' dur='0.1s' from='blue' to='blue' fill='freeze'/>");
    window(&format!("<style>body{{margin:0}}#p{{line-height:0}}#p::before{{content:{moving}}}</style><div id=p></div>"), "", |app| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            app.poll_native_page(); app.poll_dynamic_images(); app.poll_page_timer();
            let (canvas, top) = (app.draw(), app.content_top() as usize);
            if canvas.pixels[(top + 5) * canvas.width + 5] == 0x0000ff { break; }
            assert!(std::time::Instant::now() < end, "{:x}", canvas.pixels[(top + 5) * canvas.width + 5]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
}

/// Scripts change what is counted and read the three properties.
#[test]
fn counters_follow_the_changes_of_scripts() {
    let wait = |app: &mut App, wanted: &str| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            app.poll_native_page();
            let Some(frame) = app.native_page_frame() else { std::thread::sleep(std::time::Duration::from_millis(1)); continue };
            let mut runs: Vec<_> = frame.viewport.runs.iter().filter(|run| run.text.ends_with('.')).map(|run| (run.y, run.x, run.text.clone())).collect();
            runs.sort();
            let found = format!("{} {}", frame.title, runs.into_iter().map(|run| run.2).collect::<Vec<_>>().join(" "));
            if found == wanted { return; }
            assert!(std::time::Instant::now() < end, "{found} / {wanted}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    window("<style>h2{counter-increment:h;font-size:16px}h2::before{content:counters(h,'-') '.'}</style><div id=d><h2 id=a>a</h2><h2 id=b>b</h2></div><ol id=l><li>x</li><li id=i>y</li></ol>", "
        var step=0,l=by('l'),d=by('d'),now=function(name){return getComputedStyle(d)[name]};
        var steps=[
            function(){l.reversed=true;return 'reversed'},
            function(){l.start=8;return 'start'},
            function(){by('i').value=40;return 'value'},
            function(){l.reversed=false;l.removeAttribute('start');l.appendChild(document.createElement('li')).textContent='z';return 'item'},
            function(){d.style.counterReset='h 3';return d.style.counterReset+','+now('counterReset')+','+now('counter-increment')},
            function(){d.style.counterReset='h 1 2';d.style.setProperty('counter-set','h');return d.style.cssText+now('counterSet')},
            function(){by('a').style.display='none';return 'hidden'},
            function(){d.style.cssText='counter-reset: reversed(h)';by('b').style.counterIncrement='h -4';return now('counterReset')+','+CSS.supports('counter-set','a 1')+CSS.supports('counter-set','1')},
            function(){d.style.contain='style';d.style.counterReset='';return d.style.cssText+now('contain')+CSS.supports('contain','layout')}];
        document.addEventListener('keydown',function(){document.title=steps[step++]()});", |app| {
        let key = |app: &mut App| app.key_event(crate::scripting::KeyboardInput { down: true, key: "a".into(), code: "KeyA".into(), key_code: 65, ..Default::default() });
        wait(app, "ready 1. 2. 1. 2.");
        for wanted in ["reversed 1. 2. 2. 1.", "start 1. 2. 8. 7.", "value 1. 2. 8. 40.", "item 1. 2. 1. 40. 41.", "h 3,h 3,none 4. 5. 1. 40. 41.",
            "counter-reset: h 3; counter-set: h;h 0 1. 2. 1. 40. 41.", "hidden 1. 1. 40. 41.", "reversed(h),truefalse 4. 1. 40. 41.", "contain: style;stylefalse -4. 1. 40. 41."] {
            key(app);
            wait(app, wanted);
        }
    });
}

/// Boxes that show the same file wait for one answer, and others for theirs.
#[test]
fn one_file_serves_all_boxes_that_wait_for_it() {
    let (red, other) = (drawing(4, 4, "red", ""), drawing(4, 4, "blue", ""));
    let mut app = app(&format!("i::before{{content:{red}}}i{{background:{red}}}b::after{{content:{other}}}i,b{{display:block}}"), &"<i>x</i><b>y</b>".repeat(20));
    assert_eq!((app.pending_backgrounds.len(), app.backgrounds.len()), (60, 0));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut answers = Vec::new();
    while !app.pending_backgrounds.is_empty() {
        assert!(std::time::Instant::now() < end, "{:?}", app.events);
        if app.poll_dynamic_images() { answers.push(app.backgrounds.len()); }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(answers == [40, 60] || answers == [20, 60], "{answers:?}");
    assert!(!app.poll_dynamic_images());
}

/// The same where the window lays the page out itself.
#[test]
fn a_page_without_a_thread_shows_the_picture_too() {
    let mut app = app(&format!("#p{{line-height:0}}#p::before{{content:{} {}}}", drawing(40, 30, "red", ""), format!("url({BLUE})")), "<p id=p></p><p>next</p>");
    shows(&mut app, &[(5, 5), (40, 29)], &[0xff0000, 0x0000ff]);
    assert!(app.page.runs.iter().all(|run| run.y > 30), "{:?}", app.page.runs.iter().map(|run| run.y).collect::<Vec<_>>());
}

/// Text from style sheets can be selected and copied like that of the document.
#[test]
fn generated_text_is_selected_and_copied() {
    let mut app = app("b::before{content:'['}b::after{content:']'}", "<p>a <b>c</b> d</p><p><q>e</q></p>");
    app.key(0x41, true, false, false);
    assert_eq!(app.selected_text().split_whitespace().collect::<Vec<_>>(), ["a", "[c]", "d", "\u{201c}e\u{201d}"]);
    let selection = app.selection;
    // A narrow window lays the page out again, and the same text is selected.
    app.resize(460, 420);
    app.reflow();
    assert!(app.selection.is_some() && selection.is_some());
    assert_eq!(app.selected_text().split_whitespace().collect::<Vec<_>>(), ["a", "[c]", "d", "\u{201c}e\u{201d}"]);
}

#[test]
fn a_press_on_a_box_goes_to_its_element() {
    window("<style>#a::after{content:'';display:block;width:100px;height:50px;background:#ff0000}</style><div id=a style='width:200px'></div><p id=b style='margin:0;height:30px'></p>",
        "watch('mousedown click',function(e){return e.offsetX+','+e.offsetY})", |app| {
        press(app, 30, 20);
        release(app, 30, 20);
        logged(app, "mousedown:a30,20 click:a30,20");
    });
}

#[test]
fn scripts_change_what_a_box_shows() {
    window("<style>.on::before{content:'on ' attr(data-n)}.on[data-n='2']::after{content:'!'}#h{width:300px;height:20px}</style><div id=h><p id=p data-n=1 style='margin:0;display:inline-block'>x</p></div>", "
        var p=by('p'),style=getComputedStyle(p);
        document.addEventListener('keydown',function(e){
            if(e.key==='a')p.className='on';
            if(e.key==='b')p.setAttribute('data-n','2');
            if(e.key==='c')p.className='';
            document.title=e.key+' '+p.offsetWidth+' '+style.content+' '+style.quotes+' '+p.childNodes.length+' '+p.textContent;
        });", |app| {
        let texts = |app: &App| app.native_page_frame().unwrap().viewport.runs.iter().map(|run| run.text.clone()).collect::<Vec<_>>().concat();
        let mut widths = Vec::new();
        for (key, shown) in [("a", "on1x"), ("b", "on2x!"), ("c", "x")] {
            app.key_event(crate::scripting::KeyboardInput { down: true, key: key.into(), code: key.into(), key_code: key.to_ascii_uppercase().as_bytes()[0].into(), ..Default::default() });
            until(app, key, |app| app.native_input_frame().is_some_and(|frame| frame.title.starts_with(&format!("{key} "))) && texts(app).replace(' ', "") == shown);
            let title = app.native_input_frame().unwrap().title.clone();
            let parts: Vec<&str> = title.split(' ').collect();
            assert_eq!(parts[2..], ["normal", "auto", "1", "x"], "{title}");
            widths.push(parts[1].parse::<i32>().unwrap());
        }
        assert!(widths[1] > widths[0] && widths[0] > widths[2] + 20, "{widths:?}");
    });
}

/// The page thread and the window without scripts change styles on hover.
#[test]
fn a_box_can_come_with_the_pointer() {
    window("<style>#p{width:100px;height:40px}#p:hover::before{content:'tip'}</style><div id=p></div>", "", |app| {
        let count = |app: &App| app.native_page_frame().unwrap().viewport.runs.len();
        assert_eq!(count(app), 0);
        let top = app.content_top();
        app.pointer_move(20, top + 20, false);
        until(app, "the tip", |app| count(app) == 1);
        app.pointer_move(20, top + 200, false);
        until(app, "no tip", |app| count(app) == 0);
    });
}

/// Scripts change the style of a list and the sheet that defines one, and read
/// the value back.
#[test]
fn the_markers_of_a_list_follow_the_changes_of_scripts() {
    window("<style id=s>@counter-style Own{symbols:a;suffix:')'}</style><ol id=l style='list-style-type:Own'><li>x</li><li id=b>x</li></ol>", "
        var l=by('l'),steps=[
            function(){},
            function(){by('s').textContent=\"@counter-style Own{system:extends upper-roman;suffix:'/'}\"},
            function(){l.style.listStyleType='hebrew'},
            function(){l.style.listStyleType='1px';l.style.listStyleType='Ab'},
            function(){l.style.listStyleType='';l.setAttribute('type','a')},
            function(){by('s').textContent=\"ol{list-style:symbols(cyclic '*')}li+li{list-style:'a-b' inside}\"}];
        document.addEventListener('keydown',function(){steps.shift()();document.title=getComputedStyle(by('b')).listStyleType+'|'+l.style.listStyleType});", |app| {
        for wanted in ["Own|Own a) aa)", "Own|Own I/ II/", "hebrew|hebrew \u{5d0}|. \u{5d1}|.", "Ab|Ab 1. 2.", "lower-alpha| a. b.", "\"a-b\"| * a-b"] {
            app.key_event(crate::scripting::KeyboardInput { down: true, key: "a".into(), code: "KeyA".into(), key_code: 65, ..Default::default() });
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                app.poll_native_page();
                let Some(frame) = app.native_page_frame() else { std::thread::sleep(std::time::Duration::from_millis(1)); continue };
                let mut runs: Vec<_> = frame.viewport.runs.iter().filter(|run| run.text != "x").map(|run| (run.y, run.x, run.text.clone())).collect();
                runs.sort();
                let found = format!("{} {}", frame.title, runs.into_iter().map(|run| run.2).collect::<Vec<_>>().join(" ").replace(" .", "|."));
                if found == wanted { break; }
                assert!(std::time::Instant::now() < end, "{found} / {wanted}");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    });
}

/// A marker shows its picture as soon as it is there, and loads another one
/// when a script changes it. Without one the text comes back.
#[test]
fn the_picture_of_a_marker_loads() {
    let markup = format!("<style>body{{margin:0}}ul{{margin:0;padding:0 0 0 60px}}li{{line-height:20px;height:20px;list-style-image:{}}}.b{{list-style:{} inside}}.c{{list-style:'@'}}</style><ul><li id=p>x</li></ul>", drawing(20, 10, "red", ""), drawing(20, 10, "blue", ""));
    window(&markup, "document.addEventListener('keydown',function(e){by('p').className=e.key;document.title=e.key;});", |app| {
        // A space of the text stands between the picture and the item.
        shows(app, &[(40, 10), (60, 10)], &[0xff0000, 0xffffff]);
        let press = |app: &mut App, key: &str| { app.key_event(crate::scripting::KeyboardInput { down: true, key: key.into(), code: key.into(), key_code: 66, ..Default::default() }); };
        press(app, "b");
        shows(app, &[(40, 10), (62, 10)], &[0xffffff, 0x0000ff]);
        press(app, "c");
        until(app, "the text", |app| app.native_page_frame().is_some_and(|frame| frame.viewport.runs.iter().any(|run| run.text == "@")));
        shows(app, &[(62, 10)], &[0xffffff]);
        press(app, "a");
        shows(app, &[(40, 10)], &[0xff0000]);
    });
}

/// A marker is painted like the same text in its place, clipped and moved with
/// its item.
#[test]
fn a_marker_is_drawn_like_a_text() {
    for (style, around) in [("color:red;font-weight:bold", ""), ("font-size:30px", ""), ("", "position:relative;z-index:1;opacity:.5"), ("color:blue", "transform:translate(20px,10px)"), ("color:blue", "overflow:hidden;height:12px"), ("text-shadow:2px 2px 3px red;text-emphasis:dot", "")] {
        let host = format!("#h{{margin:20px 0 0 80px;width:200px;{around}}}#p{{line-height:40px;height:40px}}");
        let own = app(&format!("{host}#p{{display:list-item;list-style:'mark' inside}}#p::marker{{{style}}}"), "<div id=h><div id=p>some text</div></div>");
        let like = app(&format!("{host}b{{font-weight:normal;{style}}}"), "<div id=h><div id=p><b>mark</b>some text</div></div>");
        assert!(own.draw().pixels == like.draw().pixels, "{style} {around}");
    }
}

/// The numbers of siblings follow every change of the list, in sizes, boxes,
/// drawings and what scripts read.
#[test]
fn numbers_of_siblings_follow_the_changes_of_scripts() {
    let sheet = "li{display:block;height:10px;width:calc(sibling-index() * 10px + sibling-count() * 1px);position:relative;opacity:calc(sibling-index() / 6);z-index:sibling-index()}li::before{content:'';display:block;height:5px;width:calc(1px * sibling-index())}rect{width:calc(5px * sibling-index())}";
    window(&format!("<style>{sheet}</style><ul id=list><li><li><li></ul><svg width=100 height=20><rect height=5></rect><rect id=box height=5></rect></svg>"), r#"
        document.addEventListener('mousedown', function () { try { run(); } catch (e) { document.title = 'error ' + e; } });
        function run() {
        var list = by('list'), all = function () { var out = []; for (var i = 0; i < list.children.length; i++) out.push(list.children[i].offsetWidth); return out.join(); };
        var said = [all()];
        list.insertBefore(document.createElement('li'), list.firstChild); said.push(all());
        list.children[1].remove(); said.push(all());
        list.append(list.firstChild); list.append('text'); said.push(all());
        list.children[0].style.display = 'none'; said.push(all());
        said.push(getComputedStyle(list.children[2]).zIndex, getComputedStyle(list.children[2]).opacity);
        list.children[1].style.width = '7px'; list.children[1].style.width = 'calc(sibling-index() * 20px)'; said.push(list.children[1].offsetWidth);
        list.children[1].style.zIndex = 'sibling-index(2)'; said.push(list.children[1].style.zIndex || 'none');
        list.children[1].style.width = 'sibling-index()'; said.push(list.children[1].offsetWidth);
        said.push(CSS.supports('z-index', 'sibling-index()'), CSS.supports('z-index', 'sibling-index(2)'), CSS.supports('width', 'sibling-count()'));
        said.push(by('box').getBBox().width); document.querySelector('rect').remove(); said.push(by('box').getBBox().width);
        document.title = said.join(' ');
        }
    "#, |app| {
        press(app, 5, 5);
        logged(app, "13,23,33 14,24,34,44 13,23,33 13,23,33 0,23,33 3 0.5 40 none 40 true false false 10 5");
    });
}
