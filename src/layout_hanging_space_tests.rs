//! Original local horizontal trailing-whitespace alignment controls.
use super::*;
fn page(body:&str,mode:&str,align:&str,width:i32)->Layout {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};text-align:{align};width:{width}px;tab-size:19px}}</style><body>{body}</body>"));build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new())
}
fn a()->i32 {page("a","pre","left",400).runs[0].width()}
fn point(p:&Layout,needle:&str)->(i32,i32) {for r in &p.runs {if let Some(byte)=r.text.find(needle) {return(r.x+r.character_x(r.text[..byte].chars().count()),r.y)}}panic!("missing {needle:?}")}
fn plain(p:&Layout)->String {p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn hanging_space_pre_wrap_aligns_the_visible_word_and_keeps_text() {
 let a=a();for (align,x) in [("left",0),("center",7*a/2),("right",7*a)] {let p=page("a  ","pre-wrap",align,8*a);assert_eq!(point(&p,"a").0,x);assert_eq!(plain(&p),"a  ");let r=&p.runs[0];assert_eq!(r.character_x(3),3*a);}
}
#[test]
fn hanging_space_pre_and_break_spaces_keep_trailing_advance_in_alignment() {
 let a=a();for mode in ["pre","break-spaces"] {let p=page("a  ",mode,"right",8*a);assert_eq!(point(&p,"a").0,5*a,"{mode}");}
}
#[test]
fn hanging_space_forced_break_keeps_fitting_spaces_and_hangs_only_overflow() {
 let a=a();let p=page("a  \nb","pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,5*a);assert_eq!(point(&p,"b").0,7*a);assert!(point(&p,"b").1>point(&p,"a").1);assert_eq!(plain(&p),"a  \nb");
 let p=page("a  \nb","pre-wrap","right",2*a);assert_eq!(point(&p,"a").0,0);assert_eq!(point(&p,"b").0,a);
}
#[test]
fn hanging_space_soft_wrap_excludes_the_whole_trailing_sequence() {
 let a=a();let p=page("a  bb","pre-wrap","right",4*a);assert_eq!(point(&p,"a").0,3*a);assert_eq!(point(&p,"bb").0,2*a);assert!(point(&p,"bb").1>point(&p,"a").1);assert_eq!(plain(&p),"a  bb");
}
#[test]
fn hanging_space_tabs_use_real_advance_without_expanding_the_text() {
 let a=a();let p=page("a\t","pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,7*a);let tab=p.runs.iter().find(|r|r.text=="\t").unwrap();assert_eq!(tab.width(),19-a);assert_eq!(tab.character_x(1),19-a);assert_eq!(plain(&p),"a\t");
}
#[test]
fn hanging_space_crosses_adjacent_inline_text_but_stops_at_real_end_edges() {
 let a=a();let p=page("a<span> </span><em> </em>","pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,7*a);assert_eq!(plain(&p),"a  ");
 for edge in ["padding-right:3px","border-right:3px solid red"] {let p=page(&format!("<span style='{edge}'>a  </span>"),"pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,5*a-3,"{edge}");}
}
#[test]
fn hanging_space_non_preserved_tail_and_atomic_inline_are_barriers() {
 let a=a();let p=page("a <span style='white-space:pre'> </span>","pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,5*a);
 let p=page("a <span style='display:inline-block;width:8px;height:8px'></span>","pre-wrap","right",8*a);assert_eq!(point(&p,"a").0,6*a-8);
}
