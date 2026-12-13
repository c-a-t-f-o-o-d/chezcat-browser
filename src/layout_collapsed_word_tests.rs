// Glyph origins include 1px above the glyph in the explicit 20px line.
//! Original bounded ASCII word overflow and whitespace opportunity fixtures.
use super::*;
fn page(text:&str,mode:&str,width:i32)->Layout {
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};width:{width}px}}</style><body>{text}</body>"));
 build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())
}
fn run<'a>(p:&'a Layout,text:&str)->&'a TextRun {p.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}"))}
fn plain(p:&Layout)->String {p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn collapsed_word_ascii_letters_and_digits_overflow_without_internal_soft_lines(){
 for mode in ["normal","pre-line","nowrap","preserve-breaks nowrap"] {for word in ["abcdef","123456","a1B2c3"] {
 let p=page(word,mode,16);assert_eq!(p.runs.len(),1,"{mode}/{word}");let r=run(&p,word);assert_eq!((r.x,r.y),(0,1));let control=page(word,mode,400);assert_eq!(r.width(),run(&control,word).width());assert!(r.width()>16);assert_eq!(plain(&p),word);
 }}
}
#[test]
fn collapsed_word_spaces_still_move_a_whole_next_word(){
 for mode in ["normal","pre-line"] {let p=page("ab  abcdef z",mode,32);assert_eq!(run(&p,"ab").y,1);assert_eq!((run(&p,"abcdef").x,run(&p,"abcdef").y),(0,21));assert_eq!((run(&p,"z").x,run(&p,"z").y),(0,41));assert_eq!(plain(&p),"ab abcdef z");}
}
#[test]
fn collapsed_word_pre_line_forced_breaks_and_plaintext_are_preserved(){
 let p=page("abcdef\n\n123456","pre-line",16);assert_eq!(run(&p,"abcdef").y,1);assert_eq!(run(&p,"123456").y,41);let control=page("abcdef\n\n123456","pre-line",400);assert_eq!(plain(&p),plain(&control));
 let p=page("abcdef\n123456","normal",16);assert_eq!(run(&p,"123456").y,21);assert_eq!(plain(&p),"abcdef 123456");
}
#[test]
fn collapsed_word_storage_runs_keep_one_line_without_expanding_text(){
 let word="a".repeat(9000);let p=page(&word,"normal",8);assert_eq!(p.runs.len(),3);assert!(p.runs.iter().all(|r|r.y==1&&r.text.len()<=4096));assert_eq!(plain(&p),word);
}
#[test]
fn collapsed_word_native_font_overflow_keeps_geometry_and_link_hits(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();let word="AoAoAo";let expected=font.measure(word);
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry;line-height:20px;white-space:normal;width:8px}</style><body><a href='word-destination'>AoAoAo</a></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let r=run(&p,word);assert_eq!(r.width(),expected);assert_eq!(r.y,0);assert_eq!(r.character_x(6),expected);assert_eq!(p.link_at(r.x+1,r.y+1),Some("word-destination"));assert_eq!(plain(&p),word);
}

#[test]
fn collapsed_word_inline_edges_do_not_create_ascii_soft_opportunities(){
 for mode in ["normal","pre-line"] {for text in ["ab<span>cd</span>ef","ab<span></span>cd<!--boundary-->ef","ab<span><em>cd</em></span>ef"] {
 let p=page(text,mode,16);assert!(p.runs.iter().all(|r|r.y==1),"{mode}/{text}");assert_eq!(plain(&p),"abcdef");assert_eq!(p.runs.iter().map(|r|r.width()).sum::<i32>(),72);
 }}
}
#[test]
fn collapsed_word_inline_spaces_and_forced_breaks_keep_real_opportunities(){
 for mode in ["normal","pre-line"] {let p=page("ab<span> </span>cd",mode,36);assert_eq!(run(&p,"cd").y,21);let p=page("a <span>bc</span>de",mode,36);assert_eq!(run(&p,"bc").y,21);assert_eq!(run(&p,"de").y,21);assert_eq!(plain(&p),"a bcde");}
 let p=page("ab<br><span>cd</span>","normal",16);assert_eq!(run(&p,"cd").y,21);
 let p=page("ab<span style='display:inline-block'>q</span>cd","normal",24);assert!(run(&p,"cd").y>run(&p,"ab").y);
}
#[test]
fn collapsed_word_inline_font_and_link_boundaries_preserve_native_geometry(){
 let text="ab<a href='fragment-destination' style='font-size:8px'>cd</a>ef";let narrow=page(text,"normal",16);let wide=page(text,"normal",400);
 for part in ["ab","cd","ef"] {let a=run(&narrow,part);let b=run(&wide,part);assert_eq!((a.x,a.y,a.width()),(b.x,b.y,b.width()),"{part}");}
 let r=run(&narrow,"cd");assert_eq!(narrow.link_at(r.x+1,r.y+1),Some("fragment-destination"));assert_eq!(plain(&narrow),"abcdef");
}
#[test]
fn collapsed_word_inline_continuity_keeps_preserved_space_opportunities(){
 for mode in ["pre-wrap","break-spaces"] {let p=page(&format!("a <span style='white-space:normal'>bc</span>"),mode,36);assert_eq!(run(&p,"bc").y,21,"{mode}");}
}
