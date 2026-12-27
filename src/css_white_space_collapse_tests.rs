//! Original standalone collapse-component cascade witnesses.
use super::*;

const MODES: [(&str, WhiteSpace, WhiteSpace); 4] = [
    ("collapse", WhiteSpace::Normal, WhiteSpace::NoWrap),
    ("preserve", WhiteSpace::PreWrap, WhiteSpace::Pre),
    ("preserve-breaks", WhiteSpace::PreLine, WhiteSpace::PreLineNoWrap),
    ("break-spaces", WhiteSpace::BreakSpaces, WhiteSpace::BreakSpacesNoWrap),
];
fn node(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&n| doc.attr(n,"id")==Some(name)).unwrap()
}
fn document(sheet: &str, parent: &str, child: &str) -> Document {
    crate::html::parse(&format!(r#"<style>{sheet}</style><div id=parent style="white-space:{parent}"><span id=target style="{child}">a  b</span></div>"#))
}
fn check(parent: &str, child: &str, expected: WhiteSpace) {
    let doc=document("",parent,&format!("font-size:23px;width:31px;text-align:right;{child}"));
    let styles=compute(&doc,&HashMap::new()); let style=&styles[node(&doc,"target")];
    assert_eq!(style.white_space,expected,"{parent}/{child}");
    assert_eq!(style.font_size,23.0); assert_eq!(style.width,Length::Px(31.0));
    assert_eq!(style.align,Align::Right);
}
#[test]
fn white_space_collapse_literals_and_variables_keep_both_wrap_contexts() {
    for (value,wrap,nowrap) in MODES {
        for (seed,expected) in [("normal",wrap),("nowrap",nowrap)] {
            for source in [format!("white-space-collapse:{value}"),
                format!("--value:{value};white-space-collapse:var(--value)"),
                format!("white-space-collapse:{}",value.to_ascii_uppercase())] {
                check("pre-line",&format!("white-space:{seed};{source}"),expected);
            }
        }
    }
}
#[test]
fn white_space_collapse_defaulting_inherits_only_collapse_not_parent_wrap() {
    for (value,wrap,nowrap) in MODES {
        for parent_wrap in ["wrap","nowrap"] {
            let parent=format!("{value} {parent_wrap}");
            for (seed,inherited,initial) in [("normal",wrap,WhiteSpace::Normal),("pre",nowrap,WhiteSpace::NoWrap)] {
                for (wide,expected) in [("inherit",inherited),("unset",inherited),("initial",initial)] {
                    check(&parent,&format!("white-space:{seed};white-space-collapse:{wide}"),expected);
                    check(&parent,&format!("white-space:{seed};white-space-collapse:var(--missing,{wide})"),expected);
                }
            }
        }
    }
    let doc=crate::html::parse("<html style='white-space:pre;white-space-collapse:inherit'>x</html>");
    let styles=compute(&doc,&HashMap::new());
    let root=(0..doc.nodes.len()).find(|&n|matches!(&doc.nodes[n].kind,NodeKind::Element{tag,..} if tag=="html")).unwrap();
    assert_eq!(styles[root].white_space,WhiteSpace::NoWrap);
}
#[test]
fn white_space_collapse_invalid_literals_and_variable_winners_are_distinct() {
    for invalid in ["discard","preserve-spaces","normal","nowrap","none","preserve nowrap",
        "preserve preserve","12","'preserve'","preserve\u{00a0}"] {
        check("pre",&format!("white-space:nowrap;white-space-collapse:{invalid}"),WhiteSpace::NoWrap);
        check("pre",&format!("white-space:nowrap;--value:{invalid};white-space-collapse:var(--value)"),WhiteSpace::Pre);
        assert!(inline_declaration_names(&format!("white-space-collapse:{invalid}"),&["white-space-collapse"],None).unwrap().is_empty());
    }
    check("pre","white-space:nowrap;white-space-collapse:collapse;white-space-collapse:var(--missing)",WhiteSpace::Pre);
    check("pre","white-space:nowrap;white-space-collapse:collapse!important;white-space-collapse:var(--missing)",WhiteSpace::NoWrap);
}
#[test]
fn white_space_collapse_shorthand_order_and_importance_keep_component_winners() {
    for (source,expected) in [
        ("white-space:pre;white-space-collapse:collapse",WhiteSpace::NoWrap),
        ("white-space-collapse:collapse;white-space:pre",WhiteSpace::Pre),
        ("white-space-collapse:preserve!important;white-space:nowrap",WhiteSpace::Pre),
        ("white-space:normal!important;white-space-collapse:preserve",WhiteSpace::Normal),
        ("white-space:normal!important;white-space-collapse:preserve!important",WhiteSpace::PreWrap),
        ("white-space-collapse:preserve!important;white-space:nowrap!important",WhiteSpace::NoWrap),
    ] { check("break-spaces",source,expected); }
    let doc=document("#target{white-space-collapse:preserve!important}","normal","white-space:nowrap");
    assert_eq!(compute(&doc,&HashMap::new())[node(&doc,"target")].white_space,WhiteSpace::Pre);
}
#[test]
fn white_space_collapse_authored_parser_keeps_case_priority_and_rejects_candidates() {
    let source="WHITE-SPACE-COLLAPSE:PrEsErVe !important;white-space-collapse:discard;white-space-collapse:preserve-spaces";
    let (mut work,mut copies)=(8*1024*1024,8*1024*1024);
    assert_eq!(inline_text_declarations(source,&["white-space-collapse"],&mut CssBudget::new(&mut work,&mut copies)).unwrap(),
        vec![("white-space-collapse".into(),"PrEsErVe".into(),true)]);
    assert_eq!(inline_declaration_names(source,&["white-space-collapse"],None).unwrap(),vec!["white-space-collapse"]);
}
#[test]
fn white_space_collapse_warm_sheet_custom_mutation_updates_component_only() {
    let mut doc=document("#target{white-space-collapse:var(--collapse)}","nowrap","--collapse:collapse");
    let first=compute_with_environment_and_properties_cached(&doc,&HashMap::new(),None,None,None);
    let n=node(&doc,"target"); assert_eq!(first.styles[n].white_space,WhiteSpace::NoWrap);
    let NodeKind::Element{attrs,..}=&mut doc.nodes[n].kind else {panic!("element")};
    attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="--collapse:preserve-breaks".into();
    let next=compute_with_environment_and_properties_cached(&doc,&HashMap::new(),None,None,first.stylesheet_cache.as_ref());
    assert_eq!(next.styles[n].white_space,WhiteSpace::PreLineNoWrap);
    assert!(first.stylesheet_cache.as_ref().unwrap().shares_rules(next.stylesheet_cache.as_ref().unwrap()));
}
#[test]
fn white_space_collapse_authored_work_copy_refusals_allow_fresh_recovery() {
    let source="white-space-collapse:var(--missing,preserve)";
    for (mut work,mut copies) in [(0,usize::MAX),(usize::MAX,0)] {
        assert!(inline_text_declarations(source,&["white-space-collapse"],&mut CssBudget::new(&mut work,&mut copies)).is_err());
    }
    let (mut work,mut copies)=(8*1024*1024,8*1024*1024);
    assert_eq!(inline_text_declarations(source,&["white-space-collapse"],&mut CssBudget::new(&mut work,&mut copies)).unwrap().len(),1);
}

#[test]
fn white_space_collapse_css_whitespace_is_not_nonbreaking_space() {
    for source in ["preserve\u{00a0}","\u{00a0}preserve","preserve\u{00a0}!important"] {
        check("pre",&format!("white-space:nowrap;white-space-collapse:{source}"),WhiteSpace::NoWrap);
        // The sign of a priority cannot stand in the fallback of a variable.
        let fallback=if source.contains('!') {WhiteSpace::NoWrap} else {WhiteSpace::Pre};
        check("pre",&format!("white-space:nowrap;white-space-collapse:var(--missing,{source})"),fallback);
    }
    check("normal","white-space:nowrap;white-space-collapse: \t preserve \r\n\u{c}",WhiteSpace::Pre);
    assert!(inline_declaration_names("white-space-collapse\u{00a0}:preserve",&["white-space-collapse"],None).unwrap().is_empty());
}
