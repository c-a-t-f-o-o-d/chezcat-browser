//! Timings of the page pipeline on original documents. Built only with
//! `--cfg chezcat_probes`; `tools/measure_baseline.py` runs them optimized.
use super::*;
use std::time::Instant;

const REPEATS: usize = 5;
const STYLE: &str = "body{margin:0;font:14px sans-serif}.row{padding:2px 4px;border-bottom:1px solid #ccc}.row span{color:#246}\
    .alt{background:#eef}.row.alt span{font-weight:bold}div>span{margin-left:4px}#none{display:none}p,li{margin:4px}";

/// One row is two elements and one text.
fn rows(elements: usize, extra_style: &str) -> String {
    let mut page = format!("<!doctype html><title>Rows</title><style>{STYLE}{extra_style}</style><body>");
    for row in 0..elements / 2 {
        page.push_str(&format!("<div class=row><span>Row {row} text</span></div>"));
    }
    page
}

fn median(name: &str, mut run: impl FnMut() -> f64) {
    let mut times: Vec<f64> = (0..REPEATS).map(|_| run()).collect();
    times.sort_by(f64::total_cmp);
    println!("MEASURE {name} {:.3} {:.3} {:.3} ms", times[REPEATS / 2], times[0], times[REPEATS - 1]);
}

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

fn load(source: &str) -> Document {
    crate::html::parse_loaded_document(source, &|| Ok(())).unwrap()
}

#[test]
fn parse_two_mebibytes() {
    let mut source = rows(200_000, "");
    source.truncate(2 * 1024 * 1024);
    assert_eq!(source.len(), 2 * 1024 * 1024);
    let doc = load(&source);
    println!("FACT parse_2mib nodes {}", doc.nodes.len());
    median("parse_2mib", || { let start = Instant::now(); std::hint::black_box(load(&source)); milliseconds(start) });
}

fn style_and_layout(elements: usize) {
    let mut doc = load(&rows(elements, ""));
    let fonts = Book::system();
    let (sheets, sizes) = (HashMap::new(), HashMap::new());
    let mut cache = None;
    let mut alt = false;
    for (phase, change) in [("first", false), ("class_change", true)] {
        let (mut cascades, mut layouts) = (Vec::new(), Vec::new());
        let mut reached = None;
        let mut painted = 0;
        for _ in 0..REPEATS {
            if change {
                alt = !alt;
                let row = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { attrs, .. } if attrs.iter().any(|attr| attr.name.qualified.as_str() == "class"))).unwrap();
                let NodeKind::Element { attrs, .. } = &mut doc.nodes[row].kind else { unreachable!() };
                let class = attrs.iter().position(|attr| attr.name.qualified.as_str() == "class").unwrap();
                attrs[class] = crate::html::Attribute::unqualified("class".into(), if alt { "row alt" } else { "row" }.into());
            }
            let start = Instant::now();
            let prepared = prepare_viewport_cascade(&doc, 1_000, 700, 1.0, &sheets, None, None, if change { cache.as_ref() } else { None }).unwrap();
            cascades.push(milliseconds(start));
            let start = Instant::now();
            let page = build_cascaded_viewport(prepared, &sizes, &fonts).unwrap();
            layouts.push(milliseconds(start));
            reached = page.reached_limit.get();
            // A row has several runs, one for each word.
            painted = page.runs.iter().map(|run| run.node).collect::<std::collections::HashSet<_>>().len();
            cache = page.stylesheet_cache;
        }
        for (step, times) in [("cascade", cascades), ("layout", layouts)] {
            let mut times = times.into_iter();
            median(&format!("{step}_{elements}_{phase}"), || times.next().unwrap());
        }
        println!("FACT elements_{elements}_{phase} rows drawn {painted} of {}, limit {reached:?}", elements / 2);
    }
}

#[test]
fn style_and_layout_30000() { style_and_layout(30_000); }

