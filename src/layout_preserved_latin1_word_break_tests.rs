//! Original preserved Latin-1/NBSP soft-wrap witnesses.
use super::*;
fn letters()->impl Iterator<Item=char>{(0xc0..=0xff).filter(|&c|c!=0xd7&&c!=0xf7).map(|c|char::from_u32(c).unwrap()).chain(['\u{a0}'])}
fn page(content:&str,rule:&str,width:i32,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#box{{width:{width}px;line-height:20px;{rule}}}</style><body><div id=box>{content}</div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn glyphs(p:&Layout)->Vec<(char,i32,i32)>{p.runs.iter().flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|!c.is_ascii_whitespace()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn preserved_latin1_original_space_before_fragmented_word(){
 for c in letters(){for mode in ["pre-wrap","break-spaces"]{for policy in ["normal","anywhere","break-word"]{for word in [format!("ab{c}<span>cd</span>"),format!("ab<span>{c}cd</span>"),format!("<span>ab</span>{c}<span>cd</span>"),format!("ab{c}<span></span><!--empty--><a href='preserved-destination'>cd</a>")]{
  let rule=format!("white-space:{mode};overflow-wrap:{policy}");let(_,p)=page(&format!("a  {word}"),&rule,60,None);let(_,q)=page(&format!("a  <br>{word}"),&rule,60,None);
  println!("Preserved boundary {c}/{mode}/{policy}: observed={:?} required={:?}",glyphs(&p),glyphs(&q));assert_eq!(glyphs(&p).iter().map(|g|g.0).collect::<String>(),format!("aab{c}cd"));assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/{policy}");
 }}}}
}
#[test]
fn preserved_latin1_original_intrinsic_flex_grid_and_emergency_minimum(){
 for c in letters(){for mode in ["pre-wrap","break-spaces"]{for parent in ["display:flex","display:grid;grid-template-columns:1fr"]{for policy in ["normal","break-word","anywhere"]{
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px;line-height:20px;white-space:{mode}}}#row{{{parent};width:1px}}#box{{overflow-wrap:{policy}}}</style><body><div id=row><div id=box>ab{c}<span>cd</span> ef</div></div></body>"));
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let minimum=if policy=="anywhere"{12}else if mode=="break-spaces"{72}else{60};assert_eq!(p.border_rects[n].unwrap().width,minimum,"{c}/{mode}/{parent}/{policy}");
 }}}}
}
#[test]
fn preserved_latin1_original_native_spacing_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 for c in letters(){for mode in ["pre-wrap","break-spaces"]{for extra in [-2,0,4]{for word_space in [-3,0,5]{
  let first=f.shape(&format!("AV{c}")).with_word_spacing(word_space).with_letter_spacing(extra).width();let last=f.shape("AV").with_letter_spacing(extra).width();let width=first+last;let rule=format!("white-space:{mode};font:16px Geometry;line-height:20px;letter-spacing:{extra}px;word-spacing:{word_space}px");let word=format!("<a href='preserved-destination'>AV{c}<span>AV</span></a>");
  let(_,p)=page(&format!("A {word}"),&rule,width,Some(&fonts));let(_,q)=page(&format!("A <br>{word}"),&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/letter{extra}/word{word_space}");
  for r in p.runs.iter().filter(|r|r.text.len()>1&&r.text.chars().all(|c|!c.is_ascii_whitespace())){assert_eq!(p.link_at(r.x+1,r.y+1),Some("preserved-destination"));assert_eq!(r.width(),f.shape(&r.text).with_word_spacing(word_space).with_letter_spacing(extra).width());}
 }}}}
}
#[test]
fn preserved_latin1_original_overlong_normal_and_explicit_emergency_policy(){
 for c in letters(){let text=format!("ab{c}cd{c}ef");for mode in ["pre-wrap","break-spaces"]{
  let(_,p)=page(&text,&format!("white-space:{mode};overflow-wrap:normal"),48,None);let g=glyphs(&p);assert_eq!(g.iter().map(|g|g.0).collect::<String>(),text);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"normal preserved glued segment/{c}/{mode}");
  for policy in ["anywhere","break-word"]{let(_,p)=page(&text,&format!("white-space:{mode};overflow-wrap:{policy}"),48,None);let g=glyphs(&p);assert_eq!(g.len(),8);for(i,(_,x,y))in g.iter().enumerate(){assert_eq!((*x,*y-g[0].2),((i%4)as i32*12,(i/4)as i32*20),"{c}/{mode}/{policy}/{i}");}}
 }}
}
#[test]
fn preserved_latin1_original_controls_disabled_fitting_tabs_and_forced_breaks(){
 for c in letters(){
  for mode in ["nowrap","pre","preserve-breaks nowrap","break-spaces nowrap"]{let(_,p)=page(&format!("ab{c}cd<span>ef{c}gh</span>"),&format!("white-space:{mode}"),24,None);let g=glyphs(&p);assert_eq!(g.len(),10);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"{c}/{mode}");}
  for mode in ["pre-wrap","break-spaces"]{
   let(_,p)=page(&format!("a  ab{c}cd"),&format!("white-space:{mode}"),240,None);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),format!("a  ab{c}cd"));let g=glyphs(&p);assert!(g.iter().all(|glyph|glyph.2==g[0].2));
   let(_,p)=page(&format!("ab{c}\tcd\r\nef"),&format!("white-space:{mode};tab-size:4"),240,None);let g=glyphs(&p);assert_eq!(g.iter().map(|g|g.0).collect::<String>(),format!("ab{c}cdef"));assert_eq!(g[5].2-g[0].2,20);assert_eq!(g[3].1,48);
  }
 }
}

