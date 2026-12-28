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
    let d=crate::html::parse("<div id=parent style='list-style-type:decimal'><span id=bad style='list-style-type:bogus'></span><span id=missing style='list-style-type:var(--missing)'></span><span id=none style='list-style-type:none'></span><span id=initial style='list-style-type:initial'></span></div>");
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
    let d=crate::html::parse("<style>#parent{list-style-type:circle}#invalid{--Marker:bogus;list-style-type:square;list-style-type:var(--Marker)}#missing{list-style-type:none;list-style-type:var(--absent)}#cycle{--a:var(--b);--b:var(--a);list-style-type:square;list-style-type:var(--a)}#wrong-case{--Marker:square;list-style-type:none;list-style-type:var(--marker)}#important{--Marker:bogus;list-style-type:var(--Marker)!important;list-style-type:square}</style><div id=parent><span id=invalid></span><span id=missing></span><span id=cycle></span><span id=wrong-case></span><span id=important></span></div>");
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
