//! Original parser/cascade fixtures for inherited tab intervals.
use super::*;
fn styles(parent: &str, child: &str) -> (Style, Style) {
    let doc=crate::html::parse(&format!("<style>#p{{{parent}}}#c{{{child}}}</style><div id=p><span id=c>x</span></div>"));
    let s=compute(&doc,&HashMap::new());
    let at=|id| (0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(id)).unwrap();
    (s[at("p")].clone(),s[at("c")].clone())
}
#[test]
fn tab_size_literals_and_variables_are_inherited() {
    for (source,expected) in [("0",TabSize::Spaces(0.0)),("2.5",TabSize::Spaces(2.5)),("18px",TabSize::Length(Length::Px(18.0))),("2pt",TabSize::Length(Length::Px(96.0/36.0)))] {
        for declaration in [format!("tab-size:{source}"),format!("--tab:{source};tab-size:var(--tab)")] {
            let (parent,child)=styles(&declaration,"");assert_eq!(parent.tab_size,expected,"{declaration}");assert_eq!(child.tab_size,expected);
        }
    }
}
#[test]
fn tab_size_wide_and_invalid_values_follow_inherited_cascade() {
    for (source,expected) in [("inherit",3.0),("unset",3.0),("initial",8.0),("var(--missing)",3.0),("var(--bad)",3.0)] {
        let (_,child)=styles("tab-size:3;--bad:-1",&format!("tab-size:5;tab-size:{source}"));assert_eq!(child.tab_size,TabSize::Spaces(expected),"{source}");
    }
    for source in ["-1","-2px","20%","2 px","auto","NaN","inf","1 2","1.","1.e2","1.px"] {
        let (_,child)=styles("tab-size:3",&format!("tab-size:5;tab-size:{source}"));assert_eq!(child.tab_size,TabSize::Spaces(5.0),"{source}");
    }
}
#[test]
fn tab_size_relative_lengths_compute_before_inheritance() {
    let (parent,child)=styles("font-size:20px;tab-size:2em","font-size:10px");assert_eq!(parent.tab_size,TabSize::Length(Length::Px(40.0)));assert_eq!(child.tab_size,parent.tab_size);
    let (_,child)=styles("font-size:20px;tab-size:2","font-size:10px");assert_eq!(child.tab_size,TabSize::Spaces(2.0));
    let (_,child)=styles("font-size:20px","tab-size:2em;font-size:10px");assert_eq!(child.tab_size,TabSize::Length(Length::Px(20.0)));
}
#[test]
fn tab_size_inline_cssom_names_validate_values() {
    for value in ["8","0","2.5","12px","2em","inherit","var(--size)"] { assert_eq!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap(),vec!["tab-size"]); }
    for value in ["-1","20%","auto","2 px"] {assert!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap().is_empty());}
}

#[test]
fn tab_size_css_numeric_tokens_reject_rust_only_spellings() {
 for value in ["1.","1.e2","1.px",".px"] {
  let (_,c)=styles("tab-size:3",&format!("--tab:{value};tab-size:5;tab-size:var(--tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"{value}");
  assert!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap().is_empty());
 }
 for value in [".5","1e2","+2.5"] {let (_,c)=styles("",&format!("tab-size:{value}"));assert!(matches!(c.tab_size,TabSize::Spaces(_)));}
}
