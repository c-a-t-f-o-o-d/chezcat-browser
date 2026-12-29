use super::*;

fn computed(sheet: &str, body: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<html><head><style>{sheet}</style></head><body>{body}</body></html>"));
    let styles = compute(&doc, &HashMap::new());
    (doc, styles)
}

fn at<'a>(doc: &Document, styles: &'a [Style], id: &str) -> &'a Style {
    &styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()]
}

#[test]
fn css_radius_cascade_variables_final_fonts_and_noninheritance() {
    let (doc, styles) = computed(
        "html{font-size:20px}#parent{font-size:24px;border-radius:.5em}#rem{border-radius:.4rem;font-size:40px}#em{border-radius:.5em;font-size:16px}#var{--r:8px;border-radius:var(--r)}#invalid{border-radius:8px;border-radius:-1px;border-radius:1_px;border-radius:1.px}#invalid-var{border-radius:8px;--r:potato;border-radius:var(--r)}#zero{border-radius:8px;border-radius:-0e5}#inherit{font-size:8px;border-radius:inherit}#unset{border-radius:8px;border-radius:unset}",
        "<div id=parent><div id=child></div><div id=inherit></div></div><div id=rem></div><div id=em></div><div id=var></div><div id=invalid></div><div id=invalid-var></div><div id=zero></div><div id=unset></div>",
    );
    for (id, value) in [("parent", Some(12.0)), ("inherit", Some(12.0)), ("rem", Some(8.0)),
        ("em", Some(8.0)), ("var", Some(8.0)), ("invalid", Some(8.0)),
        ("child", None), ("invalid-var", None), ("zero", None), ("unset", None)] {
        assert_eq!(at(&doc, &styles, id).circular_radius(), value, "{id}");
    }
    assert_eq!(at(&doc, &styles, "invalid-var").border_radius, [const { Some(Length::Px(0.0)) }; 4]);
}

#[test]
fn css_radius_shorthand_longhand_priorities_rollback_and_finite_boundaries() {
    let (doc, styles) = computed(
        "#priority{border-top-left-radius:8px!important;border-radius:4px}#restored{border-radius:4px;border-top-left-radius:8px;border-top-right-radius:8px;border-bottom-right-radius:8px;border-bottom-left-radius:8px}#different{border-radius:8px;border-bottom-right-radius:3px}#ellipse{border-radius:8px;border-top-left-radius:8px 4px}#percent{border-radius:8px;border-radius:50%}#equal{border-radius:8px 8px 8px 8px / 8px}#rollback{border-radius:8px}#unlayered{border-radius:8px;border-radius:revert-layer}",
        "<div id=priority></div><div id=restored></div><div id=different></div><div id=ellipse></div><div id=percent></div><div id=equal></div><div id=rollback style='border-radius:12px;border-radius:revert-layer'></div><div id=unlayered></div>",
    );
    for id in ["restored", "equal", "rollback"] { assert_eq!(at(&doc, &styles, id).circular_radius(), Some(8.0), "{id}"); }
    for id in ["priority", "different", "ellipse", "percent", "unlayered"] { assert_eq!(at(&doc, &styles, id).circular_radius(), None, "{id}"); }
    assert_eq!(at(&doc, &styles, "priority").border_radius,
        [Some(Length::Px(8.0)), Some(Length::Px(4.0)), Some(Length::Px(4.0)), Some(Length::Px(4.0))]);
    assert_eq!(at(&doc, &styles, "percent").border_radius, [const { None }; 4]);
}

#[test]
fn css_radius_refused_substitution_never_becomes_a_supported_circle() {
    let refused = Declaration { name: "border-radius".into(), value: "var(--missing,8px)".into(), important: false, stylesheet: None };
    let valid = Declaration { name: "border-radius".into(), value: "6px".into(), important: false, stylesheet: None };
    let variables = custom_properties::Variables::default();
    let mut budget = custom_properties::Budget::default().operation(0, 0);
    let result = cascade(([const { Some(Length::Px(9.0)) }; 4], false), false, 16.0, 16.0, None,
        [(&refused, false)].into_iter(), &variables, &mut budget);
    assert_eq!(result, [const { None }; 4]);
    let mut budget = custom_properties::Budget::default().operation(0, 0);
    let result = cascade(([const { None }; 4], false), false, 16.0, 16.0, None,
        [(&valid, false), (&refused, false)].into_iter(), &variables, &mut budget);
    assert_eq!(uniform(result), Some(6.0), "A winning literal needs no refused lower substitution");
}