#[test]
fn style_and_layout_100000() { style_and_layout(100_000); }

/// The attribute has no effect, but it keeps equal elements from sharing a style.
fn distinct(elements: usize, extra_style: &str) -> String {
    let mut page = format!("<!doctype html><title>Cards</title><style>{extra_style}</style><body>");
    for card in 0..elements / 3 {
        page.push_str(&format!("<div class=card align=x><p class=name align=x>Card {card}</p><p class=note align=x>text</p></div>"));
    }
    page
}

fn cascade_time(name: &str, page: &str) {
    let doc = load(page);
    let sheets = HashMap::new();
    median(name, || {
        let start = Instant::now();
        std::hint::black_box(prepare_viewport_cascade(&doc, 1_000, 700, 1.0, &sheets, None, None, None).unwrap());
        milliseconds(start)
    });
}

#[test]
fn style_of_distinct_elements() {
    cascade_time("cascade_distinct_30000", &distinct(30_000, "body{margin:0;font:14px/1.4 sans-serif;color:#222}\
        .card{display:flex;flex-direction:column;box-sizing:border-box;width:240px;margin:0 8px 8px 0;padding:12px 16px;border:1px solid #ddd;\
        border-radius:6px;background:#fff;box-shadow:0 1px 2px #0002;transition:box-shadow .2s;cursor:pointer;overflow:hidden;position:relative}\
        .name{margin:0;font-size:16px;font-weight:600;line-height:20px;color:#124;text-decoration:none;white-space:nowrap;text-overflow:ellipsis}\
        .note{margin:4px 0 0;color:#667;font-size:12px;text-align:left;max-width:100%;min-width:0;flex:1;opacity:.9;z-index:1}"));
}

#[test]
fn style_of_single_declarations() {
    cascade_time("declaration_none", &distinct(30_000, "p{}"));
    for declaration in ["cursor:pointer", "--own:1px", "color:#124", "background:#fff", "background-color:#fff", "display:flex", "width:240px",
        "margin:0 8px", "margin-left:8px", "padding:4px", "border:1px solid #ddd", "border-bottom:1px solid #ddd", "border-radius:6px",
        "font-size:16px", "font-family:Arial,sans-serif", "font-weight:600", "font:14px sans-serif", "line-height:20px", "text-align:left",
        "white-space:nowrap", "text-decoration:none", "opacity:.9", "z-index:1", "overflow:hidden", "position:relative", "top:4px", "flex:1",
        "align-items:center", "justify-content:center", "gap:8px", "visibility:visible", "letter-spacing:1px", "transform:none", "object-fit:cover"] {
        cascade_time(&format!("declaration_{}", declaration.replace(' ', "_")), &distinct(30_000, &format!(".card,.name,.note{{{declaration}}}")));
    }
}

fn paint_and_pointer(elements: usize) {
    let path = std::env::temp_dir().join(format!("chezcat-baseline-{}-{elements}.html", std::process::id()));
    std::fs::write(&path, rows(elements, ".row:hover{background:#fed}")).unwrap();
    let mut app = crate::app::App::new();
    app.use_system_fonts();
    app.resize(1_000, 700);
    app.open(&path);
    app.wait_for_load();
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed, "{}", app.status);
    median(&format!("paint_{elements}"), || { let start = Instant::now(); std::hint::black_box(app.draw()); milliseconds(start) });
    // Alternate between two neighbouring rows, so that every move changes the row.
    let mut lower = false;
    app.pointer_move(200, 300, false);
    median(&format!("pointer_move_{elements}"), || {
        lower = !lower;
        let start = Instant::now();
        assert!(app.pointer_move(200, if lower { 330 } else { 300 }, false));
        milliseconds(start)
    });
}

#[test]
fn paint_and_pointer_30000() { paint_and_pointer(30_000); }

#[test]
fn paint_and_pointer_100000() { paint_and_pointer(100_000); }
