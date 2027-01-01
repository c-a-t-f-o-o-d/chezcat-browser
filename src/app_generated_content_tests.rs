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

/// Text from style sheets can be found and copied like that of the document.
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
