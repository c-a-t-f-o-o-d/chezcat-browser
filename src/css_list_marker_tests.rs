//! Original predefined bullet value and inheritance witnesses.
use super::*;
#[test]
fn predefined_marker_style_values_remain_distinct_through_cascade_and_variables() {
    let d=crate::html::parse("<style>#circle{--Marker:circle;list-style-type:var(--Marker)}#square{list-style-type:square}#priority{list-style-type:circle!important;list-style-type:disc}</style><div id=disc style='list-style-type:disc'><span id=child></span></div><div id=circle><span id=inherited></span></div><div id=square></div><div id=priority></div>");
    let styles=compute(&d,&HashMap::new());
    for(name,expected)in[("disc","Disc"),("child","Disc"),("circle","Circle"),("inherited","Circle"),("square","Square"),("priority","Circle")] {
        let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();
        assert_eq!(format!("{:?}",styles[n].list_style),expected,"{name}");
    }
}
#[test]
fn predefined_marker_style_invalid_and_default_controls() {
    let d=crate::html::parse("<div id=parent style='list-style-type:decimal'><span id=bad style='list-style-type:1px'></span><span id=missing style='list-style-type:var(--missing)'></span><span id=none style='list-style-type:none'></span><span id=initial style='list-style-type:initial'></span></div>");
    let styles=compute(&d,&HashMap::new());
    for(name,expected)in[("bad",ListStyle::Decimal),("missing",ListStyle::Decimal),("none",ListStyle::None),("initial",ListStyle::Disc)] {
        let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();assert_eq!(styles[n].list_style,expected,"{name}");
    }
}

#[test]
fn predefined_marker_css_wide_keywords_replace_prior_values_and_variable_fallbacks() {
    let d=crate::html::parse("<style>#parent{list-style-type:circle}#inherit{list-style-type:none;list-style-type:inherit}#unset{list-style-type:square;list-style-type:unset}#initial{list-style-type:none;list-style-type:initial}#variable{list-style-type:none;list-style-type:var(--missing,initial)}#variable-inherit{list-style-type:square;list-style-type:var(--missing,inherit)}#variable-unset{list-style-type:disc;list-style-type:var(--missing,unset)}#priority{list-style-type:initial!important;list-style-type:square}</style><div id=parent><span id=inherit></span><span id=unset></span><span id=initial></span><span id=variable></span><span id=variable-inherit></span><span id=variable-unset></span><span id=priority></span></div>");
    let styles=compute(&d,&HashMap::new());
    for(name,expected)in[("parent","Circle"),("inherit","Circle"),("unset","Circle"),("initial","Disc"),("variable","Disc"),("variable-inherit","Circle"),("variable-unset","Circle"),("priority","Disc")] {
        let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();assert_eq!(format!("{:?}",styles[n].list_style),expected,"{name}");
    }
}


#[test]
fn predefined_marker_variable_invalid_values_inherit_without_reviving_prior_declarations() {
    let d=crate::html::parse("<style>#parent{list-style-type:circle}#invalid{--Marker:1px;list-style-type:square;list-style-type:var(--Marker)}#missing{list-style-type:none;list-style-type:var(--absent)}#cycle{--a:var(--b);--b:var(--a);list-style-type:square;list-style-type:var(--a)}#wrong-case{--Marker:square;list-style-type:none;list-style-type:var(--marker)}#important{--Marker:1px;list-style-type:var(--Marker)!important;list-style-type:square}</style><div id=parent><span id=invalid></span><span id=missing></span><span id=cycle></span><span id=wrong-case></span><span id=important></span></div>");
    let styles=compute(&d,&HashMap::new());
    for name in ["invalid","missing","cycle","wrong-case","important"] {
        let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();
        assert_eq!(styles[n].list_style,ListStyle::Circle,"{name}");
    }
}