#[test]
fn preserved_latin1_original_emergency_preserved_space_minimum_and_position(){
 for content in ["abc def","ab\u{e9} cd","ab\u{a0} cd"]{for parent in ["display:flex","display:grid;grid-template-columns:1fr"]{
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px;line-height:20px}}#row{{{parent};width:1px}}#box{{white-space:break-spaces;overflow-wrap:anywhere}}</style><body><div id=row><div id=box>{content}</div></div></body>"));
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[n].unwrap().width,12,"{content}/{parent}");
 }}
 for policy in ["anywhere","break-word"]{
  let(_,p)=page("A B",&format!("white-space:break-spaces;overflow-wrap:{policy}"),12,None);
  let g=p.runs.iter().flat_map(|r|r.text.chars().enumerate().map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect::<Vec<_>>();assert_eq!(g,vec![('A',0,1),(' ',0,21),('B',0,41)],"preserved space needs its own emergency line/{policy}");
 }
}

#[test]
fn preserved_latin1_guard_utf8_storage_seams_match_native_preview_and_placement(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for c in ['\u{c0}','\u{e9}','\u{ff}','\u{a0}']{for prefix in [4095,4096,4097]{for native in [false,true]{for mode in ["pre-wrap","break-spaces"]{
  let word=format!("{}{c}<span>{}</span>","A".repeat(prefix),"V".repeat(7));let rule=format!("white-space:{mode};overflow-wrap:normal;{}",if native{"font:16px Geometry;line-height:20px"}else{""});let book=if native{Some(&fonts)}else{None};
  let(_,p)=page(&format!("a {word}"),&rule,60,book);let(_,q)=page(&format!("a <br>{word}"),&rule,60,book);assert_eq!(glyphs(&p),glyphs(&q),"UTF8 seam/{c}/{prefix}/{native}/{mode}");assert_eq!(glyphs(&p).len(),prefix+9);assert!(p.runs.iter().all(|r|r.text.len()<=4096),"storage byte ceiling");let g=glyphs(&p);assert!(g[1..].iter().all(|x|x.2==g[1].2),"storage seam is not a wrap");
 }}}}
}
#[test]
fn preserved_latin1_guard_exact_caller_work_copy_and_cancellation(){
 fn build(d:&Document,work:&mut usize,copies:&mut usize)->Result<Layout,String>{let mut meter=css::CssBudget::new(work,copies);let mut prepared=prepare_viewport_cascade(d,400,480,1.0,&HashMap::new(),None,None,None)?;prepared.budget=Some(&mut meter);build_cascaded_viewport(prepared,&HashMap::new(),&Book::empty())}
 for c in letters(){for mode in ["pre-wrap","break-spaces"]{
  let d=crate::html::parse(&format!("<body style='margin:0'><div style='width:60px;white-space:{mode}'>a ab{c}<span>cd</span></div></body>"));let allowance=10_000_000usize;let(mut work,mut copies)=(allowance,allowance);let p=build(&d,&mut work,&mut copies).unwrap();assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),format!("aab{c}cd"));let(units,bytes)=(allowance-work,allowance-copies);assert!(units>0&&bytes>=d.nodes.len()*std::mem::size_of::<usize>());
  let(mut work,mut copies)=(units,bytes);assert!(build(&d,&mut work,&mut copies).is_ok());assert_eq!((work,copies),(0,0));for(mut work,mut copies)in[(units-1,bytes),(units,bytes-1)]{assert!(build(&d,&mut work,&mut copies).is_err());}
  let interrupt=crate::javascript::ExecutionInterrupt::new();interrupt.cancel();let prepared=prepare_viewport_cascade(&d,400,480,1.0,&HashMap::new(),None,None,None).unwrap();assert!(format_viewport(prepared,&HashMap::new(),&Book::empty(),Some(&interrupt)).is_err());
 }}
}

