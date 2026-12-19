//! Original native ASCII emergency-wrapping and intrinsic consumer witnesses.
use super::*;
fn page(text:&str,rule:&str,parent:&str,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#row{{{parent}}}#box{{width:48px;line-height:20px;{rule}}}</style><body><div id=row><div id=box>{text}</div></div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn id(d:&Document,s:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(s)).unwrap()}
fn text(p:&Layout)->String{p.runs.iter().map(|r|r.text.as_str()).collect()}
#[test]
fn wrap_original_emergency_keywords_and_inline_continuations(){
 for value in ["anywhere","break-word"] {for content in ["abcdefghijkl","ab<span>cd</span>efghijkl","ab<span></span><!--empty-->cdefghijkl"] {
 let(_,p)=page(content,&format!("overflow-wrap:{value}"),"",None);assert_eq!(text(&p),"abcdefghijkl");
 let mut counts=std::collections::BTreeMap::new();for r in &p.runs{if !r.text.is_empty(){*counts.entry(r.y).or_insert(0)+=r.text.len();assert!(r.x>=0&&r.x+r.width()<=48,"{value}/{content}/{r:?}");}}
 assert_eq!(counts.values().copied().collect::<Vec<_>>(),vec![4,4,4],"{value}/{content}");
 }}
}
#[test]
fn wrap_original_preserved_and_real_word_boundaries(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {let(_,p)=page("a abcdefgh",&format!("white-space:{mode};overflow-wrap:anywhere"),"",None);
 let first=p.runs.iter().find(|r|r.text.contains('b')).unwrap();assert!(first.y>p.runs[0].y,"ordinary word break before emergency: {mode}");assert!(p.runs.iter().filter(|r|!r.text.is_empty()).all(|r|r.x+r.width()<=48),"{mode}");
 }
}
#[test]
fn wrap_original_intrinsics_anywhere_and_break_word_differ(){
 for parent in ["display:flex;width:16px","display:grid;grid-template-columns:1fr;width:16px"] {for content in ["abcdef","ab<span>cd</span>ef","a bc<span>de</span>"] {for(value,expected)in[("normal",if content.starts_with("a "){48}else{72}),("break-word",if content.starts_with("a "){48}else{72}),("anywhere",16)]{
 let(d,p)=page(content,&format!("width:auto;overflow-wrap:{value}"),parent,None);assert_eq!(p.border_rects[id(&d,"box")].unwrap().width,expected,"{parent}/{content}/{value}");assert_eq!(text(&p).replace(' ',""),if content.starts_with("a "){"abcde"}else{"abcdef"});
 }}}
}
#[test]
fn wrap_original_native_metrics_spacing_and_link_regions(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for extra in [0,4,-2]{let(_,p)=page("<a href='wrapped-destination'>AVAVAVAVAVAV</a>",&format!("width:24px;font:16px Geometry;line-height:20px;letter-spacing:{extra}px;overflow-wrap:anywhere"),"",Some(&fonts));
 assert!(p.runs.iter().filter(|r|!r.text.is_empty()).map(|r|r.y).max().unwrap()>p.runs[0].y);
 for r in p.runs.iter().filter(|r|!r.text.is_empty()){let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();let shaped=f.shape(&r.text).with_letter_spacing(extra);assert_eq!(r.width(),shaped.width());assert!(r.x+r.width()<=24,"{extra}/{r:?}");assert_eq!(p.link_at(r.x+1,r.y+1),Some("wrapped-destination"));}
 }
}
#[test]
fn wrap_original_controls_normal_nowrap_unicode_and_text_integrity(){
 for value in ["normal","anywhere","break-word"]{for mode in ["nowrap","pre","preserve-breaks nowrap","break-spaces nowrap"]{
 let(_,p)=page("abcdefghijkl",&format!("white-space:{mode};overflow-wrap:{value}"),"",None);assert_eq!(text(&p),"abcdefghijkl");assert!(p.runs.iter().all(|r|r.y==p.runs[0].y));assert_eq!(p.runs.iter().map(TextRun::width).sum::<i32>(),144);
 }}
 let(_,p)=page("abcdefghijkl","overflow-wrap:normal","",None);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].width(),144);
 let(_,a)=page("e\u{301}e\u{301}","overflow-wrap:normal","",None);let(_,b)=page("e\u{301}e\u{301}","overflow-wrap:anywhere","",None);assert_eq!(text(&a),text(&b));assert_eq!(a.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>(),b.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>());
}
