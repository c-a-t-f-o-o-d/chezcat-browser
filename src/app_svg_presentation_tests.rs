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
    assert_eq!(at(&open(".group{clip-path:circle(3lh);filter:blur(1px)}", shapes), 30, 10), 0xff0000ff);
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

#[path = "image_svg_length_cases.rs"]
mod length_cases;

#[test]
fn svg_presentation_page_drawings_read_lengths_like_image_files() {
    let mut wrong = Vec::new();
    for (body, points) in length_cases::LENGTHS {
        let app = open("", &format!("<svg id=icon width=40 height=20 style='font-size:10px'>{body}</svg>"));
        let Some(image) = app.images.get(&node(&app, "icon")) else {
            wrong.push(format!("refused: {body}\n      {}", app.status));
            continue;
        };
        for &(x, y, color) in points.iter() {
            let found = image.pixels[y * image.width + x];
            if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[path = "image_svg_clip_cases.rs"]
mod clip_cases;

#[test]
fn svg_presentation_page_drawings_clip_and_mask_like_image_files() {
    let mut wrong = Vec::new();
    for (body, points) in clip_cases::all() {
        let app = open("", &format!("<svg id=icon width=40 height=20 style='font-size:10px'>{body}</svg>"));
        let Some(image) = app.images.get(&node(&app, "icon")) else {
            wrong.push(format!("refused: {body}\n      {}", app.status));
            continue;
        };
        for &(x, y, color) in points {
            let found = image.pixels[y * image.width + x];
            if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn svg_presentation_page_clip_paths_can_be_long_and_keep_their_case() {
    let body = "<svg id=icon width=40 height=20><rect class=a width=40 height=20 fill='#f00'/></svg>";
    // Small teeth at the top, and then an edge at 30.
    let teeth = (0..1_000).map(|at| format!("L{} {}", f64::from(at) * 0.03, at % 2)).collect::<String>();
    for start in ["", "evenodd,"] {
        let app = open(&format!(".a{{clip-path:PATH({start}'M0 0{teeth}L30 0V20H0Z')}}"), body);
        assert_eq!([10, 28, 32].map(|x| at(&app, x, 10)), [RED, RED, 0]);
    }
    // Two shapes with absolute commands.
    let app = open(".a{clip-path:path('M0 0H10V20H0ZM20 0H30V20H20Z')}", body);
    assert_eq!([5, 15, 25, 35].map(|x| at(&app, x, 10)), [RED, 0, RED, 0]);
}

#[test]
fn svg_presentation_window_units_follow_the_window_of_the_page() {
    let edge = |app: &App| (0..40).take_while(|&x| at(app, x, 10) == RED).count();
    let check = |css: &str, body: &str, share: f64| {
        let mut app = open(css, &format!("<svg id=icon width=40 height=20>{body}</svg>"));
        for width in [400, 300] {
            app.resize(width, 300);
            app.reflow();
            assert_eq!(edge(&app), (f64::from(width) * share).round() as usize, "{width}: {css} {body}");
        }
    };
    check("", "<rect width='5vw' height='20' fill='red'/>", 0.05);
    let app = open("", "<svg id=icon width=40 height=20><rect id=bar width='5vw' height='20'/></svg>");
    let hit = |x| app.page.element_node_at(x, 10).and_then(|node| app.document.attr(node, "id"));
    assert_eq!([hit(19), hit(21)], [Some("bar"), Some("icon")]);
    check("rect{width:calc(5vw + 0px)}", "<rect height='20' fill='red'/>", 0.05);
    check("path{stroke-dasharray:5vw 99}", "<path d='M0 10H40' stroke='red' stroke-width='20'/>", 0.05);
    check("", "<path d='M0 10H40' stroke='red' stroke-width='20' stroke-dasharray='5vw 99'/>", 0.05);
    check("body{stroke-dasharray:5vw 99}", "<path d='M0 10H40' stroke='red' stroke-width='20'/>", 0.05);
}

#[test]
fn svg_presentation_only_window_units_depend_on_the_window() {
    let values = |body: &str, width: i32| {
        let mut app = open("path{stroke-width:3px}", &format!("<svg id=icon width=40 height=20>{body}</svg>"));
        app.resize(width, 300);
        app.reflow();
        super::inline_svg::drawn_values(&app.document, &app.page.computed_properties, node(&app, "icon"))
    };
    let plain = "<path d='M0 10v5' stroke='red'/><rect width='2em' height='calc(50% - 1px)'/>";
    assert_eq!(values(plain, 400), values(plain, 300));
    let sized = "<path d='M0 10v5' stroke='red' stroke-dashoffset='1vw'/>";
    assert_ne!(values(sized, 400), values(sized, 300));
}

#[test]
fn svg_presentation_paths_of_a_style_sheet_can_be_long() {
    // One pixel column for each step, written many times over.
    let steps: String = (0..20).map(|x| format!("M{x} 0H{}V20H{x}Z", x + 1)).collect::<String>().repeat(20);
    assert!(steps.len() > 4096);
    let app = open(&format!("path{{d:path('{steps}')}}"), "<svg id=icon width=40 height=20><path fill='red'/></svg>");
    assert_eq!([5, 19, 20].map(|x| at(&app, x, 10) == RED), [true, true, false]);
}

#[test]
fn svg_presentation_paths_of_a_style_sheet_are_hit() {
    let app = open("path{d:path('M20 0H40V20H20Z')}", "<svg id=icon width=40 height=20><path id=tip d='M0 0H15V20H0Z' fill='red'/></svg>");
    let hit = |x| app.page.element_node_at(x, 10).and_then(|node| app.document.attr(node, "id"));
    assert_eq!([hit(5), hit(30)], [Some("icon"), Some("tip")]);
}
