//! Pointer hits inside inline SVG, through the real App layout and painter.
use super::*;

fn open(css: &str, body: &str) -> App {
    let mut app = App::new();
    app.resize(400, 300);
    app.document = crate::html::parse(&format!("<html><head><style>html,body{{margin:0;background:#fff}}svg{{display:block}}{css}</style></head><body>{body}</body></html>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn node(app: &App, id: &str) -> usize {
    (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(id)).unwrap_or_else(|| panic!("{id}"))
}
/// The identifier of the element that a pointer hits.
fn hit(app: &App, x: i32, y: i32) -> &str {
    app.page.element_node_at(x, y).and_then(|node| app.document.attr(node, "id")).unwrap_or("")
}
fn check(css: &str, content: &str, expected: &[(i32, i32, &str)]) {
    let app = open(css, &format!("<svg id=svg width=100 height=100>{content}</svg>"));
    for &(x, y, id) in expected {
        assert_eq!(hit(&app, x, y), id, "{css} {content} at {x},{y}: {}", app.status);
    }
}

#[test]
fn svg_hits_reach_the_topmost_painted_shape() {
    check("", "<rect id=a x=10 y=10 width=50 height=50 /><circle id=b cx=60 cy=60 r=20 />", &[
        (9, 20, "svg"), (10, 20, "a"), (59, 20, "a"), (60, 20, "svg"), (50, 55, "b"), (44, 44, "a"), (79, 60, "b"), (80, 60, "svg"), (76, 76, "svg"),
    ]);
    // A hole lets the pointer through, by either fill rule.
    let ring = "M10 10H90V90H10ZM30 30H70V70H30Z";
    check("", &format!("<rect id=under width=50 height=100 /><path id=ring fill-rule=evenodd d='{ring}'/>"), &[(20, 50, "ring"), (40, 50, "under"), (60, 50, "svg")]);
    check("", &format!("<path id=ring d='{ring}'/>"), &[(20, 50, "ring"), (50, 50, "ring")]);
    // Strokes, their dashes and an empty fill.
    check("", "<circle id=a cx=50 cy=50 r=30 fill=none stroke=red stroke-width=10 />", &[(50, 50, "svg"), (50, 20, "a"), (50, 14, "svg"), (50, 27, "svg")]);
    check("", "<line id=a x1=0 y1=50 x2=100 y2=50 stroke=red stroke-width=10 stroke-dasharray=20 />", &[(10, 50, "a"), (30, 50, "svg"), (50, 50, "a"), (50, 56, "svg")]);
    // Opacity does not matter, visibility and display do.
    check("", "<rect id=a width=20 height=20 opacity=0 /><rect id=b x=20 width=20 height=20 fill-opacity=0 /><rect id=c x=40 width=20 height=20 visibility=hidden /><rect id=d x=60 width=20 height=20 display=none />", &[
        (10, 10, "a"), (30, 10, "b"), (50, 10, "svg"), (70, 10, "svg"),
    ]);
}

#[test]
fn svg_hits_follow_transforms_viewports_and_clips() {
    check("", "<g transform='translate(50 50) rotate(45)'><rect id=a x=-20 y=-20 width=40 height=40 /></g>", &[(50, 25, "a"), (32, 32, "svg"), (50, 50, "a"), (74, 50, "a"), (68, 68, "svg")]);
    let clip = "<clipPath id=c><circle cx=50 cy=50 r=20 /></clipPath>";
    check("", &format!("{clip}<rect id=a width=100 height=100 clip-path='url(#c)'/>"), &[(50, 50, "a"), (50, 28, "svg"), (69, 50, "a"), (66, 66, "svg")]);
    check("", &format!("{clip}<g clip-path='url(#c)'><rect id=a width=50 height=100 /></g>"), &[(40, 50, "a"), (60, 50, "svg"), (10, 50, "svg")]);
    check("rect{clip-path:circle(20px)}", "<rect id=a width=100 height=100 />", &[(50, 50, "a"), (50, 28, "svg"), (69, 50, "a"), (66, 66, "svg")]);
    check("", "<g clip-path='inset(0 50% 0 0) view-box'><rect id=a x=20 width=80 height=100 /></g>", &[(40, 50, "a"), (60, 50, "svg"), (10, 50, "svg")]);
    // The outermost element has a box in page pixels.
    check("svg{clip-path:inset(0 50px 0 0)}", "<rect id=a width=100 height=100 />", &[(40, 50, "a"), (60, 50, "svg")]);
    // A nested viewport scales its content and cuts it off.
    let inner = |more: &str| format!("<svg x=20 y=20 width=40 height=40 viewBox='0 0 10 10' {more}><rect id=a x=5 width=20 height=10 /></svg>");
    check("", &inner(""), &[(30, 30, "svg"), (40, 30, "a"), (59, 30, "a"), (60, 30, "svg")]);
    check("", &inner("overflow=visible"), &[(60, 30, "a"), (99, 30, "a"), (99, 61, "svg")]);
    // The three ways to fit an asymmetric view box into a page box.
    for (ratio, points) in [
        ("none", [(24, 50, "a"), (26, 50, "svg"), (10, 5, "a")]),
        ("xMidYMid meet", [(24, 50, "a"), (26, 50, "svg"), (10, 20, "svg")]),
        ("xMinYMid slice", [(49, 50, "a"), (51, 50, "svg"), (10, 5, "a")]),
    ] {
        let app = open("", &format!("<svg id=svg width=100 height=100 viewBox='-10 0 200 100' preserveAspectRatio='{ratio}'><rect id=a x=-10 width=50 height=100 /></svg>"));
        for (x, y, id) in points { assert_eq!(hit(&app, x, y), id, "{ratio} {x},{y}"); }
    }
    // The position in the page and the padding of the drawing.
    let app = open("svg{margin:30px;padding:10px}", "<svg id=svg width=50 height=50><rect id=a width=20 height=20 /></svg>");
    for (x, y, id) in [(40, 45, "a"), (59, 59, "a"), (60, 45, "svg")] { assert_eq!(hit(&app, x, y), id, "{x},{y}"); }
}

#[test]
fn svg_hits_apply_every_pointer_events_value() {
    let shape = |more: &str| format!("<rect id=a x=20 y=20 width=60 height=60 {more} />");
    let (inside, edge, corner) = ((50, 50), (20, 50), (5, 5));
    for (value, more, fill, stroke) in [
        ("auto", "fill=none stroke=red stroke-width=10", false, true),
        ("visiblePainted", "stroke-width=10", true, true),
        ("visiblePainted", "visibility=hidden", false, false),
        ("visibleFill", "fill=none stroke-width=10", true, true),
        ("visibleFill", "fill=none visibility=hidden", false, false),
        ("visibleStroke", "stroke-width=10", false, true),
        ("visible", "fill=none", true, true),
        ("painted", "visibility=hidden", true, true),
        ("painted", "fill=none visibility=hidden", false, false),
        ("fill", "fill=none visibility=hidden", true, true),
        ("stroke", "visibility=hidden stroke-width=10", false, true),
        ("all", "fill=none visibility=hidden", true, true),
        ("bounding-box", "fill=none visibility=hidden", true, true),
        ("none", "stroke=red stroke-width=10", false, false),
    ] {
        for (css, attribute) in [(format!("#a{{pointer-events:{value}}}"), String::new()), (String::new(), format!("pointer-events='{value}'"))] {
            let name = |hit: bool| if hit { "a" } else { "svg" };
            check(&css, &shape(&format!("{more} {attribute}")), &[(inside.0, inside.1, name(fill)), (edge.0, edge.1, name(stroke)), (corner.0, corner.1, "svg")]);
        }
    }
    let specified = |value| crate::css::specified_interaction_value("pointer-events", value);
    assert_eq!(specified("visiblePainted").as_deref(), Some("visiblepainted"));
    assert_eq!((specified("visiblePaint"), specified("fill stroke")), (None, None));
    // Pictures and foreign content have no fill or stroke, but they can be hidden.
    let gif = "data:image/gif;base64,R0lGODlhAQABAIAAAP8AAAAAACwAAAAAAQABAAACAkQBADs=";
    for (value, hidden, shown) in [("auto", false, true), ("visible", false, true), ("visibleFill", false, true), ("painted", true, true), ("fill", true, true), ("stroke", true, true), ("all", true, true), ("none", false, false)] {
        for (visibility, hit) in [("hidden", hidden), ("visible", shown)] {
            for shape in [format!("<image id=a x=20 y=20 width=60 height=60 href='{gif}' />"), "<foreignObject id=a x=20 y=20 width=60 height=60></foreignObject>".into()] {
                check(&format!("#a{{pointer-events:{value};visibility:{visibility}}}"), &shape, &[(50, 50, if hit { "a" } else { "svg" }), (10, 50, "svg")]);
            }
        }
    }
    // The perimeter of a wide stroke lies half outside of the shape.
    check("#a{pointer-events:stroke}", &shape("stroke-width=10"), &[(16, 50, "a"), (24, 50, "a"), (26, 50, "svg"), (14, 50, "svg")]);
    // The box of a group covers the space between its shapes.
    check("g{pointer-events:bounding-box}", "<g id=g><rect id=a width=20 height=20 /><rect id=b x=60 y=60 width=20 height=20 /></g>", &[(40, 40, "g"), (90, 40, "svg"), (10, 10, "a")]);
    // A style rule overrides the attribute, and the attribute is inherited.
    check("#a{pointer-events:auto}", "<g pointer-events=none><rect id=a width=20 height=20 /><rect id=b x=60 width=20 height=20 /></g>", &[(10, 10, "a"), (70, 10, "svg")]);
    // A drawing that takes no hits itself still offers its shapes.
    let app = open("#svg{pointer-events:none;margin-top:-100px}#a{pointer-events:auto}#under{height:100px}", "<div id=under></div><svg id=svg width=100 height=100><rect id=a width=50 height=100 /><rect id=b x=50 width=50 height=100 /></svg>");
    assert_eq!((hit(&app, 20, 50), hit(&app, 70, 50)), ("a", "under"));
}

#[test]
fn svg_hits_name_text_pictures_and_reused_content() {
    let words = "<text id=t x=10 y=50 font-size=20>one <tspan id=s>two</tspan></text>";
    let app = open("", &format!("<svg id=svg width=200 height=100>{words}</svg>"));
    let row: Vec<&str> = (0..200).map(|x| hit(&app, x, 44)).collect();
    let first = row.iter().position(|&id| id == "t").unwrap();
    let second = row.iter().position(|&id| id == "s").unwrap();
    assert!((9..=11).contains(&first) && second > first + 20, "{first} {second}");
    // Character cells have no gaps between glyphs.
    assert!(row[first..second].iter().all(|&id| id == "t"), "{row:?}");
    assert_eq!((row[0], row[199], hit(&app, first as i32 + 5, 90)), ("svg", "svg", "svg"));
    // Content of a use element answers with that element, with its own events.
    let shape = "<defs><g id=d><rect id=r width=20 height=20 /></g></defs>";
    check("", &format!("{shape}<use id=u href='#d' x=40 y=40 />"), &[(50, 50, "u"), (30, 30, "svg"), (10, 10, "svg")]);
    check("#u{pointer-events:none}", &format!("{shape}<use id=u href='#d' x=40 y=40 />"), &[(50, 50, "svg")]);
    check("#r{pointer-events:none}", &format!("{shape}<use id=u href='#d' x=40 y=40 />"), &[(50, 50, "svg")]);
    let gif = "data:image/gif;base64,R0lGODlhAQABAIAAAP8AAAAAACwAAAAAAQABAAACAkQBADs=";
    check("", &format!("<image id=i x=20 y=20 width=30 height=30 href='{gif}'/>"), &[(30, 30, "i"), (60, 30, "svg")]);
}

#[test]
fn svg_links_and_hover_rules_use_the_shape_under_the_pointer() {
    let body = "<a id=page href='/page'><svg id=svg width=100 height=100><a id=in href='/in'><rect id=r width=40 height=40 /></a><a id=old xlink:href='/old'><circle id=c cx=70 cy=70 r=20 /></a><rect id=plain x=60 width=20 height=20 /></svg></a>";
    let mut app = open("#r{fill:#ff0000}#in:hover #r{fill:#0000ff}", body);
    for (x, y, id, address) in [(10, 10, "in", "/in"), (70, 70, "old", "/old"), (70, 10, "page", "/page"), (45, 95, "page", "/page")] {
        assert_eq!(app.page.link_node_at(x, y), Some(node(&app, id)), "{x},{y}");
        assert_eq!(app.page.link_at(x, y), Some(address), "{x},{y}");
        let hit = app.anchor_hit(x, y + app.content_top(), 1).expect("a link");
        assert!(app.anchor_hit_valid(&hit, x, y + app.content_top(), false, 1));
    }
    let color = |app: &App| app.images[&node(app, "svg")].pixels[10 * 100 + 10];
    assert_eq!(color(&app), 0xffff0000);
    for (x, expected) in [(10, 0xff0000ff), (70, 0xffff0000)] {
        app.pointer_move(x, 10 + app.content_top(), false);
        assert_eq!(color(&app), expected, "{x}");
    }
}

#[test]
fn svg_targets_change_without_new_pixels_and_move_with_the_page() {
    let mut app = open("", "<svg id=svg width=100 height=100><rect id=a width=50 height=50 /></svg><div style='height:900px'></div>");
    assert_eq!(hit(&app, 10, 10), "a");
    let pixels = app.images[&node(&app, "svg")].clone();
    let shape = node(&app, "a");
    let NodeKind::Element { attrs, .. } = &mut app.document.nodes[shape].kind else { unreachable!() };
    attrs.push(crate::html::Attribute { name: crate::html::AttributeName::unqualified("style".into()), value: "pointer-events:none".into() });
    app.reflow();
    assert_eq!(hit(&app, 10, 10), "svg");
    assert!(std::sync::Arc::ptr_eq(&pixels, &app.images[&node(&app, "svg")]));
    // A fixed drawing stays under the pointer while the page scrolls.
    let mut app = open("svg{position:fixed;top:20px;left:0}", "<svg id=svg width=100 height=100><rect id=a width=50 height=50 /></svg><div style='height:900px'></div>");
    app.page.set_scroll(200);
    assert_eq!((hit(&app, 10, 225), hit(&app, 10, 275), hit(&app, 10, 215)), ("a", "svg", ""));
}
