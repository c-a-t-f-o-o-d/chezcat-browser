//! Shared paint cascade renders through the original SVG implementation.
use super::*;
fn render(css: &str, fragment: &str) -> Result<crate::image::Bitmap, String> {
    let doc = crate::html::parse(&format!(
        "<html><head><style>{css}</style></head><body>{fragment}</body></html>"
    ));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let root = (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some("icon"))
        .unwrap();
    let mut stack = vec![root];
    let mut context = Vec::new();
    while let Some(id) = stack.pop() {
        if matches!(doc.nodes[id].kind, NodeKind::Element { .. }) {
            context.push(
                output
                    .computed_properties
                    .read_svg_geometry(id)
                    .map_err(|_| "unavailable")?
                    .ok_or("absent")?
                    .clone(),
            );
        }
        stack.extend(doc.nodes[id].children.iter().rev().copied());
    }
    crate::image::decode_svg_context(fragment.as_bytes(), Some((20, 10)), &context, &|| Ok(()))
}
/// A value that expands beyond the limit, so that its paint is not known.
fn unknown() -> String {
    format!("var(--large);{}", custom_properties::overflowing_map())
}
fn shape() -> &'static str {
    "<svg id='icon' width='20' height='10'><rect id='shape' width='20' height='10' fill='green'/></svg>"
}
#[test]
fn svg_shared_paint_inherits_html_values_and_resolves_current_color_at_final_element_with_alpha() {
    let image = render(
        "body{fill:#506070;color:#203040}#shape{fill:var(--missing)}",
        shape(),
    )
    .unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xff506070);
    let image=render("body{fill:currentColor;color:#203040}#icon{color:red}#shape{fill:inherit;color:rgba(255,0,0,.5)}",shape()).unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0x80ff0000);
    let image = render(
        "body{fill:currentColor;color:#203040}#shape{color:blue;fill:initial}",
        shape(),
    )
    .unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xff000000);
}
#[test]
fn svg_shared_paint_priority_late_color_and_local_gradient_use_real_definitions() {
    let image=render("#shape{fill:currentColor!important;color:#2040c0}","<svg id='icon' width='20' height='10'><rect id='shape' width='20' height='10' style='fill:red' fill='green'/></svg>").unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xff2040c0);
    let fragment="<svg id='icon' width='20' height='10'><defs><linearGradient id='g'><stop offset='0' stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient></defs><rect id='shape' width='20' height='10'/></svg>";
    let image = render("body{--paint:url(#g)}#shape{fill:var(--paint)}", fragment).unwrap();
    let left = image.pixels[5 * 20 + 2];
    let right = image.pixels[5 * 20 + 17];
    assert!((left >> 16 & 255) > (left & 255));
    assert!((right & 255) > (right >> 16 & 255));
    let current_stops = fragment.replace("stop-color='red'", "stop-color='currentColor'");
    // The gradient goes from purple to blue.
    let mixed = render("#g{color:color-mix(in srgb,red,blue)}#shape{fill:url(#g)}", &current_stops).unwrap();
    let (first, last) = (mixed.pixels[5 * 20], mixed.pixels[5 * 20 + 19]);
    assert!((0x78..=0x80).contains(&(first >> 16 & 255)) && (last >> 16 & 255) < 8, "{first:x} {last:x}");
    let unknown = render(&format!("#g{{stop-color:{}}}#shape{{fill:url(#g)}}", unknown()), &current_stops);
    assert!(unknown.unwrap_err().contains("unavailable"), "an unavailable value is not replaced by another color");
}
#[test]
fn svg_shared_paint_unavailable_winners_refuse_and_later_values_recover() {
    // External paint servers are never requested and leave their fallback.
    let external = |fill: &str| render(&format!("#shape{{fill:{fill}}}"), shape()).unwrap().pixels[5 * 20 + 10];
    assert_eq!(external("url(https://unrequested.invalid/p)"), 0);
    assert_eq!(external("url(https://unrequested.invalid/p) #a02040"), 0xffa02040);
    let unknown = unknown();
    assert!(render(&format!("#shape{{fill:{unknown}}}"), shape())
        .unwrap_err()
        .contains("unavailable"));
    let image = render(&format!("#shape{{fill:{unknown};fill:#a02040}}"), shape()).unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xffa02040);
    let image = render(
        &format!("#icon{{stroke:{unknown}}}#shape{{fill:#a02040;stroke:none}}"),
        shape(),
    )
    .unwrap();
    assert_eq!(
        image.pixels[5 * 20 + 10],
        0xffa02040,
        "an unavailable inherited paint is irrelevant to a solid fill and an absent stroke"
    );
}
#[test]
fn svg_shared_paint_copy_refusal_stays_unknown_and_recovery_uses_real_cascade() {
    let doc = crate::html::parse("<svg id=icon><rect id=shape fill=red></rect></svg>");
    let node = (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some("shape"))
        .unwrap();
    let parent = Style::default();
    let vars = custom_properties::Variables::default();
    let mut denied = custom_properties::Budget::default().operation(0, 0);
    let (paint, known) =
        svg_paint::compute(&doc, node, &parent, std::iter::empty(), &vars, &mut denied);
    assert!(paint.is_none() && !known);
    let mut available = custom_properties::Budget::default();
    let (paint, known) = svg_paint::compute(
        &doc,
        node,
        &parent,
        std::iter::empty(),
        &vars,
        &mut available,
    );
    assert!(paint.is_some() && known);
    let image = render("#shape{fill:#a02040}", shape()).unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xffa02040);
}

