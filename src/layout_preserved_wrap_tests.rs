//! Original horizontal preserved-word and whitespace wrapping fixtures.
use super::*;
fn page(text:&str, mode:&str, width:i32)->Layout {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};width:{width}px;tab-size:19px}}</style><body>{text}</body>"));
 build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new())
}
fn run<'a>(p:&'a Layout,text:&str)->&'a TextRun {p.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}: {:?}",p.runs.iter().map(|r|(&r.text,r.x,r.y)).collect::<Vec<_>>()))}
fn advance()->i32 {run(&page("a","pre",400),"a").width()}
fn plain(p:&Layout)->String {p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn preserved_wrap_does_not_break_unbroken_words_to_fit() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("abcdef",mode,2*a);assert_eq!(run(&p,"abcdef").width(),6*a);assert_eq!(p.runs.len(),1);assert_eq!(run(&p,"abcdef").y,0);}
}
#[test]
fn preserved_wrap_moves_the_next_word_at_preserved_spaces() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("aa bb",mode,4*a);assert_eq!(run(&p,"aa").y,0);assert_eq!(run(&p,"bb").y,20);assert_eq!(run(&p,"bb").x,0);assert_eq!(plain(&p),"aa bb");}
}
#[test]
fn preserved_wrap_pre_wrap_keeps_the_space_sequence_together() {
 let a=advance();let p=page("a   b","pre-wrap",2*a);assert_eq!(run(&p,"   ").y,run(&p,"a").y);assert_eq!(run(&p,"b").y,20);assert_eq!(plain(&p),"a   b");
 let p=page("a   b","break-spaces",2*a);assert_eq!(run(&p,"b").y,40);let spaces:Vec<_>=p.runs.iter().filter(|r|r.text.chars().all(|c|c==' ')).collect();assert_eq!(spaces.len(),2);assert_eq!(spaces[0].y,0);assert_eq!(spaces[1].y,20);assert_eq!(plain(&p),"a   b");
}
#[test]
fn preserved_wrap_first_space_stays_after_an_overflowing_word() {
 let a=advance();let p=page("abc  z","break-spaces",2*a);assert_eq!(run(&p,"abc").y,0);let spaces:Vec<_>=p.runs.iter().filter(|r|r.text==" ").collect();assert_eq!(spaces.len(),2);assert_eq!(spaces[0].y,0);assert_eq!(spaces[1].y,20);assert_eq!(run(&p,"z").y,20);
}
#[test]
fn preserved_wrap_tabs_use_the_new_line_origin_after_a_wrap() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("a\tbb",mode,3*a);assert_eq!(run(&p,"\t").x,a);assert_eq!(run(&p,"\t").width(),19-a);assert_eq!(run(&p,"bb").y,20);assert_eq!(plain(&p),"a\tbb");}
 let p=page("a \tb","break-spaces",2*a);let tab=run(&p,"\t");assert_eq!(tab.y,20);assert_eq!(tab.x,0);assert_eq!(tab.width(),19);assert_eq!(run(&p,"b").y,40);
}
#[test]
fn preserved_wrap_boundaries_survive_inline_nodes_without_creating_new_ones() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("aa<span> </span><span>bb</span>",mode,4*a);assert_eq!(run(&p,"bb").y,20);let p=page("ab<span>cd</span>",mode,2*a);assert_eq!(run(&p,"ab").y,run(&p,"cd").y);assert_eq!(plain(&p),"abcd");}
 let p=page("a <span>  </span>b","pre-wrap",2*a);assert_eq!(run(&p,"  ").y,0);assert_eq!(run(&p,"b").y,20);
}
#[test]
fn preserved_wrap_forced_breaks_and_pre_controls_remain_intact() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("abc\ndef",mode,a);assert_eq!(run(&p,"def").y,20);assert_eq!(plain(&p),"abc\ndef");}
 let p=page("aa bb","pre",a);assert_eq!(run(&p,"aa bb").y,0);assert_eq!(p.runs.len(),1);
}
#[test]
fn preserved_wrap_storage_chunks_do_not_create_soft_breaks_or_expand_tabs() {
 let text="a".repeat(9000);let p=page(&text,"pre-wrap",8);assert_eq!(p.runs.len(),3);assert!(p.runs.iter().all(|r|r.y==0 && r.text.len()<=4096));assert_eq!(plain(&p),text);
 let p=page("a\tb","break-spaces",1);assert!(p.runs.len()<=3);assert_eq!(plain(&p),"a\tb");
}
