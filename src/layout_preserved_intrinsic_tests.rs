//! Original local preferred-line composition controls for preserved text.
use super::*;
fn document(body:&str,mode:&str)->Document {crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};tab-size:19px}}</style><body><span id=box style='display:inline-block'>{body}</span></body>"))}
fn render(doc:&Document)->Layout {build_viewport(doc,600,480,1.0,&HashMap::new(),&HashMap::new())}
fn width(doc:&Document,p:&Layout)->i32 {let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width}
fn measure(body:&str,mode:&str)->i32 {let d=document(body,mode);width(&d,&render(&d))}
fn advance()->i32 {measure("a","pre")}
#[test]
fn preserved_intrinsic_joins_only_first_and_last_lines_with_neighbors() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {for body in ["<span>aaaa\nb</span>c","a<span>b\ncccc</span>","a<span>b\ncccc\nd</span>e"] {assert_eq!(measure(body,mode),4*a,"{mode}/{body}");}}
}
#[test]
fn preserved_intrinsic_keeps_complete_middle_lines_across_nested_and_sibling_inlines() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {for body in ["<span>aaaa\nb</span><em>cc\nd</em>","<span><em>aaaa\nb</em></span>c","<span>aaaa\n</span>b","a<span>\n</span>b"] {let expected=if body.starts_with("a<") {a}else{4*a};assert_eq!(measure(body,mode),expected,"{mode}/{body}");}}
}
#[test]
fn preserved_intrinsic_retains_boundary_spaces_and_fragment_local_tabs() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {assert_eq!(measure("<span>a\nb </span>cc",mode),4*a);assert_eq!(measure("<span>aaaa\nb\t</span>c",mode),4*a);}
}
#[test]
fn preserved_intrinsic_raw_crlf_carries_one_boundary_without_rewriting_dom() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {let mut d=document("<span>MARK</span>b",mode);let n=d.nodes.iter().position(|n|matches!(&n.kind,NodeKind::Text(s) if s=="MARK")).unwrap();d.nodes[n].kind=NodeKind::Text("aaaa\r\nc".into());let p=render(&d);assert_eq!(width(&d,&p),5*a,"a carriage return is a preserved space");assert!(matches!(&d.nodes[n].kind,NodeKind::Text(s) if s=="aaaa\r\nc"));}
}
#[test]
fn preserved_intrinsic_inline_edges_affect_only_first_and_last_fragments() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {assert_eq!(measure(&format!("d<span style='padding-left:{a}px;padding-right:{}px'>aa\nb</span>cc",2*a),mode),5*a);assert_eq!(measure(&format!("d<span style='padding-left:{a}px;padding-right:{}px'>a\nbbbbbb\nc</span>e",2*a),mode),6*a);}
}
#[test]
fn preserved_intrinsic_preserves_collapsed_pending_gap_at_the_first_boundary_only() {
 let a=advance();for mode in ["pre","pre-wrap","break-spaces"] {assert_eq!(measure(&format!("d <span style='white-space:{mode}'>aa\nb</span>c"),"normal"),4*a);assert_eq!(measure(&format!("d <span style='white-space:{mode}'>\naa</span>b"),"normal"),3*a);}
}
#[test]
fn preserved_intrinsic_uses_the_authored_font_line_contributions() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,50.0).unwrap();
 for mode in ["pre","pre-wrap","break-spaces"] {for (body,expected) in [("<span>AA\nA</span>o",font.measure("AA")),("o<span>A\nAA</span>",font.measure("AA")),("o<span>A\nAAAA\nA</span>o",font.measure("AAAA"))] {let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:50px Geometry;white-space:{mode}}}</style><body><span id=box style='display:inline-block'>{body}</span></body>"));let p=build_viewport_with_fonts(&d,600,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),expected,"{mode}/{body}");}}
}
