//! Original matching and cascade witnesses for scoped/relational selectors.
use super::*;
fn id(doc:&Document,name:&str)->usize{(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(name)).unwrap()}
fn doc(sheet:&str,body:&str)->Document{crate::html::parse(&format!("<!doctype html><html id=root><head><style>{sheet}</style></head><body>{body}</body></html>"))}
fn selected(doc:&Document,source:&str,names:&[&str])->Vec<usize>{let mut work=usize::MAX;query_all(doc,source,&names.iter().map(|n|id(doc,n)).collect::<Vec<_>>(),None,&mut work).unwrap()}
#[test]
fn relational_descendants_children_and_sibling_paths_match_actual_anchors(){
    let d=doc("", "<section id=a><div><span class=hit></span></div></section><section id=b><span class=hit></span></section><section id=c></section><aside id=d><b class=deep></b></aside><aside id=e></aside>");
    for (selector,wanted) in [("section:has(.hit)",vec!["a","b"]),("section:has(> .hit)",vec!["b"]),("section:has(+ aside > .deep)",vec!["c"]),("section:has(~ aside .deep)",vec!["a","b","c"]),("section:has(+ section + aside > b)",vec!["b"]),("section:not(:has(.hit))",vec!["c"]),("section:has(.missing, >span.hit)",vec!["b"]) ] {
        assert_eq!(selected(&d,selector,&["a","b","c","d","e"]),wanted.iter().map(|n|id(&d,n)).collect::<Vec<_>>(),"{selector}");
    }
}
#[test]
fn relational_constraints_do_not_escape_to_unrelated_ancestors_or_other_branches(){
    let d=doc("", "<div id=outside class=ancestor><section id=a><span class=hit></span></section></div><section id=b><div class=ancestor><span class=hit></span></div></section><section id=c></section>");
    assert_eq!(selected(&d,"section:has(.ancestor .hit)",&["a","b","c"]),vec![id(&d,"b")]);
    assert_eq!(selected(&d,"section:has(.hit):has(>span)",&["a","b","c"]),vec![id(&d,"a")]);
    assert!(selected(&d,"section:has(> .ancestor + .hit)",&["a","b","c"]).is_empty());
}
#[test]
fn relational_lists_are_strict_with_contextual_forgiving_groups(){
    for source in [":has()",":has( )",":has(>)",":has(.x,)",":has(.x,:unknown)",":has(:has(.x))",":has(:not(:has(.x)))",":has(::before)",":has(> ::after)"] {
        assert!(!valid_query_selector(source),"{source}");
        let mut rules=Vec::new();parse_sheet(&format!(".safe,{source}{{width:17px}}"),&mut rules);assert!(rules.is_empty(),"{source}");
    }
    for source in [":has(:is(:has(.x),.ok))",":is(:has(:unknown),.safe)",":has(:where(::before,.ok))",":has(:not(.x))"]{assert!(valid_query_selector(source),"{source}");}
    let d=doc("", "<div id=a><span class=ok></span></div><div id=b></div>");
    assert_eq!(selected(&d,":has(:is(:has(.x),.ok))",&["a","b"]),vec![id(&d,"a")]);
}
#[test]
fn relational_specificity_uses_maximum_argument_and_where_stays_zero(){
    assert_eq!(parse_selector("div:has(.x,#missing)").unwrap().specificity,(1,0,1));
    assert_eq!(parse_selector("div:where(:has(#missing,.x))").unwrap().specificity,(0,0,1));
    let d=doc("div:has(.x,#missing){width:37px} div:has(.x){width:12px}","<div id=a><span class=x></span></div>");
    assert_eq!(compute(&d,&HashMap::new())[id(&d,"a")].width,Length::Px(37.0));
}
#[test]
fn scope_defaults_to_document_element_for_styles_and_queries(){
    let d=doc(":scope {width:37px} body:scope {width:55px}","<div id=a></div>");
    assert_eq!(selected(&d,":scope",&["root","a"]),vec![id(&d,"root")]);
    assert_eq!(compute(&d,&HashMap::new())[id(&d,"root")].width,Length::Px(37.0));
}
#[test]
fn relational_hover_dependency_is_retained_inside_groups(){
    for source in ["section:has(a:hover)","section:not(:has(:is(a:hover,.x)))",":where(section:has(+ a:hover))"]{assert!(parse_selector(source).unwrap().depends_on_hover(),"{source}");}
    assert!(!parse_selector("section:has(a:checked)").unwrap().depends_on_hover());
}
#[test]
fn relational_matching_exhaustion_is_never_a_successful_negation(){
    let d=doc("",&format!("<div id=a>{}</div>","<span></span>".repeat(50)));
    let mut parents=vec![None;d.nodes.len()];let mut slots=vec![0;d.nodes.len()];
    for (parent,node) in d.nodes.iter().enumerate(){for (slot,&child) in node.children.iter().enumerate(){parents[child]=Some(parent);slots[child]=slot;}}
    let syntax=selector_groups::query_cost(":not(:has(.missing))").0;
    let mut work=syntax+30;let mut copies=usize::MAX;
    assert!(query_scoped_with_topology(&d,":not(:has(.missing))",vec![id(&d,"a")],None,&mut work,&parents,&slots,false,&mut copies,Some(id(&d,"a"))).is_err());
    let mut work=usize::MAX;
    assert_eq!(query_scoped_with_topology(&d,":not(:has(.missing))",vec![id(&d,"a")],None,&mut work,&parents,&slots,false,&mut copies,Some(id(&d,"a"))).unwrap(),vec![id(&d,"a")]);
}

#[test]
fn relational_selectors_do_not_cross_template_content_ownership(){
    let d=doc("#outer:has(.secret){width:91px}","<div id=outer><template id=t><span class=secret></span></template></div>");
    assert!(selected(&d,":has(.secret)",&["outer","t"]).is_empty());
    assert!(selected(&d,"template:has(*)",&["t"]).is_empty());
    assert_eq!(selected(&d,"div:has(>template)",&["outer"]),vec![id(&d,"outer")]);
    assert_eq!(compute(&d,&HashMap::new())[id(&d,"outer")].width,Length::Auto);
}
