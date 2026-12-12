//! Original whole ASCII word intrinsic minimum and boundary fixtures.
use super::*;
fn page(text:&str,parent:&str,extra:&str,mode:&str)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode}}}#row{{{parent}}}#box{{{extra}}}</style><body><div id=row><div id=box>{text}</div></div></body>"));
 let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());(d,p)
}
fn width(d:&Document,p:&Layout)->i32{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width}
#[test]
fn inline_word_intrinsic_flex_minimum_joins_nested_fragments_and_empty_wrappers(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {for text in ["ab<span>cd</span>ef","ab<span><em>cd</em></span>ef","ab<span></span>cd<!--empty-->ef"] {
 let (d,p)=page(text,"display:flex;width:16px","",mode);assert_eq!(width(&d,&p),72,"{mode}/{text}");assert!(p.runs.iter().all(|r|r.y==0));assert_eq!(p.runs.iter().map(|r|r.width()).sum::<i32>(),72);
 }}
}
#[test]
fn inline_word_intrinsic_grid_minimum_keeps_word_and_explicit_zero_override(){
 for parent in ["display:flex;width:16px","display:grid;grid-template-columns:1fr;width:16px"] {for (rule,expected) in [("",72),("min-width:0",16),("max-width:32px",32)] {
 let (d,p)=page("ab<span>cd</span>ef",parent,rule,"normal");assert_eq!(width(&d,&p),expected,"{parent}/{rule}");assert!(p.runs.iter().all(|r|r.y==0));
 }}
}
#[test]
fn inline_word_intrinsic_real_spaces_breaks_atomic_and_decorated_empty_boundaries(){
 for text in ["ab<span> </span>cd","ab<br>cd","ab<span style='display:inline-block'>cd</span>","ab<span style='padding:0 2px'></span>cd"] {
 let (d,p)=page(text,"display:flex;width:16px","","normal");assert_eq!(width(&d,&p),24,"{text}");
 }
 let (d,p)=page("ab<span style='display:block'>cd</span>","display:flex;width:16px","","normal");assert_eq!(width(&d,&p),24);
}
#[test]
fn inline_word_intrinsic_independent_flex_children_do_not_join(){
 let (d,p)=page("<span>ab</span><span>cd</span>","display:flex;width:16px","display:flex;flex-wrap:wrap","normal");assert_eq!(width(&d,&p),24);
 let (d,p)=page("ab<span>cd</span>","width:16px","","normal");assert_eq!(width(&d,&p),16);assert!(p.runs.iter().all(|r|r.y==0));
}
#[test]
fn inline_word_intrinsic_native_font_and_link_use_combined_fragment_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry}#row{display:flex;width:1px}</style><body><div id=row><div id=box>Ao<a href='word-intrinsic-destination' style='font-size:24px'>Ao</a>Ao</div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),p.runs.iter().map(|r|r.width()).sum::<i32>());let r=&p.runs[1];assert_eq!(p.link_at(r.x+1,r.y+1),Some("word-intrinsic-destination"));assert_eq!(p.runs.last().unwrap().x+p.runs.last().unwrap().width(),width(&d,&p));
}