#[test]
fn css_radius_grouped_supported_math_and_unavailable_shapes_keep_cascade_order() {
    let (doc, styles) = computed(
        "#spaces{border-radius:8px;border-radius:calc(8px + 2px)}#division{border-radius:8px;border-radius:calc(8px / 2)}#axes{border-radius:8px;border-radius:calc(8px / 2) / calc(4px + 2px)}#longhand{border-radius:8px;border-top-left-radius:calc(8px / 2)}#variable{--r:calc(8px + 2px);border-radius:8px;border-radius:var(--r)}#malformed{border-radius:8px;border-radius:calc();border-radius:unknown(8px);border-radius:8px / / 8px}#malformed-longhand{border-radius:8px;border-top-left-radius:calc()}",
        "<div id=spaces></div><div id=division></div><div id=axes></div><div id=longhand></div><div id=variable></div><div id=malformed></div><div id=malformed-longhand></div>",
    );
    for (id, radius) in [("spaces", 10.0), ("division", 4.0), ("variable", 10.0)] {
        assert_eq!(at(&doc, &styles, id).circular_radius(), Some(radius), "{id}");
    }
    for id in ["axes", "longhand"] {
        assert_eq!(at(&doc, &styles, id).circular_radius(), None, "{id}");
    }
    assert_eq!(at(&doc, &styles, "spaces").border_radius, [const { Some(Length::Px(10.0)) }; 4]);
    assert_eq!(at(&doc, &styles, "longhand").border_radius,
        [Some(Length::Px(4.0)), Some(Length::Px(8.0)), Some(Length::Px(8.0)), Some(Length::Px(8.0))]);
    for id in ["malformed", "malformed-longhand"] {
        assert_eq!(at(&doc, &styles, id).circular_radius(), Some(8.0), "{id}");
    }
    assert!(radii("calc(8px / 2", false).is_none());
    assert!(radii("calc(8px / 2))", false).is_none());
    assert_eq!(radii(&"calc(".repeat(9), false), Some([const { (None, None) }; 4]), "Depth refusal remains unavailable");
}


#[test]
fn css_radius_calculated_percentage_winners_keep_unavailable_reference_state() {
    for value in ["calc(50% + 8px)", "calc(-50% + 8px)", "calc(0% + 8px)",
        "calc(50% - 50% + 8px)", "calc(0 * 50% + 8px)", "calc(1em + 0%)"] {
        assert!(valid("border-radius", value), "{value}: specified grammar stays admitted");
        assert_eq!(radii(value, false), Some([const { (None, None) }; 4]), "{value}");
        let (doc, styles)=computed(&format!("#direct{{border-radius:8px;border-radius:{value}}}#variable{{--r:{value};border-radius:8px;border-radius:var(--r)}}#corner{{border-radius:8px;border-top-left-radius:{value}}}#important{{border-radius:{value}!important;border-radius:8px}}#parent{{border-radius:{value}}}#child{{border-radius:inherit}}"),
            "<div id=direct></div><div id=variable></div><div id=corner></div><div id=important></div><div id=parent><div id=child></div></div>");
        for name in ["direct","variable","important","parent","child"] {
            assert_eq!(at(&doc,&styles,name).border_radius,[const { None }; 4],"{name}: {value}");
        }
        assert_eq!(at(&doc,&styles,"corner").border_radius,
            [None,Some(Length::Px(8.0)),Some(Length::Px(8.0)),Some(Length::Px(8.0))],"{value}");
    }
}

#[test]
fn css_radius_absolute_calculations_resolve_fonts_and_clamp_final_range() {
    let (doc,styles)=computed("html{font-size:20px}#font{font-size:24px;border-radius:calc(.5em + .4rem)}#negative{font-size:24px;border-radius:8px;border-radius:calc(2px - 1em)}#parent{border-radius:8px;border-radius:calc(-4px)}#inherited{border-radius:inherit}#literal{border-radius:8px;border-radius:-4px}#viewport{border-radius:8px;border-radius:calc(1vw + 4px)}#invalid{border-radius:8px;border-radius:calc(1% + 4px)}",
        "<div id=font></div><div id=negative></div><div id=parent><div id=inherited></div></div><div id=literal></div><div id=viewport></div><div id=invalid></div>");
    assert_eq!(at(&doc,&styles,"font").border_radius,[const { Some(Length::Px(20.0)) }; 4]);
    for name in ["negative","parent","inherited"] {
        assert_eq!(at(&doc,&styles,name).border_radius,[const { Some(Length::Px(0.0)) }; 4],"{name}");
    }
    assert_eq!(at(&doc,&styles,"literal").circular_radius(),Some(8.0));
    // Without a window its units have no size, and percentages need the box.
    for name in ["viewport","invalid"] {
        assert_eq!(at(&doc,&styles,name).border_radius,[const { None }; 4],"{name}: preserve existing capability refusal");
    }
    assert!(!valid("border-radius","-4px"));
    assert!(valid("border-radius","calc(-4px)"));
}

