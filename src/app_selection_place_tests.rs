//! Selected text after its page was laid out again, in a window that lays out
//! its page itself and in one whose page has its own process.
use super::tests::{until, window};
use crate::app::page_presentation::shown_page::texts;
use crate::app::*;

fn app(markup: &str) -> App {
    let mut app = App::new();
    app.resize(600, 420);
    app.raw = format!("<!DOCTYPE html><style>body{{margin:8px;font:16px/20px serif}}p{{margin:0 0 10px}}</style><body>{markup}");
    app.document = html::parse(&app.raw);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The edge before or behind the first place that shows these words.
fn edge(app: &App, words: &str, behind: bool) -> TextPoint {
    let (run, text) = texts(app.input_viewport().unwrap()).find(|(_, run)| run.text().contains(words)).unwrap_or_else(|| panic!("no {words}"));
    let start = text.text()[..text.text().find(words).unwrap()].chars().count();
    TextPoint { run, offset: start + if behind { words.chars().count() } else { 0 } }
}
fn select(app: &mut App, first: &str, last: &str) { app.selection = Some(Selection { start: edge(app, first, false), end: edge(app, last, true) }); }
fn words(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

#[test]
fn zoom_and_window_sizes_keep_what_is_selected() {
    let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu";
    for (markup, first, last, all) in [
        (format!("<p>{text}<p>{text}"), "gamma", "kappa", "gamma delta epsilon zeta eta theta iota kappa"),
        ("<p>alpha <b>be</b>ta gam<i>ma</i> delta<p>end".into(), "be", "ma", "beta gamma"),
        ("<pre>one  two\n\tthree\nfour</pre>".into(), "two", "four", "two three four"),
        ("<p>one<p>two<ul><li>three<li>four</ul>".into(), "two", "four", "two three four"),
        ("<p>extra\u{ad}ordi\u{ad}nary words".into(), "ordi", "words", "ordi\u{ad}nary words"),
    ] {
        let mut app = app(&markup);
        select(&mut app, first, last);
        assert!(words(&app.selected_text()).ends_with(all.split(' ').next_back().unwrap()));
        let before = words(&app.selected_text()).replace("\u{2022} ", "");
        assert_eq!(before, all);
        for zoom in [2.0, 3.0, 0.5, 1.0] {
            app.set_zoom(zoom);
            assert_eq!(words(&app.selected_text()).replace("\u{2022} ", ""), all, "{zoom}");
        }
        for width in [120, 300, 900, 600] {
            app.resize(width, 420);
            assert_eq!(words(&app.selected_text()).replace("\u{2022} ", ""), all, "{width}");
        }
    }
}

#[test]
fn a_selection_that_was_made_backwards_keeps_its_ends() {
    let mut app = app("<p>alpha beta gamma delta");
    app.selection = Some(Selection { start: edge(&app, "gamma", true), end: edge(&app, "beta", false) });
    app.set_zoom(3.0);
    let selection = app.selection.unwrap();
    assert!(selection.start > selection.end);
    assert_eq!(words(&app.selected_text()), "beta gamma");
}

#[test]
fn random_ends_select_the_same_words_at_every_width() {
    let mut state = 5u32;
    let mut dice = |most: usize| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) as usize % most };
    for round in 0..60 {
        let mut body = String::new();
        for _ in 0..12 {
            body += ["<p>", " ", "<b>", "</b>", "<i> ", "</i>", "<br>", "&nbsp;"][dice(8)];
            for _ in 0..1 + dice(5) { body += ["a", "word", "longer", "\u{e9}t\u{e9}", "\u{6f22}\u{5b57}", "x-y"][dice(6)]; body += [" ", "  ", ""][dice(3)]; }
        }
        let style = ["", "white-space:pre-wrap", "text-transform:uppercase", "word-break:break-all", "direction:rtl"][dice(5)];
        let mut app = app(&format!("<div style='{style}'>{body}</div>"));
        let mut point = |app: &App| { let run = dice(app.page.runs.len()); TextPoint { run, offset: dice(app.page.runs[run].text.chars().count() + 1) } };
        app.selection = Some(Selection { start: point(&app), end: point(&app) });
        let solid = |app: &App| app.selected_text().split_whitespace().collect::<String>();
        let before = solid(&app);
        for width in [90, 250, 600] {
            app.resize(width, 420);
            assert_eq!(solid(&app), before, "{round} at {width}: {style} {body}");
        }
    }
}

#[test]
fn another_view_or_document_starts_without_a_selection() {
    let mut app = app("<p>alpha beta");
    select(&mut app, "alpha", "alpha");
    app.script_epoch += 1;
    app.reflow();
    assert!(app.selection.is_none());
    select(&mut app, "alpha", "alpha");
    app.toggle_view(View::Source);
    assert!(app.selection.is_none());
}

#[test]
fn changes_by_scripts_move_the_selection_with_its_text() {
    window("<div id=top>top</div><p id=one>alpha beta gamma</p><p id=two>delta</p>", "
        window.step=0;
        document.addEventListener('click',function(){window.step++;
            if(step===1)by('top').textContent='many new words stand here now and need more lines than before in a narrow window';
            if(step===2){by('one').style.fontSize='40px';by('one').style.letterSpacing='3px'}
            if(step===3)by('top').remove();
            if(step===4)by('one').firstChild.data='other words';
            if(step===5)by('two').remove();
            document.title='step'+step;});", |app| {
        select(app, "beta", "delta");
        let places = app.selected_places();
        let click = |app: &mut App, step: usize, expected: &str| {
            // Only the script matters here, and not what a click selects.
            let selection = app.selection;
            let bottom = app.content_bottom() - 5;
            app.pointer_down(380, bottom, false);
            app.pointer_up(380, bottom);
            app.selection = selection;
            until(app, "a step", |app| app.native_input_frame().is_some_and(|frame| frame.title == format!("step{step}")));
            assert_eq!(words(&app.selected_text()), expected, "step {step}");
        };
        for step in 1..4 { click(app, step, "beta gamma delta"); assert_eq!(app.selected_places(), places, "step {step}"); }
        // The start goes to the start of a text that is new, like that of a range.
        click(app, 4, "other words delta");
        click(app, 5, "");
        assert!(app.selection.is_none());
    });
}

#[test]
fn the_page_paints_the_selection_where_the_window_has_it() {
    window("<p id=one>alpha beta gamma</p>", "", |app| {
        select(app, "beta", "beta");
        for zoom in [2.0, 1.5, 1.0] {
            app.set_zoom(zoom);
            until(app, "a frame", |app| app.native_page_frame().is_some() && app.pending_input_revision().is_none());
            assert_eq!(app.selected_text(), "beta", "{zoom}");
            let Some(Selection { start, end }) = app.selection else { panic!() };
            let run = app.input_viewport().unwrap().text(start.run).unwrap();
            let (left, width) = run.part(start.offset, end.offset);
            let (x, y) = (left + width / 2, app.content_top() + run.y());
            let canvas = app.draw();
            let marked = |x: i32| canvas.pixels[((y + 1) * app.width + x) as usize] & 0xffffff != 0xffffff;
            assert!(marked(x) && !marked(left - 3) && !marked(left + width + 3), "{zoom}: {left} {width} {:?}", (left - 5..left + width + 6).map(|x| format!("{:x}", canvas.pixels[((y + 1) * app.width + x) as usize] & 0xffffff)).collect::<Vec<_>>());
        }
    });
}
