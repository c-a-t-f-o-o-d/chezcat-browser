// Glyph origins include 1px above the glyph in the explicit 20px line.
//! Original horizontal preserved-word and whitespace wrapping fixtures.
use super::*;
fn page(text:&str, mode:&str, width:i32)->Layout {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};width:{width}px;tab-size:19px}}</style><body>{text}</body>"));
 build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new())
}
struct Fragment { x:i32, y:i32, width:i32 }
impl Fragment {fn width(&self)->i32 {self.width}}
fn run(p:&Layout,text:&str)->Fragment {
 for r in &p.runs {if let Some(byte)=r.text.find(text) {let start=r.text[..byte].chars().count();let end=start+text.chars().count();return Fragment{x:r.x+r.character_x(start),y:r.y,width:r.character_x(end)-r.character_x(start)};}}
 panic!("missing {text:?}")
}
fn point(p:&Layout,mut index:usize)->(i32,i32) {
 for r in &p.runs {let n=r.text.chars().count();if index<n {return(r.x+r.character_x(index),r.y)}index-=n;}
 panic!("missing character {index}")
}
fn advance()->i32 {run(&page("a","pre",400),"a").width()}
fn plain(p:&Layout)->String {p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn preserved_wrap_does_not_break_unbroken_words_to_fit() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("abcdef",mode,2*a);assert_eq!(run(&p,"abcdef").width(),6*a);assert_eq!(p.runs.len(),1);assert_eq!(run(&p,"abcdef").y,1);}
}
#[test]
fn preserved_wrap_moves_the_next_word_at_preserved_spaces() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("aa bb",mode,4*a);assert_eq!(run(&p,"aa").y,1);assert_eq!(run(&p,"bb").y,21);assert_eq!(run(&p,"bb").x,0);assert_eq!(plain(&p),"aa bb");}
}
#[test]
fn preserved_wrap_pre_wrap_keeps_the_space_sequence_together() {
 let a=advance();let p=page("a   b","pre-wrap",2*a);assert_eq!(run(&p,"   ").y,run(&p,"a").y);assert_eq!(run(&p,"b").y,21);assert_eq!(plain(&p),"a   b");
 let p=page("a   b","break-spaces",2*a);assert_eq!(run(&p,"b").y,41);assert_eq!(point(&p,1).1,1);assert_eq!(point(&p,2).1,21);assert_eq!(point(&p,3).1,21);assert_eq!(plain(&p),"a   b");
}
#[test]
fn preserved_wrap_first_space_stays_after_an_overflowing_word() {
 let a=advance();let p=page("abc  z","break-spaces",2*a);assert_eq!(run(&p,"abc").y,1);assert_eq!(point(&p,3).1,1);assert_eq!(point(&p,4).1,21);assert_eq!(run(&p,"z").y,21);
}
#[test]
fn preserved_wrap_tabs_use_the_new_line_origin_after_a_wrap() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("a\tbb",mode,3*a);assert_eq!(run(&p,"\t").x,a);assert_eq!(run(&p,"\t").width(),19-a);assert_eq!(run(&p,"bb").y,21);assert_eq!(plain(&p),"a\tbb");}
 let p=page("a \tb","break-spaces",2*a);let tab=run(&p,"\t");assert_eq!(tab.y,21);assert_eq!(tab.x,0);assert_eq!(tab.width(),19);assert_eq!(run(&p,"b").y,41);
}
#[test]
fn preserved_wrap_boundaries_survive_inline_nodes_without_creating_new_ones() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("aa<span> </span><span>bb</span>",mode,4*a);assert_eq!(run(&p,"bb").y,21);let p=page("ab<span>cd</span>",mode,2*a);assert_eq!(run(&p,"ab").y,run(&p,"cd").y);assert_eq!(plain(&p),"abcd");}
 let p=page("a <span>  </span>b","pre-wrap",2*a);assert_eq!(run(&p,"  ").y,1);assert_eq!(run(&p,"b").y,21);
}
#[test]
fn preserved_wrap_forced_breaks_and_pre_controls_remain_intact() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("abc\ndef",mode,a);assert_eq!(run(&p,"def").y,21);assert_eq!(plain(&p),"abc\ndef");}
 let p=page("aa bb","pre",a);assert_eq!(run(&p,"aa bb").y,1);assert_eq!(p.runs.len(),1);
}
#[test]
fn preserved_wrap_storage_chunks_do_not_create_soft_breaks_or_expand_tabs() {
 let text="a".repeat(9000);let p=page(&text,"pre-wrap",8);assert_eq!(p.runs.len(),3);assert!(p.runs.iter().all(|r|r.y==1 && r.text.len()<=4096));assert_eq!(plain(&p),text);
 let p=page("a\tb","break-spaces",1);assert!(p.runs.len()<=3);assert_eq!(plain(&p),"a\tb");
}

