//! Original local intrinsic-space fixtures with original fallback metrics.
use super::*;
fn page(body:&str,mode:&str)->(Document,Layout) {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode}}}</style><body>{body}</body>"));
 let page=build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new());(doc,page)
}
fn width(text:&str,mode:&str,narrow:bool)->i32 {
 let (doc,p)=page(&format!("<div style='width:{}px'><span id=box style='display:inline-block'>{text}</span></div>",if narrow {1}else{350}),mode);
 let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width
}
fn advance()->i32 {let (_,p)=page("a","normal");p.runs.iter().find(|r|r.text=="a").unwrap().width()}
#[test]
fn break_spaces_minimum_keeps_the_space_before_each_opportunity() {
 let a=advance();assert_eq!(width("a   b","break-spaces",true),2*a);assert_eq!(width("a   b","pre-wrap",true),a);assert_eq!(width("aa bb","break-spaces",true),3*a);
}
#[test]
fn break_spaces_terminal_and_space_only_fragments_contribute_minimum_width() {
 let a=advance();assert_eq!(width("aa   ","break-spaces",true),3*a);assert_eq!(width("   ","break-spaces",true),a);assert_eq!(width("   aa","break-spaces",true),2*a);
}
#[test]
fn break_spaces_preserves_pre_maximum_and_forced_line_metrics() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {assert_eq!(width("a   b",mode,false),5*a, "{mode}");}
 assert_eq!(width("aa \nb", "break-spaces",true),3*a);
}
#[test]
fn break_spaces_minimum_tab_uses_its_own_fragment_line_start() {
 let (_,control)=page("a","normal");let a=control.runs.iter().find(|r|r.text=="a").unwrap().width();
 let (doc,p)=page("<div style='width:1px'><span id=box style='display:inline-block;tab-size:19px'>a a\tb</span></div>","break-spaces");let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[n].unwrap().width,(2*a).max(19));
}
#[test]
fn break_spaces_mode_is_distinct_and_inherits_through_variables() {
 for value in ["break-spaces","var(--space)"] {
 let doc=crate::html::parse(&format!("<div style='--space:break-spaces;white-space:{value}'><span id=child>x</span></div>"));let styles=css::compute(&doc,&HashMap::new());let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("child")).unwrap();assert_eq!(styles[n].white_space,WhiteSpace::BreakSpaces);
 }
}
