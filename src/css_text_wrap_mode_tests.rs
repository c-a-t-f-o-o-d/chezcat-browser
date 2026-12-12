//! Original independent wrap-component cascade witnesses.
use super::*;
const MODES:[(&str,WhiteSpace,WhiteSpace);4]=[
    ("collapse",WhiteSpace::Normal,WhiteSpace::NoWrap),
    ("preserve",WhiteSpace::PreWrap,WhiteSpace::Pre),
    ("preserve-breaks",WhiteSpace::PreLine,WhiteSpace::PreLineNoWrap),
    ("break-spaces",WhiteSpace::BreakSpaces,WhiteSpace::BreakSpacesNoWrap),
];
fn node(d:&Document)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap()}
fn document(sheet:&str,parent:&str,child:&str)->Document {
    crate::html::parse(&format!(r#"<style>{sheet}</style><div style="white-space:{parent}"><span id=target style="{child}">a  b</span></div>"#))
}
fn check(parent:&str,child:&str,expected:WhiteSpace) {
    let d=document("",parent,&format!("font-size:23px;width:31px;text-align:right;{child}"));
    let styles=compute(&d,&HashMap::new());let s=&styles[node(&d)];
    assert_eq!(s.white_space,expected,"{parent}/{child}");assert_eq!(s.font_size,23.0);
    assert_eq!(s.width,Length::Px(31.0));assert_eq!(s.align,Align::Right);
}
#[test]
fn text_wrap_mode_literals_variables_and_case_keep_each_collapse_context() {
    for (collapse,wrap,nowrap) in MODES {for seed in ["wrap","nowrap"] {
        for (mode,expected) in [("wrap",wrap),("nowrap",nowrap)] {
            for source in [format!("text-wrap-mode:{mode}"),format!("--mode:{mode};text-wrap-mode:var(--mode)"),format!("text-wrap-mode:{}",mode.to_ascii_uppercase())] {
                check("normal",&format!("white-space:{collapse} {seed};{source}"),expected);
            }
        }
    }}
}
#[test]
fn text_wrap_mode_defaulting_inherits_only_wrap_not_parent_collapse() {
    for (collapse,wrap,nowrap) in MODES {for seed in ["wrap","nowrap"] {
        for (parent,inherited) in [("normal",wrap),("break-spaces nowrap",nowrap)] {
            for (wide,expected) in [("inherit",inherited),("unset",inherited),("initial",wrap)] {
                check(parent,&format!("white-space:{collapse} {seed};text-wrap-mode:{wide}"),expected);
                check(parent,&format!("white-space:{collapse} {seed};text-wrap-mode:var(--missing,{wide})"),expected);
            }
        }
    }}
    let d=crate::html::parse("<html id=target style='white-space:pre;text-wrap-mode:inherit'>a</html>");
    assert_eq!(compute(&d,&HashMap::new())[node(&d)].white_space,WhiteSpace::PreWrap);
}
#[test]
fn text_wrap_mode_invalid_literals_and_variable_winners_keep_component_defaulting() {
    for invalid in ["auto","balance","stable","pretty","avoid-short-last-line","wrap nowrap","none","12","'wrap'","nowrap\u{00a0}","\u{00a0}nowrap"] {
        check("normal",&format!("white-space:pre;text-wrap-mode:{invalid}"),WhiteSpace::Pre);
        check("normal",&format!("white-space:pre;--mode:{invalid};text-wrap-mode:var(--mode)"),WhiteSpace::PreWrap);
        assert!(inline_declaration_names(&format!("text-wrap-mode:{invalid}"),&["text-wrap-mode"],None).unwrap().is_empty());
    }
    check("normal","white-space:pre;text-wrap-mode:nowrap;text-wrap-mode:var(--missing)",WhiteSpace::PreWrap);
    check("normal","white-space:pre;text-wrap-mode:nowrap!important;text-wrap-mode:var(--missing)",WhiteSpace::Pre);
}
#[test]
fn text_wrap_mode_shorthand_collapse_and_importance_keep_independent_winners() {
    for (source,expected) in [
        ("white-space:pre;text-wrap-mode:wrap",WhiteSpace::PreWrap),
        ("text-wrap-mode:wrap;white-space:pre",WhiteSpace::Pre),
        ("text-wrap-mode:nowrap!important;white-space:pre-wrap",WhiteSpace::Pre),
        ("white-space:pre!important;text-wrap-mode:wrap",WhiteSpace::Pre),
        ("white-space:pre!important;text-wrap-mode:wrap!important",WhiteSpace::PreWrap),
        ("white-space-collapse:break-spaces!important;text-wrap-mode:nowrap",WhiteSpace::BreakSpacesNoWrap),
        ("text-wrap-mode:nowrap;white-space-collapse:break-spaces!important",WhiteSpace::BreakSpacesNoWrap),
        ("white-space:normal;text-wrap-mode:nowrap!important;white-space-collapse:preserve",WhiteSpace::Pre),
    ] {check("normal",source,expected);}
    let d=document("#target{text-wrap-mode:nowrap!important}","normal","white-space:pre-wrap");
    assert_eq!(compute(&d,&HashMap::new())[node(&d)].white_space,WhiteSpace::Pre);
}
#[test]
fn text_wrap_mode_authored_parser_retains_case_priority_and_css_boundaries() {
    let source="TEXT-WRAP-MODE:NoWrAp !important;text-wrap-mode:balance;text-wrap-mode:wrap nowrap";
    let(mut work,mut copies)=(8*1024*1024,8*1024*1024);
    assert_eq!(inline_text_declarations(source,&["text-wrap-mode"],&mut CssBudget::new(&mut work,&mut copies)).unwrap(),vec![("text-wrap-mode".into(),"NoWrAp".into(),true)]);
    assert_eq!(inline_declaration_names(source,&["text-wrap-mode"],None).unwrap(),vec!["text-wrap-mode"]);
    assert!(inline_declaration_names("text-wrap-mode\u{00a0}:nowrap",&["text-wrap-mode"],None).unwrap().is_empty());
    check("normal","white-space:pre-wrap;text-wrap-mode: \t nowrap \r\n\u{c}",WhiteSpace::Pre);
}
#[test]
fn text_wrap_mode_warm_sheet_mutation_preserves_collapse_and_cached_rules() {
    let mut d=document("#target{text-wrap-mode:var(--mode)}","preserve wrap","--mode:wrap");
    let first=compute_with_environment_and_properties_cached(&d,&HashMap::new(),None,None,None);
    let n=node(&d);assert_eq!(first.styles[n].white_space,WhiteSpace::PreWrap);
    let NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else {panic!("element")};
    attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="--mode:nowrap".into();
    let next=compute_with_environment_and_properties_cached(&d,&HashMap::new(),None,None,first.stylesheet_cache.as_ref());
    assert_eq!(next.styles[n].white_space,WhiteSpace::Pre);
    assert!(first.stylesheet_cache.as_ref().unwrap().shares_rules(next.stylesheet_cache.as_ref().unwrap()));
}
#[test]
fn text_wrap_mode_authored_resource_refusals_allow_fresh_recovery() {
    let source="text-wrap-mode:var(--missing,nowrap)";
    for(mut work,mut copies)in[(0,usize::MAX),(usize::MAX,0)] {
        assert!(inline_text_declarations(source,&["text-wrap-mode"],&mut CssBudget::new(&mut work,&mut copies)).is_err());
    }
    let(mut work,mut copies)=(8*1024*1024,8*1024*1024);
    assert_eq!(inline_text_declarations(source,&["text-wrap-mode"],&mut CssBudget::new(&mut work,&mut copies)).unwrap().len(),1);
}