#[test]
fn preserved_wrap_normal_text_consumes_the_prior_space_opportunity() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("a <span style='white-space:normal'>b</span>c",mode,3*a);assert_eq!(run(&p,"b").y,1);assert_eq!(run(&p,"c").y,1);assert_eq!(plain(&p),"a bc");let p=page("a <span style='white-space:normal'></span>bb",mode,3*a);assert_eq!(run(&p,"bb").y,21);}
}
#[test]
fn preserved_wrap_fractional_font_spaces_fit_the_actual_shaped_batch() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();let width=font.measure("   ");assert!(width<3*font.measure(" "));
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px;white-space:break-spaces;width:{width}px}}</style><body>    </body>"));
 let p=build_viewport_with_fonts(&doc,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(run(&p,"   ").y,1);assert_eq!(run(&p,"   ").width(),width);assert_eq!(point(&p,3).1,1+font.line_height().max(20));assert_eq!(plain(&p),"    ");
}
#[test]
fn preserved_wrap_mixed_non_ascii_fragments_retain_legacy_character_wrapping() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {let p=page("abcdef\u{e9}",mode,2*a);assert!(p.runs.iter().any(|r|r.y>0));assert_eq!(plain(&p),"abcdef\u{e9}");}
}

#[test]
fn preserved_wrap_collapsed_whitespace_does_not_erase_a_preserved_opportunity() {
 let a=advance();for mode in ["pre-wrap","break-spaces"] {for collapsed in ["normal","nowrap"] {let p=page(&format!("a <span style='white-space:{collapsed}'> </span>bb"),mode,3*a);assert_eq!(run(&p,"bb").y,21,"{mode}/{collapsed}");}}
}

#[test]
fn preserved_wrap_keeps_font_rounding_continuous_until_a_real_line_boundary() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();let width=font.measure("A o");assert_eq!(width,25);
 for (text,one_run) in [("A o",true),("A o A",false)] {for mode in ["pre-wrap","break-spaces"] {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px;white-space:{mode};width:{width}px}}</style><body>{text}</body>"));
 let p=build_viewport_with_fonts(&doc,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);
 assert_eq!(point(&p,0).1,point(&p,2).1,"{mode}/{text}");assert_eq!(run(&p,"A o").width(),width);if one_run {assert_eq!(p.runs.len(),1)} else {assert!(point(&p,4).1>point(&p,0).1)}assert_eq!(plain(&p),text);
 }}
}

#[test]
fn preserved_wrap_word_preview_keeps_the_existing_character_ceiling() {
 let limit=crate::text::MAX_SHAPED_CHARACTERS;let word="a".repeat(limit+32);
 let width=preserved_word_preview(&word,None,8,crate::text::Pen::default(),17*8,17,||true).unwrap();assert_eq!(width,(limit as i32)*8);
}
#[test]
fn preserved_wrap_word_preview_observes_cancellation_before_emission() {
 let word="a".repeat(8192);let mut observations=0;
 let result=preserved_word_preview(&word,None,8,crate::text::Pen::default(),0,0,||{observations+=1;observations<2});assert_eq!(result,None);assert_eq!(observations,2);
}