#[test]
fn predefined_marker_variable_work_copy_refusal_and_recovery_preserve_other_style_fields() {
    use super::custom_properties::{apply_box_with_parent,Budget,Variables};
    let mut parent=Style::default();parent.list_style=ListStyle::Circle;
    let declaration=Declaration{name:"list-style-type".into(),value:"var(--missing,square)".into(),important:false,stylesheet:None};
    let mut style=Style::default();style.list_style=ListStyle::None;style.color=0x123456;
    style.padding=[const { Length::Px(7.0) }; 4];style.font_size=19.0;style.background=Some(0xabcdef);
    for (work,copies,has_parent,expected) in [(0,10000,true,ListStyle::Circle),(10000,0,true,ListStyle::Circle),(0,0,false,ListStyle::Disc)] {
        style.list_style=ListStyle::None;
        let mut budget=Budget::with_remaining(work,copies);
        assert!(apply_box_with_parent(&mut style,&parent,&declaration,&Variables::default(),&mut budget,has_parent));
        assert_eq!(style.list_style,expected);let usage=budget.usage();assert!(usage.2||usage.3);
        assert_eq!(style.color,0x123456);assert_eq!(style.padding,[const { Length::Px(7.0) }; 4]);assert_eq!(style.font_size,19.0);assert_eq!(style.background,Some(0xabcdef));
    }
    let mut recovered=Budget::with_remaining(10000,10000);
    assert!(apply_box_with_parent(&mut style,&parent,&declaration,&Variables::default(),&mut recovered,true));
    assert_eq!(style.list_style,ListStyle::Square);let usage=recovered.usage();assert!(usage.0>0&&usage.1>0&&!usage.2&&!usage.3);
    assert_eq!(parent.list_style,ListStyle::Circle);assert_eq!(style.color,0x123456);assert_eq!(style.padding,[const { Length::Px(7.0) }; 4]);
}

fn styles_of(text: &str, ids: &[&str]) -> Vec<Style> {
    let doc = crate::html::parse(text);
    let styles = compute(&doc, &HashMap::new());
    ids.iter().map(|id| styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()].clone()).collect()
}

/// The markers of a page: the element, the color and the text.
fn markers(sheet: &str, body: &str) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><style>li{{list-style-type:'m'}}{sheet}</style><body>{body}"));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    output.computed_properties.generated().iter().filter(|made| made.side.is_marker())
        .map(|made| format!("{}:{:x}:{}", doc.attr(made.element, "id").unwrap_or("?"), made.style.color, made.text())).collect::<Vec<_>>().join(" ")
}

/// https://www.w3.org/TR/css-pseudo-4/#marker-pseudo
#[test]
fn rules_for_markers_follow_the_cascade() {
    let list = "<ul><li id=a class=x>1<li id=b>2</ul>";
    for (sheet, expected) in [
        ("li::marker{color:#111111}", "a:111111:m b:111111:m"),
        (".x::marker{color:#111111}li::marker{color:#222222}", "a:111111:m b:222222:m"),
        ("li::marker{color:#111111!important}li::marker{color:#222222}", "a:111111:m b:111111:m"),
        ("li{color:#333333}#b::marker{color:inherit}#a::marker{color:initial}#a::marker{color:#444444}", "a:444444:m b:333333:m"),
        ("@layer z{li::marker{color:#111111}}@layer y{li::marker{color:#222222}}", "a:222222:m b:222222:m"),
        ("@media print{li::marker{color:#111111}}", ""),
        ("li:first-child::marker{--c:#111111;color:var(--c)}", "a:111111:m"),
        ("li:is(.x)::marker,b{color:#111111}", "a:111111:m"),
        ("li::marker{content:attr(class,'none')}", "a:26364a:x b:26364a:none"),
        ("li::MARKER{content:'q'}", "a:26364a:q b:26364a:q"),
        // None of these is a selector, and one of them drops its whole list.
        ("li:marker{color:red}", ""), ("li::marker b{color:red}", ""), ("li::marker,li::other{color:red}", ""), ("li::marker::marker{color:red}", ""),
        ("li::marker::before{color:red}", ""), ("li::first-letter::marker{color:red}", ""), ("li::marker(1){color:red}", ""), ("li:has(::marker){color:red}", ""),
    ] { assert_eq!(markers(sheet, list), expected, "{sheet}"); }
}

