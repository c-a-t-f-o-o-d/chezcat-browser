//! Original collapsed-to-preserved gap transition fixtures.
use super::*;
fn document(body:&str)->Document{crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:nowrap}}</style><body>{body}</body>"))}
fn layout(d:&Document)->Layout{build_viewport(d,400,480,1.0,&HashMap::new(),&HashMap::new())}
fn run<'a>(p:&'a Layout,text:&str)->&'a TextRun{p.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}"))}
fn plain(p:&Layout)->String{p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn preserved_gap_transition_keeps_the_collapsed_owner_metric_before_preserved_word(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {let d=document(&format!("<span style='font-size:32px'>a </span><span style='font-size:8px;white-space:{mode}'>b</span>"));let p=layout(&d);assert_eq!(run(&p,"b").x-run(&p,"a").x,2*run(&p,"a").width(),"{mode}");assert_eq!(plain(&p),"a b");}
}
#[test]
fn preserved_gap_transition_keeps_distinct_preserved_spaces_and_tab_origin(){
 for mode in ["pre","pre-wrap","break-spaces"] {
 let d=document(&format!("<span style='font-size:32px'>a </span><span style='font-size:8px;white-space:{mode}'> b</span>"));let p=layout(&d);assert_eq!(run(&p," b").x,48);assert_eq!(plain(&p),"a  b");
 let d=document(&format!("<span style='font-size:32px'>a </span><span style='font-size:8px;white-space:{mode};tab-size:40px'>\tb</span>"));let p=layout(&d);assert_eq!(run(&p,"\t").x,48);assert_eq!(run(&p,"b").x,80);assert_eq!(plain(&p),"a \tb");
 }
}
#[test]
fn preserved_gap_empty_raw_text_does_not_consume_pending_collapsed_metric(){
 let mut d=document("<span style='font-size:32px'>a </span><span style='white-space:pre'>X</span><span style='font-size:8px'>b</span>");let n=d.nodes.iter().position(|n|matches!(&n.kind,NodeKind::Text(s) if s=="X")).unwrap();d.nodes[n].kind=NodeKind::Text(String::new().into());let p=layout(&d);assert_eq!(run(&p,"b").x,48);assert_eq!(plain(&p),"a b");assert!(matches!(&d.nodes[n].kind,NodeKind::Text(s) if s.is_empty()));
}
#[test]
fn preserved_gap_transition_leading_forced_break_trims_without_rewriting_dom(){
 for mode in ["pre","pre-wrap","break-spaces"] {let d=document(&format!("<span style='font-size:32px'>a </span><span style='font-size:8px;white-space:{mode}'>\nb</span>"));let p=layout(&d);assert_eq!(run(&p,"b").x,0);assert!(run(&p,"b").y>run(&p,"a").y);assert_eq!(plain(&p),"a\nb");assert!(d.nodes.iter().any(|n|matches!(&n.kind,NodeKind::Text(s) if s=="\nb")));}
}
#[test]
fn preserved_gap_transition_intrinsic_shrink_to_fit_matches_actual_endpoints(){
 for mode in ["pre","pre-wrap","break-spaces"] {let d=document(&format!("<span id=box style='display:inline-block'><span style='font-size:32px'>a </span><span style='font-size:8px;white-space:{mode}'>b</span></span>"));let p=layout(&d);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(r.width,54);assert_eq!(run(&p,"b").x+run(&p,"b").width()-r.x,r.width,"{mode}");}
}
#[test]
fn preserved_gap_transition_native_font_and_link_geometry_use_owner_advance(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,32.0).unwrap();let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry;white-space:nowrap}</style><body><span style='font-size:32px'>A </span><a href='preserved-gap-destination' style='font-size:8px;white-space:pre'>o</a></body>");let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let a=run(&p,"A");let b=run(&p,"o");assert_eq!(b.x-a.x-a.width(),font.measure(" "));assert_eq!(p.link_at(b.x+1,b.y+1),Some("preserved-gap-destination"));assert_eq!(plain(&p),"A o");
}
