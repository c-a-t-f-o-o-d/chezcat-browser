//! Inline SVG content as pages use it, through the real App cascade.
use super::*;

fn open(css: &str, body: &str) -> App {
    let mut app = App::new();
    app.resize(400, 300);
    app.document = crate::html::parse(&format!("<html><head><style>html,body{{margin:0;background:#fff}}{css}</style></head><body>{body}</body></html>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn image<'a>(app: &'a App) -> &'a Bitmap {
    let node = (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some("icon")).unwrap();
    app.images.get(&node).unwrap_or_else(|| panic!("{}", app.status))
}
fn at(app: &App, x: usize, y: usize) -> u32 {
    let image = image(app);
    image.pixels[y * image.width + x]
}
fn icon(content: &str) -> String {
    format!("<svg id=icon width=40 height=20>{content}</svg>")
}
/// The columns and rows that hold any paint, as left, top, right and bottom.
fn ink(app: &App) -> Option<[usize; 4]> {
    let image = image(app);
    image.pixels.iter().enumerate().filter(|(_, pixel)| **pixel >> 24 > 0).map(|(at, _)| (at % image.width, at / image.width))
        .fold(None, |found, (x, y)| {
            let [l, t, r, b] = found.unwrap_or([x, y, x, y]);
            Some([l.min(x), t.min(y), r.max(x), b.max(y)])
        })
}
const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;

#[test]
fn svg_content_that_never_renders_leaves_the_rest_painted() {
    for extra in [
        "<rect onclick='run()' data-id=1 aria-hidden=true tabindex=0 role=img unknown=1 class=x width=1 height=1 />",
        "<unknown><rect width=40 height=20 /></unknown>",
        "<metadata><rdf:RDF xmlns:rdf='urn:r'><cc:Work rdf:about=''>text</cc:Work></rdf:RDF></metadata>",
        "<desc>Some words</desc><title>Name</title>",
        "<sodipodi:namedview pagecolor='#ffffff' inkscape:zoom='1'></sodipodi:namedview>",
        "<script>var a = 1 < 2;</script><g>loose words</g>",
        "<animate attributeName=x from=0 to=9 dur=1s />",
        "<image href='https://unrequested.invalid/a.png' width=40 height=20 />",
        "<use href='https://unrequested.invalid/a.svg#b'/>",
        "<rect width=40 height=20 fill='url(https://unrequested.invalid/a.svg#b) none'/>",
        "<g transform='translate(100)' @click='go' :class='a' x-on:click='b'><rect width=9 height=9 /></g>",
    ] {
        let app = open("", &icon(&format!("{extra}<rect x=20 width=20 height=20 fill='#ff0000'/>")));
        assert_eq!(at(&app, 30, 10), RED, "{extra}");
        assert_eq!(at(&app, 10, 10), 0, "{extra}");
        assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
    }
}

#[test]
fn svg_content_text_uses_page_fonts_and_rules() {
    let label = "<svg id=icon width=200 height=60><text class=label x=100 y=40 fill='#ff0000'>Hill</text></svg>";
    let plain = open("", label);
    let first = ink(&plain).expect("text paints");
    assert!(first[0] >= 99 && first[2] < 140 && first[1] >= 20 && first[3] <= 45, "{first:?}");
    assert!(image(&plain).pixels.iter().all(|pixel| pixel >> 24 == 0 || pixel & 0xffffff == 0xff0000));
    let width = |area: [usize; 4]| area[2] - area[0];
    // The page supplies the size, either on the element or by inheritance.
    for css in ["body{font-size:32px}", ".label{font-size:32px}", "svg{font:32px serif}", ".label{font-size:2em}"] {
        let large = ink(&open(css, label)).unwrap();
        assert!(width(large) > width(first) * 3 / 2, "{css} {large:?}");
    }
    for (css, shift) in [(".label{text-anchor:end}", 2), ("body{text-anchor:middle}", 1), ("svg{direction:rtl}", 2)] {
        let moved = ink(&open(css, label)).unwrap();
        let expected = first[0] as i32 - shift * width(first) as i32 / 2;
        assert!((moved[0] as i32 - expected).abs() <= 3, "{css} {moved:?} {first:?}");
    }
    let spaced = ink(&open("body{letter-spacing:10px}", label)).unwrap();
    assert!((28..=32).contains(&(width(spaced) - width(first))), "{spaced:?}");
    // A heading passes on its weight, and the element's own rule wins.
    let ink_count = |app: &App| image(app).pixels.iter().map(|pixel| (pixel >> 24) as usize).sum::<usize>();
    let bold = open("", &format!("<h1 style='font-size:16px'>{label}</h1>"));
    assert!(ink_count(&bold) > ink_count(&plain));
    let normal = open(".label{font-weight:400}", &format!("<h1 style='font-size:16px'>{label}</h1>"));
    assert_eq!(ink_count(&normal), ink_count(&plain));
}

#[test]
fn svg_content_spans_and_links_paint_their_text() {
    let body = "<svg id=icon width=200 height=60><a href='#elsewhere'><text y=40 font-size=20>A<tspan class=b x=100>B</tspan><!-- note -->\
        <unknown>C</unknown></text></a></svg>";
    let app = open(".b{fill:#ff0000}", body);
    let image = image(&app);
    let red = |x: usize| (0..60).any(|y| image.pixels[y * 200 + x] == RED);
    let dark = |x: usize| (0..60).any(|y| image.pixels[y * 200 + x] == 0xff000000);
    assert!((0..20).any(dark) && !(0..90).any(red));
    assert!((100..120).any(red) && !(90..200).any(dark));
}

#[test]
fn svg_content_filters_come_from_markup_and_page_rules() {
    let shapes = "<filter id=shift><feOffset dx=20 dy=0 /></filter><filter id=flood><feFlood class=flood /></filter>\
        <rect class=box width=20 height=20 fill='#ff0000'/>";
    let marked = open("", &icon(&shapes.replace("class=box", "filter='url(#shift)'")));
    // The region reaches ten percent past the box.
    assert_eq!((at(&marked, 10, 10), at(&marked, 21, 10)), (0, RED));
    let ruled = open(".box{filter:url(#flood)}.flood{flood-color:#0000ff}", &icon(shapes));
    assert_eq!(at(&ruled, 10, 10), BLUE);
    let turned = open(".box{filter:hue-rotate(0deg) opacity(.5)}", &icon(shapes));
    assert_eq!(at(&turned, 10, 10) >> 24, 128);
    // A filter from another island, and a missing one that has no effect.
    let island = format!("<svg width=0 height=0>{shapes}</svg>{}", icon("<rect class=other width=20 height=20 fill='#ff0000'/>"));
    assert_eq!(at(&open(".other{filter:url(#flood)}.flood{flood-color:#0000ff}", &island), 10, 10), BLUE);
    assert_eq!(at(&open(".other{filter:url(#missing)}", &island), 10, 10), RED);
}

#[test]
fn svg_content_root_filter_lengths_are_page_pixels() {
    let body = "<svg id=icon width=40 height=20 viewBox='0 0 400 200'><rect width=100 height=200 fill='#ff0000'/></svg>";
    let app = open("svg{filter:drop-shadow(20px 0 0 #0000ff)}", body);
    assert_eq!([5, 15, 25, 35].map(|x| at(&app, x, 10)), [RED, 0, BLUE, 0]);
}

#[test]
fn svg_content_patterns_markers_and_pictures_paint() {
    let pattern = "<pattern id=p width=10 height=10 patternUnits=userSpaceOnUse><rect class=tile width=5 height=10 /></pattern>\
        <rect class=box width=40 height=20 fill='url(#p)'/>";
    let app = open(".tile{fill:#ff0000}", &icon(pattern));
    assert_eq!([2, 7, 22, 27].map(|x| at(&app, x, 10)), [RED, 0, RED, 0]);
    let marker = "<defs><marker id=m markerUnits=userSpaceOnUse markerWidth=10 markerHeight=10 refX=5 refY=5><rect width=10 height=10 fill='#ff0000'/></marker></defs>\
        <path class=line d='M10 10H30' stroke='#0000ff'/>";
    for (css, content) in [("", marker.replace("class=line", "marker-end='url(#m)'")), (".line{marker-end:url(#m)}", marker.to_owned()), ("svg{marker:url(#m)}.line{marker-start:none}", marker.to_owned())] {
        let app = open(css, &icon(&content));
        assert_eq!((at(&app, 28, 7), at(&app, 8, 7)), (RED, 0), "{css}");
    }
    let picture = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='4' height='4'%3E%3Crect width='4' height='4' fill='red'/%3E%3C/svg%3E";
    let app = open("", &icon(&format!("<image xlink:href=\"{picture}\" x=20 width=20 height=20 />")));
    assert_eq!((at(&app, 10, 10), at(&app, 30, 10)), (0, RED));
}

#[test]
fn svg_content_page_rules_move_and_blend_elements() {
    let shapes = "<rect width=40 height=20 fill='#ff0000'/><g class=group><rect width=20 height=20 fill='#0000ff'/></g>";
    let halves = |css: &str| {
        let app = open(css, &icon(shapes));
        [at(&app, 10, 10), at(&app, 30, 10)]
    };
    assert_eq!(halves(".group{transform:translateX(20px)}"), [RED, BLUE]);
    assert_eq!(halves(".group{transform:rotate(180deg);transform-origin:20px 10px}"), [RED, BLUE]);
    assert_eq!(halves(".group{transform:scaleX(-1);transform-origin:right;transform-box:fill-box}"), [RED, BLUE]);
    assert_eq!(halves(".group{mix-blend-mode:multiply}"), [0xff000000, RED]);
    // An unsupported value keeps the content where it was.
    assert_eq!(halves(".group{transform:rotateX(9deg);mix-blend-mode:bogus}"), [BLUE, RED]);
    let inline = open("", &icon(&shapes.replace("class=group", "style='transform:translateX(20px);isolation:isolate;unknown:1'")));
    assert_eq!([at(&inline, 10, 10), at(&inline, 30, 10)], [RED, BLUE]);
}

#[test]
fn svg_content_context_paint_and_text_paths_reach_other_islands() {
    let shared = "<svg width=0 height=0><path id=curve d='M20 60H190'/><marker id=dot markerUnits=userSpaceOnUse markerWidth=10 markerHeight=10 refX=5 refY=5>\
        <rect width=10 height=10 style='fill:context-stroke'/></marker></svg>";
    let app = open(".line{stroke:#ff0000;marker-end:url(#dot)}", &format!("{shared}{}", icon("<path class=line d='M10 10H30'/>")));
    assert_eq!(at(&app, 28, 7), RED);
    let label = "<svg id=icon width=200 height=80><text font-size=20 fill='#ff0000'><textPath href='#curve' startOffset='50%'>Hill</textPath></text></svg>";
    let area = ink(&open("", &format!("{shared}{label}"))).unwrap();
    assert!(area[0] >= 104 && area[2] < 160 && area[1] >= 40 && area[3] <= 66, "{area:?}");
}

#[test]
fn svg_content_root_transform_applies_once() {
    let app = open("svg{transform:translateX(20px)}", &icon("<rect width=20 height=20 fill='#ff0000'/>"));
    assert_eq!((at(&app, 10, 10), at(&app, 30, 10)), (RED, 0));
}

#[test]
fn svg_content_style_sheets_inside_markup_apply_and_never_draw() {
    let app = open("", &icon("<defs><style>.a{fill:#ff0000}</style></defs><rect class=a width=40 height=20 />"));
    assert_eq!(at(&app, 10, 10), RED);
    let switched = open("", &icon("<switch><foreignObject requiredExtensions='urn:x' width=40 height=20><p>no</p></foreignObject><rect width=40 height=20 fill='#ff0000'/></switch>"));
    assert_eq!(at(&switched, 10, 10), RED);
}

#[test]
fn svg_content_text_follows_the_directions_of_the_page() {
    let area = |css: &str, text: &str| ink(&open(css, &format!("<svg id=icon width=200 height=160>{text}</svg>"))).unwrap_or_else(|| panic!("{css} {text}"));
    for text in ["\u{5d0}\u{5d1}\u{5d2}", "\u{628}\u{644}\u{627}\u{645}", "Hill"] {
        let label = format!("<text class=label x=100 y=40 font-size=20>{text}</text>");
        let (left, right) = (area("", &label), area("svg{direction:rtl}", &label));
        assert!(left[0] >= 98 && right[2] <= 102 && left[2] - left[0] >= 15, "{text} {left:?} {right:?}");
        assert!((left[2] - left[0]).abs_diff(right[2] - right[0]) <= 1, "{text} {left:?} {right:?}");
        // A turned line is as long as the line and has its middle at the position.
        let down = area(".label{writing-mode:vertical-rl;text-orientation:sideways}", &label);
        assert!((down[3] - down[1]).abs_diff(left[2] - left[0]) <= 1 && down[1] >= 38 && down[0] < 100 && down[2] > 100, "{text} {down:?}");
    }
    let upright = area(".label{writing-mode:vertical-rl;text-orientation:upright}", "<text class=label x=100 y=40 font-size=20>HHHH</text>");
    assert!(upright[3] - upright[1] >= 70 && upright[2] - upright[0] <= 20, "{upright:?}");
    let list = |css: &str| area(css, "<text x=20 y=40 font-size=20><tspan class=word>i</tspan><tspan class=word>\u{5d0}</tspan></text>");
    assert_eq!(list(".word{unicode-bidi:isolate}"), list(""));
}

#[test]
fn svg_content_text_keeps_the_drawing_behind_it() {
    for text in ["<text y=15>\u{5d0}</text>", "<text style='writing-mode:vertical-rl'>V</text>", "<g opacity=.5><text>\u{627}</text></g>"] {
        let app = open("", &icon(&format!("<rect width=40 height=20 fill='#ff0000'/>{text}")));
        assert_eq!(at(&app, 30, 10), RED, "{text}");
    }
}

#[test]
fn svg_content_grows_with_the_zoom_of_the_page() {
    let part = "<rect id=part x=20 width=20 height=10 fill='#ff0000' /><foreignObject y=10 width=40 height=10><div id=inner style='width:10px;height:10px;background:#0000ff'></div></foreignObject>";
    for (body, zoom) in [("", 1.0), ("", 2.0), ("viewBox='0 0 40 20'", 2.0), ("", 0.5), ("", 1.5), ("viewBox='0 0 40 20'", 1.5)] {
        let mut app = open("", &format!("<svg id=icon {body} width=40 height=20>{part}</svg>"));
        app.set_zoom(zoom);
        let to = |value: usize| (value as f32 * zoom) as usize;
        assert_eq!((image(&app).width, image(&app).height), (to(40), to(20)), "{body} {zoom}");
        assert_eq!([(5, 5), (15, 5), (25, 5), (35, 5), (5, 15), (15, 15)].map(|(x, y)| at(&app, to(x), to(y))), [0, 0, RED, RED, BLUE, 0], "{body} {zoom}");
        assert_eq!(ink(&app), Some([0, 0, to(40) - 1, to(20) - 1]), "{body} {zoom}");
        // The content is hit where it is seen.
        let node = |id: &str| (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(id));
        assert_eq!(app.page.element_node_at(to(35) as i32, to(5) as i32), node("part"), "{body} {zoom}");
        assert_eq!(app.page.element_node_at(to(5) as i32, to(15) as i32), node("inner"), "{body} {zoom}");
        let place = app.page.border_rects[node("inner").unwrap()].unwrap();
        assert_eq!([place.x, place.y, place.width, place.height], [0, 10, 10, 10].map(|value| to(value) as i32), "{body} {zoom}");
    }
}

#[test]
fn svg_content_text_is_drawn_measured_and_hit_in_a_font_of_the_page() {
    let folder = std::env::temp_dir().join(format!("chezcat-svg-page-font-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("drawn.ttf"), crate::font::tests::fixture_font_mapping(&[(0x78, 2)])).unwrap();
    let file = folder.join("page.html");
    let page = |face: &str| {
        std::fs::write(&file, format!("<!doctype html><title>start</title><style>{face}html,body{{margin:0;background:#fff}}text{{font:50px Drawn,sans-serif}}</style>\
            <svg id=icon width=300 height=80><text id=label x=10 y=60 fill='#ff0000'>xxxx</text></svg>\
            <script>onload=function(){{document.title=String(Math.round(document.getElementById('label').getComputedTextLength()));}};</script>")).unwrap();
        let mut app = App::new();
        app.resize(400, 300);
        app.set_javascript_enabled(true);
        app.open(&file);
        app
    };
    let (plain, app) = (page(""), page("@font-face{font-family:Drawn;src:url(drawn.ttf)}"));
    std::fs::remove_dir_all(&folder).unwrap();
    // Each letter is 680 of 1000 units wide in the font of the page.
    assert_eq!(app.document.title, "136", "{}", app.status);
    assert_ne!(plain.document.title, "136");
    let [left, _, right, _] = ink(&app).unwrap();
    assert!(left >= 10 && (120..=146).contains(&right), "{left} {right}");
    let label = (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some("label"));
    assert_eq!(app.page.element_node_at(130, 50), label);
    assert_ne!(plain.page.element_node_at(130, 50), label);
    // A font that arrives after the first picture replaces it.
    let mut late = open("text{font:50px Drawn,sans-serif}", "<svg id=icon width=300 height=80><text x=10 y=60 fill='#ff0000'>xxxx</text></svg>");
    let before = ink(&late).unwrap();
    late.fonts.add("Drawn".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_mapping(&[(0x78, 2)])).unwrap())).unwrap();
    late.reflow();
    assert_ne!(ink(&late).unwrap(), before);
    assert_eq!(ink(&late).unwrap()[2], right);
}
