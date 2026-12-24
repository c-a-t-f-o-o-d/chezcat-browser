use super::*;
use std::cell::Cell;
use std::collections::BTreeSet;

thread_local! { static OFF: Cell<bool> = const { Cell::new(false) }; }
pub(super) fn off() -> bool { OFF.with(Cell::get) }

const VALUES: &str = "inherit|initial|unset|revert|revert-layer|auto|none|normal|0|1|2|.5|-1|1.5|50%|150%|-4px|3px|2em|1.5rem|4vw|5vh|7q|1pt|calc(1px + 2%)|\
    calc(1em * 2)|calc(1 + 1)|1px 2px|1px 2px 3px|1px 2px 3px 4px|1px 2px 3px 4px 5px|auto 3px|1 px|3px solid red|solid|dashed|hidden|thin|medium dashed|\
    1px solid #12345678|solid 2px|red|#abc|#abcd|#12345678|#FFeeDD|rgb(1,2,3)|rgba(1,2,3,.5)|rgba(1,2,3,0)|transparent|currentColor|red blue|RED|\
    url(a.png)|url(a.png) no-repeat|#fff url(b.png) center/cover|content-box|border-box|padding-box|padding-box content-box|block|inline|inline-block|\
    flex|inline-flex|grid|table|table-row|table-cell|table-caption|list-item|table-header-group|contents|row|column|row-reverse|column wrap|wrap|wrap-reverse|nowrap|\
    1 1 0|2 3|1 1 auto|0 0 20px|center|start|end|flex-start|flex-end|left|right|top|bottom|space-between|stretch|safe center|unsafe end|baseline|first baseline|\
    center stretch|underline|underline dotted red|overline|line-through|square|decimal inside|lower-roman|disc|small|larger|x-large|bold|600|italic|oblique|\
    14px/1.5 Arial, serif|italic 700 12px serif|Arial, 'Times New Roman'|visible|collapse|absolute|relative|fixed|sticky|rtl|ltr|scroll|visible hidden|\
    pre|pre-wrap|cover|contain|10px 20%|repeat-x|no-repeat|pixelated|break-word|anywhere|pointer|1 / 3|span 2|repeat(2,1fr)|100px 1fr|\
    var(--size)|var(--none,3px)|var(--none)|var(--color)|3px var(--size)|rotate(4deg)|translate(1px,2px)|3 !important";

/// Every quoted lower case word in the style sources that could be a property.
fn names() -> BTreeSet<&'static str> {
    [include_str!("css.rs"), include_str!("css_custom_properties.rs"), include_str!("css_typed_values.rs"), include_str!("css_box_spacing.rs"),
        include_str!("css_image_placement.rs"), include_str!("css_radius.rs"), include_str!("css_scroll_margin.rs"), include_str!("css_scroll_padding.rs"),
        include_str!("css_interaction_style.rs"), include_str!("css_text_values.rs"), include_str!("css_font_values.rs"), include_str!("css_overflow.rs"),
        include_str!("css_mathml.rs"), include_str!("css_svg_paint.rs"), include_str!("css_svg_geometry.rs")]
        .iter().flat_map(|source| source.split('"')).filter(|word| word.len() > 2 && word.len() < 40
            && word.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-') && !word.starts_with('-') && !word.ends_with('-')).collect()
}

fn facts(source: &str, off: bool) -> Vec<String> {
    let doc = crate::html::parse(source);
    OFF.with(|value| value.set(off));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    OFF.with(|value| value.set(false));
    let read = &output.computed_properties;
    (0..doc.nodes.len()).filter(|&node| doc.attr(node, "class").is_some()).map(|node| {
        format!("{} {:?} {:?} {:?} {:?} {:?}", doc.attr(node, "class").unwrap(), output.styles[node], read.read_overflow(node), read.read_position(node),
            read.read_opacity(node), read.read_font_size(node))
    }).collect()
}