#[test]
fn css_radius_equivalent_axes_compute_fonts_and_inherit_absolute_values() {
    let(doc,styles)=computed(
        "html{font-size:20px}#em{font-size:16px;border-radius:1em / 16px}#rem{font-size:24px;border-radius:.8rem / 16px}#calc{border-radius:calc(.5em + .3rem) / calc(8px + 8px)}#parent{font-size:24px;border-radius:1em / 24px}#child{font-size:12px;border-radius:inherit}#zero{font-size:16px;border-radius:calc(1px - 1em) / calc(-8px)}",
        "<div id=em></div><div id=rem></div><div id=calc></div><div id=parent><div id=child></div></div><div id=zero></div>");
    for(name,radius)in[("em",16.0),("rem",16.0),("calc",16.0),("parent",24.0),("child",24.0),("zero",0.0)] {
        assert_eq!(at(&doc,&styles,name).border_radius,std::array::from_fn(|_| Some(Length::Px(radius))),"{name}");
    }
}

#[test]
fn css_radius_equivalent_corner_axes_preserve_precedence_and_unavailable_winners() {
    let(doc,styles)=computed(
        "html{font-size:20px}#corners{font-size:16px;border-radius:16px;border-top-left-radius:1em 16px;border-top-right-radius:.8rem 16px;border-bottom-right-radius:calc(8px + 8px) 16px;border-bottom-left-radius:16px calc(4px * 4)}#priority{font-size:16px;border-radius:1em / 16px!important;border-radius:4px}#variable{font-size:16px;--axes:1em / 16px;border-radius:var(--axes)}#unequal{font-size:16px;border-radius:8px;border-radius:1em / 8px}#different-font{font-size:24px;border-radius:1em / 16px}#corner{font-size:16px;border-radius:16px;border-top-left-radius:1em 8px}#invalid{border-radius:4px;border-radius:-1px / 16px}",
        "<div id=corners></div><div id=priority></div><div id=variable></div><div id=unequal></div><div id=different-font></div><div id=corner></div><div id=invalid></div>");
    for name in ["corners","priority","variable"] {
        assert_eq!(at(&doc,&styles,name).circular_radius(),Some(16.0),"{name}");
    }
    for name in ["unequal","different-font"] {assert_eq!(at(&doc,&styles,name).border_radius,[const { None }; 4],"{name}");}
    assert_eq!(at(&doc,&styles,"corner").border_radius,[None,Some(Length::Px(16.0)),Some(Length::Px(16.0)),Some(Length::Px(16.0))]);
    assert_eq!(at(&doc,&styles,"invalid").circular_radius(),Some(4.0));
}

#[test]
fn css_radius_axis_equivalence_never_comes_from_coordinate_saturation() {
    assert_eq!(Length::Em(10_000.0).resolve(0.0,100.0,20.0),Some(100_000.0));
    assert_eq!(Length::Em(5_000.0).resolve(0.0,100.0,20.0),Some(100_000.0));
    let(doc,styles)=computed(
        "html{font-size:20px}#different{font-size:100px;border-radius:10000em / 5000em}#same{font-size:100px;border-radius:10000em / 10000em}#within{font-size:100px;border-radius:99em / 9900px}#percent{border-radius:calc(0% + 16px) / 16px}#viewport{border-radius:calc(1vw + 16px) / 16px}",
        "<div id=different></div><div id=same></div><div id=within></div><div id=percent></div><div id=viewport></div>");
    assert_eq!(at(&doc,&styles,"same").circular_radius(),Some(100_000.0));
    assert_eq!(at(&doc,&styles,"within").circular_radius(),Some(9_900.0));
    for name in ["different","percent","viewport"] {assert_eq!(at(&doc,&styles,name).border_radius,[const { None }; 4],"{name}");}
}