#[test]
fn preserved_latin1_guard_emergency_utf8_byte_ceiling(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for c in ['\u{c0}','\u{e9}','\u{ff}','\u{a0}']{for prefix in [4095,4096,4097]{for native in [false,true]{for mode in ["pre-wrap","break-spaces"]{for policy in ["anywhere","break-word"]{
  let text=format!("{}{c}VVVVVVV","A".repeat(prefix));let rule=format!("width:7500%;white-space:{mode};overflow-wrap:{policy};{}",if native{"font:8px Geometry;line-height:20px"}else{"font-size:8px"});let(d,p)=page(&text,&rule,30_000,if native{Some(&fonts)}else{None});
  let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[node].unwrap().width,30_000,"percentage resolves within existing CSS and layout limits");
  assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),text);assert!(p.runs.iter().all(|r|r.text.len()<=4096),"emergency byte ceiling/{c}/{prefix}/{native}/{mode}/{policy}: {:?}",p.runs.iter().map(|r|r.text.len()).collect::<Vec<_>>());let g=glyphs(&p);assert!(g.iter().all(|x|x.2==g[0].2),"fitting storage seam must not wrap");
 }}}}}
}
#[test]
fn preserved_latin1_guard_emergency_fitting_spacing_matches_nowrap(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for c in letters(){for native in [false,true]{for extra in [-2,4]{for word_space in [-3,0,5]{for content in [format!("<a href='preserved-destination'>AA{c}AA</a>"),format!("AA<span>{c}AA</span>"),format!("<span>{c}AA</span>AA")]{
  let font=if native{"font:16px Geometry;line-height:20px;"}else{""};let book=if native{Some(&fonts)}else{None};let(_,q)=page(&content,&format!("{font}white-space:nowrap;letter-spacing:{extra}px;word-spacing:{word_space}px"),1000,book);let width=q.runs.iter().map(|r|r.x+r.width()).max().unwrap();
  for mode in ["pre-wrap","break-spaces"]{for policy in ["anywhere","break-word"]{let(_,p)=page(&content,&format!("{font}white-space:{mode};overflow-wrap:{policy};letter-spacing:{extra}px;word-spacing:{word_space}px"),width,book);assert_eq!(glyphs(&p),glyphs(&q),"fitting emergency/{c}/{native}/{extra}/{content}/{mode}/{policy}/width{width}");}}
 }}}}}
}

#[test]
fn preserved_latin1_guard_signed_word_spacing_intrinsic_minimum(){
 for parent in ["display:flex","display:grid;grid-template-columns:1fr"]{for mode in ["pre-wrap","break-spaces"]{for word_space in [-3,0,5]{for letter in [-2,4]{for policy in ["normal","break-word","anywhere"]{
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px;line-height:20px;white-space:{mode};word-spacing:{word_space}px;letter-spacing:{letter}px}}#row{{{parent};width:1px}}#box{{overflow-wrap:{policy}}}</style><body><div id=row><div id=box>AA<span>&nbsp;AA</span></div></div></body>"));
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();
  let expected=if policy=="anywhere"{12+word_space.max(0)}else{60+word_space+4*letter};assert_eq!(p.border_rects[n].unwrap().width,expected,"NBSP signed intrinsic/{parent}/{mode}/{word_space}/{letter}/{policy}");
 }}}}}
}
#[test]
fn preserved_latin1_guard_real_ascii_space_opportunities_adjacent_to_glue(){
 for mode in ["pre-wrap","break-spaces"]{for policy in ["normal"]{for (content,forced) in [("a &nbsp;AA","a <br>&nbsp;AA"),("AA&nbsp; AA","AA&nbsp; <br>AA")]{
  let rule=format!("white-space:{mode};overflow-wrap:{policy}");let(_,p)=page(content,&rule,36,None);let(_,q)=page(forced,&rule,36,None);assert_eq!(glyphs(&p),glyphs(&q),"real space opportunity/{mode}/{policy}/{content}");
 }}}
}

#[test]
fn preserved_latin1_guard_preview_character_allowance_and_cancellation(){
 let text="\u{e9}".repeat(crate::text::MAX_SHAPED_CHARACTERS+1);
 let width=preserved_spacing_preview(&text,None,12,crate::text::Pen::default(),0,0,false,0,0,||true);
 assert_eq!(width,Some(12*crate::text::MAX_SHAPED_CHARACTERS as i32),"existing preview character allowance");
 let mut calls=0;
 let cancelled=preserved_spacing_preview(&text,None,12,crate::text::Pen::default(),0,0,false,5,4,||{calls+=1;calls<2});
 assert_eq!(cancelled,None);assert_eq!(calls,2,"interrupt at next1024-character checkpoint");
}