/// Compare every value of a property, on elements whose parents differ.
fn compare(name: &str, important: bool) {
    let (mut style, mut body) = (String::new(), String::new());
    for (index, value) in VALUES.split('|').map(str::trim_start).enumerate() {
        style.push_str(&format!(".v{index}{{color:#010203;margin:1px 2px;align-self:end;align-items:end;{name}:{value}{}}}", if important { "!important" } else { "" }));
        body.push_str(&format!("<p class=v{index}>a</p>"));
    }
    let parent = "color:#456;font:20px/2 sans-serif;margin:5px;padding:6px;border:2px solid #789;background:#123 url(p.png) no-repeat;width:3em;\
        inset:4px;display:grid;gap:9px;align-items:center;align-self:start;justify-content:end;flex:3 4 5px;list-style:square;caption-side:bottom";
    let source = format!("<style>.o{{--size:7px;--color:#aabbcc;{parent}}}.r{{direction:rtl}}.r p{{direction:rtl}}{style}</style>\
        <div class=x>{body}</div><div class=o>{body}</div><div class='o r'>{body}</div>");
    for (typed, text) in facts(&source, false).into_iter().zip(facts(&source, true)) {
        if typed != text {
            let index: usize = typed[1..].split(' ').next().unwrap().parse().unwrap();
            let changed: Vec<_> = typed.split(", ").zip(text.split(", ")).filter(|(typed, text)| typed != text).collect();
            panic!("{name}:{} gives {changed:?}", VALUES.split('|').nth(index).unwrap().trim_start());
        }
    }
}

#[test]
fn typed_values_equal_the_interpretation_of_their_text() {
    let names = names();
    for known in ["margin-left", "border-top-color", "opacity", "font-size", "line-height", "text-decoration", "z-index"] {
        assert!(names.contains(known), "{known} is not covered");
    }
    let mut names: Vec<String> = names.into_iter().map(str::to_owned).collect();
    for property in ["margin", "padding", "border"] {
        for side in ["top", "right", "bottom", "left"] { names.push(format!("{property}-{side}")); }
    }
    for side in ["top", "right", "bottom", "left"] {
        for part in ["width", "style", "color"] { names.push(format!("border-{side}-{part}")); }
    }
    for edge in ["block", "block-start", "block-end", "inline", "inline-start", "inline-end"] {
        for property in ["margin", "padding"] { names.push(format!("{property}-{edge}")); }
    }
    names.extend(["cursor", "transition", "box-shadow", "--own", "unknown-name"].map(str::to_owned));
    std::thread::scope(|scope| {
        for part in names.chunks(names.len().div_ceil(8)) { scope.spawn(move || for name in part { compare(name, false); }); }
    });
    for name in ["align-items", "align-self", "background", "opacity", "line-height", "margin", "color"] { compare(name, true); }
}

#[test]
fn unread_properties_and_usual_values_are_not_read_as_text_again() {
    let typed = |name: &str, value: &str| prepare(&Declaration { name: name.into(), value: value.into(), important: false, stylesheet: None });
    for (name, value) in [("cursor", "pointer"), ("transition", "all 1s"), ("--own", "1px"), ("margin-left", "nonsense")] {
        assert!(matches!(typed(name, value), Typed::Unused), "{name}:{value}");
    }
    for (name, value) in [("color", "red"), ("background", "#fff"), ("margin", "0 8px"), ("border-bottom", "1px solid"), ("font-size", "2em"), ("opacity", ".5")] {
        assert!(!matches!(typed(name, value), Typed::Unused | Typed::Text), "{name}:{value}");
    }
    assert!(matches!(typed("margin", "var(--a)"), Typed::Text));
}

#[test]
fn inline_rollback_returns_to_the_typed_stylesheet_value() {
    let doc = crate::html::parse("<style>p{align-items:end;align-self:center;opacity:.5;line-height:3;background:#fff;background-clip:padding-box;z-index:2}</style>\
        <p style='opacity:1;opacity:revert-layer;line-height:1;line-height:revert-layer;align-items:start;align-self:start;place-items:revert-layer;place-self:revert-layer;\
        background-clip:content-box;background-clip:revert-layer'>a</p>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "style").is_some()).unwrap();
    let typed = compute(&doc, &HashMap::new()).swap_remove(node);
    OFF.with(|value| value.set(true));
    let text = compute(&doc, &HashMap::new()).swap_remove(node);
    OFF.with(|value| value.set(false));
    assert_eq!(format!("{typed:?}"), format!("{text:?}"));
    assert!(typed.opacity == 0.5 && matches!(typed.line_height, LineHeight::Factor(value) if value == 3.0));
}