#[test]
fn svg_shared_paint_keeps_unrelated_html_and_inert_template_branches_without_paint_allocations() {
    let doc=crate::html::parse("<html><head><style>body{color:red;fill:blue}p{color:green}</style></head><body><p id=ordinary>text</p><template><svg><rect></rect></svg></template></body></html>");
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    assert!(output.styles.iter().all(|style| style.svg_paint.is_none()));
    let doc=crate::html::parse("<html><head><style>body{color:red;fill:blue}p{color:green}</style></head><body><p id=ordinary>text</p><svg id=icon width=20 height=10><rect width=20 height=10></rect></svg></body></html>");
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let ordinary = (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some("ordinary"))
        .unwrap();
    let icon = (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some("icon"))
        .unwrap();
    assert!(
        std::sync::Arc::ptr_eq(
            output.styles[ordinary].svg_paint.as_ref().unwrap(),
            output.styles[icon].svg_paint.as_ref().unwrap()
        ),
        "unrelated HTML color does not allocate SVG paint state"
    );
}

#[test]
fn svg_shared_paint_vector_effect_respects_priority_viewbox_and_explicit_inheritance() {
    let fragment = "<svg id='icon' width='20' height='10' viewBox='0 0 10 5'>
        <g stroke='red' stroke-width='2' vector-effect='non-scaling-stroke'>
        <path id='shape' d='M0 2 H10'/></g></svg>";
    for (css, thin) in [
        ("", false),
        ("#shape{vector-effect:inherit}", true),
        ("#shape{vector-effect:unset}", false),
        ("#shape{vector-effect:non-scaling-stroke!important;vector-effect:none}", true),
        ("body{--v:non-scaling-stroke}#shape{vector-effect:var(--v)}", true),
    ] {
        let image = render(css, fragment).unwrap();
        assert_eq!(image.pixels[4 * 20 + 10], 0xffff0000, "{css}");
        assert_eq!(image.pixels[2 * 20 + 10] == 0, thin, "{css}");
    }
}

#[test]
fn svg_shared_paint_blocked_map_isolates_only_the_unresolved_property() {
    let vars: String = format!("--n0:1;{}", custom_properties::overflowing_map());
    let rules = format!("body{{{vars}color:#204060}}#icon{{color:var(--n0,red)}}");
    let image = render(&format!("{rules}#shape{{fill:currentColor}}"), shape()).unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xff204060);
    let image = render(&format!("{rules}#shape{{fill:var(--n0);fill:tomato}}"), shape()).unwrap();
    assert_eq!(image.pixels[5 * 20 + 10], 0xffff6347);
    for key in ["fill", "stroke"] {
        assert!(render(&format!("{rules}#shape{{{key}:var(--n0)}}"), shape())
            .unwrap_err().contains("unavailable"));
    }
}

#[test]
fn svg_shared_paint_mixes_and_changes_the_current_color() {
    let fill = |css: &str| render(css, shape()).unwrap().pixels[5 * 20 + 10];
    for (css, expected) in [
        ("#shape{fill:color-mix(in srgb,red,blue)}", 0xff800080),
        ("#shape{fill:crimson}", 0xffdc143c),
        ("#shape{fill:rgb(from currentcolor g r b);color:#102030}", 0xff201030),
        ("#shape{fill:url(#none) color-mix(in srgb,currentcolor 50%,transparent);color:red}", 0x80ff0000),
        // The mixture is inherited, not its result.
        ("body{color:red;fill:color-mix(in srgb,currentcolor,black)}#shape{fill:inherit;color:blue}", 0xff000080),
        // The color property mixes with the color of the parent.
        ("#icon{color:red}#shape{color:color-mix(in srgb,currentcolor,blue);fill:currentcolor}", 0xff800080),
        // An invalid color leaves the earlier one.
        ("#shape{fill:blue;fill:color-mix(in srgb,red)red}", 0xff0000ff),
        ("#shape{--mix:color-mix(in srgb,red,blue);fill:var(--mix)}", 0xff800080),
    ] {
        assert_eq!(fill(css), expected, "{css}");
    }
}