#[test]
fn only_some_properties_reach_a_marker() {
    let doc = crate::html::parse("<!doctype html><style>li{text-indent:9px;text-transform:uppercase;letter-spacing:4px;cursor:help}li::marker{width:5px;margin:3px;padding:3px;border:2px solid;background:red;display:flex;position:fixed;float:right;opacity:.5;text-indent:7px;text-align:right;font-size:30px;white-space:normal;letter-spacing:1px;direction:rtl}</style><ol><li>a</ol>");
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let style = &output.computed_properties.generated()[0].style;
    assert_eq!((style.font_size, style.white_space, &style.letter_spacing, style.spacing_rtl), (30., WhiteSpace::Normal, &Length::Px(1.), true));
    assert_eq!((&style.width, style.background, style.opacity, style.border_solid[0], style.position), (&Length::Auto, None, 1., false, Position::Static));
    assert_eq!((style.display, style.float, style.text_indent.length == Length::Px(0.)), (Display::Block, FloatSide::Left, true));
    assert!(style.margin.iter().chain(&style.padding).all(|edge| *edge == Length::Px(0.)), "{:?} {:?}", style.margin, style.padding);
}

/// The position and the picture go to the items of a list, and the shorthand
/// sets all three.
#[test]
fn the_position_and_the_picture_of_a_marker_are_inherited() {
    let found = |sheet: &str| {
        let style = &styles_of(&format!("<!doctype html><style>{sheet}</style><ul><li id=a>x</ul>"), &["a"])[0];
        format!("{} {} {} {}", style.list_style.text(), style.list_inside, style.list_image.as_ref().map_or("none", |image| &image.url), style.marker_by_parent)
    };
    for (sheet, expected) in [
        ("", "disc false none false"), ("ul{list-style:square inside url(a.png);marker-side:match-parent}", "square true a.png true"), ("ul{list-style:inside}li{list-style:square}", "square false none false"),
        ("ul{list-style:url(a.png) inside}li{list-style-type:square}", "square true a.png false"), ("ul{list-style-position:inside}li{list-style-position:initial}", "disc false none false"),
        ("ul{list-style-image:src('b.png')}li{list-style-image:junk}", "disc false b.png false"), ("ul{list-style-image:url(a.png)}li{list-style-image:none}", "disc false none false"),
        ("ul{--p:inside;--i:url(c.png)}li{list-style-position:var(--p);list-style-image:var(--i)}", "disc true c.png false"), ("ul{list-style:inside}li{all:initial;display:list-item}", "disc false none false"),
        ("ul{list-style:inside url(a.png)}li{list-style:none}", "none false none false"), ("li{list-style-position:INSIDE;list-style-position:center}", "disc true none false"),
    ] { assert_eq!(found(sheet), expected, "{sheet}"); }
}

/// https://html.spec.whatwg.org/multipage/rendering.html#sections-and-headings
#[test]
fn headings_have_sizes_and_margins_of_their_level() {
    for around in [16.0f32, 20.] {
        for (level, size, margin) in [(1, 2., 0.67), (2, 1.5, 0.83), (3, 1.17, 1.), (4, 1., 1.33), (5, 0.83, 1.67), (6, 0.67, 2.33f32)] {
            let style = &styles_of(&format!("<!doctype html><div style='font-size:{around}px'><h{level} id=a>x</h{level}></div>"), &["a"])[0];
            assert!((style.font_size - around * size).abs() < 0.001 && style.font_weight == 700, "{level} {}", style.font_size);
            assert_eq!([&style.margin[0], &style.margin[2]], [&Length::Em(margin); 2], "{level}");
        }
    }
}

/// The whole value of the attribute is a word, in letters of any case.
#[test]
fn a_padded_align_attribute_has_no_effect() {
    for tag in ["h1", "h6", "p", "div", "td"] {
        for (value, expected) in [("center", Align::Center), ("CENTER", Align::Center), (" center", Align::Left), ("center ", Align::Left), ("Right", Align::Right), ("\nright", Align::Left), ("justify", Align::Justify)] {
            let text = if tag == "td" { format!("<!doctype html><table><tr><td id=a align='{value}'>x</table>") } else { format!("<!doctype html><{tag} id=a align='{value}'>x</{tag}>") };
            assert_eq!(styles_of(&text, &["a"])[0].align, expected, "{tag} {value:?}");
        }
    }
}
