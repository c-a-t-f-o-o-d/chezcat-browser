//! Page stylesheet rules for SVG presentation through the real App cascade.
use super::*;

fn open(css: &str, body: &str) -> App {
    let mut app = App::new();
    app.resize(400, 300);
    app.document = crate::html::parse(&format!("<html><head><style>html,body{{margin:0;background:#fff}}{css}</style></head><body>{body}</body></html>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn node(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(name)).unwrap()
}
fn at(app: &App, x: usize, y: usize) -> u32 {
    let image = app.images.get(&node(app, "icon")).unwrap_or_else(|| panic!("{}", app.status));
    image.pixels[y * image.width + x]
}
const RED: u32 = 0xffff0000;
const LINE: &str = "<svg id=icon width=40 height=20><g><path id=line d='M0 10H40' stroke='#ff0000' stroke-width='2'/></g></svg>";

#[test]
fn svg_presentation_page_rules_style_strokes_with_cascade_priority() {
    let covered = |css: &str, body: &str| at(&open(css, body), 20, 5) == RED;
    assert!(!covered("", LINE));
    assert!(covered("path{stroke-width:12}", LINE), "rules override attributes");
    assert!(covered("path{stroke-width:12px}#line{stroke-width:bogus}", LINE), "invalid rules fall back");
    assert!(covered("body{--w:12}#line{stroke-width:var(--w)}", LINE));
    assert!(!covered("#line{stroke-width:12;stroke-width:var(--missing)}", LINE), "invalid variables become unset");
    let inline = LINE.replace("stroke-width='2'", "style='stroke-width:4'");
    assert!(!covered("path{stroke-width:12}", &inline), "inline style wins");
    assert!(covered("path{stroke-width:12!important}", &inline));
}

#[test]
fn svg_presentation_page_rules_inherit_through_html_svg_and_use() {
    let plain = LINE.replace(" stroke-width='2'", "");
    for css in ["body{stroke-width:12}", "svg{stroke-width:12}", "g{stroke-width:12}", "body{stroke-width:4}g{stroke-width:12}path{fill:none}"] {
        assert_eq!(at(&open(css, &plain), 20, 5), RED, "{css}");
    }
    // An attribute on the SVG root is closer than an HTML ancestor.
    let root = plain.replace("height=20", "height=20 stroke-width=2");
    assert_eq!(at(&open("body{stroke-width:12}g{fill:none}", &root), 20, 5), 0);
    let used = "<svg style='display:none'><symbol id=s><path d='M0 10H40'/></symbol></svg><svg id=icon width=40 height=20><use class=host href='#s'/></svg>";
    let app = open(".host{stroke:#ff0000;stroke-width:12;stroke-dasharray:10 10}", used);
    assert_eq!([at(&app, 5, 5), at(&app, 15, 5), at(&app, 25, 5)], [RED, 0, RED]);
}

#[test]
fn svg_presentation_page_rules_cover_groups_stops_and_visibility() {
    let shapes = "<svg id=icon width=40 height=20><defs><linearGradient id=ramp><stop class=stop stop-color='#0000ff'/></linearGradient>\
        <clipPath id=half><rect width=20 height=20 /></clipPath></defs>\
        <g class=group><rect class=a width=40 height=20 fill='url(#ramp)'/></g></svg>";
    assert_eq!(at(&open(".stop{stop-color:#ff0000}", shapes), 30, 10), RED);
    assert_eq!(at(&open(".group{opacity:.5}", shapes), 30, 10), 0x800000ff);
    assert_eq!(at(&open(".group{display:none}", shapes), 30, 10), 0);
    assert_eq!(at(&open(".group{visibility:hidden}", shapes), 30, 10), 0);
    assert_eq!(at(&open(".group{visibility:hidden}.a{visibility:visible}", shapes), 30, 10), 0xff0000ff);
    let app = open(".group{clip-path:url(#half)}", shapes);
    assert_eq!((at(&app, 10, 10), at(&app, 30, 10)), (0xff0000ff, 0));
    // An unsupported page effect leaves the icon painted.
    assert_eq!(at(&open(".group{clip-path:circle(3px);filter:blur(1px)}", shapes), 30, 10), 0xff0000ff);
}

#[test]
fn svg_presentation_outer_opacity_applies_once() {
    for (css, attrs) in [("svg{opacity:.5}", ""), ("", "style='opacity:.5'"), ("svg{opacity:.5}", "opacity='.2'"), ("", "opacity='.5'")] {
        let mut app = open(css, &format!("<svg id=icon {attrs} width=40 height=20><rect width=40 height=20 fill='#000000'/></svg>"));
        let y = (app.content_top() + 10) as usize;
        let canvas = app.draw();
        let level = canvas.pixels[y * canvas.width + 20] & 255;
        assert!((126..=129).contains(&level), "{css} {attrs}: {level}");
    }
}

#[test]
fn svg_presentation_rule_changes_repaint_the_ring() {
    let mut app = open("#line{stroke-dasharray:20 20}.done #line{stroke-dashoffset:20}", LINE);
    assert_eq!((at(&app, 10, 10), at(&app, 30, 10)), (RED, 0));
    let icon = node(&app, "icon");
    let crate::html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[icon].kind else { panic!() };
    let class = crate::html::Attribute::unqualified("class".into(), "done".into());
    attrs.push(class);
    app.reflow();
    assert_eq!((at(&app, 10, 10), at(&app, 30, 10)), (0, RED), "{}", app.status);
}

#[test]
fn svg_presentation_local_paint_fallbacks_pass_inline_admission() {
    for (paint, expected) in [("url(#none) #ff0000", RED), ("url(#none) none", 0), ("url(#none)", 0)] {
        let app = open("", &format!("<svg id=icon width=40 height=20><rect width=40 height=20 fill='{paint}'/></svg>"));
        assert_eq!(at(&app, 20, 10), expected, "{paint}");
    }
    let app = open("", "<svg id=icon width=40 height=20><rect width=40 height=20 fill='url(#none) url(https://unrequested.invalid/p)'/></svg>");
    // Two references are no paint value, so the initial fill remains.
    assert_eq!(at(&app, 20, 10), 0xff000000);
}

#[path = "image_svg_paint_recovery_cases.rs"]
mod cases;

#[test]
fn svg_presentation_page_drawings_recover_like_image_files() {
    let mut wrong = Vec::new();
    for (body, points) in [cases::PAINT_VALUES, cases::PAINTING_PROPERTIES, cases::SHAPES_AND_LENGTHS, cases::GRADIENTS, cases::PATTERNS_MARKERS_AND_CLIPS, cases::STYLE_SHEETS].concat() {
        let app = open("", &format!("<svg id=icon width=40 height=20>{body}<rect x='30' width='10' height='20' fill='#0f0'/></svg>"));
        let Some(image) = app.images.get(&node(&app, "icon")) else {
            wrong.push(format!("refused: {body}\n      {}", app.status));
            continue;
        };
        for &(x, y, color) in points.iter().chain(&[(35, 10, 0xff00ff00)]) {
            let found = image.pixels[y * image.width + x];
            if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
