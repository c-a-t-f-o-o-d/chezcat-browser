//! Original Latin-1 default ambiguous symbol continuity and intrinsic witnesses.
use super::*;
const SYMBOLS:[char;14]=['\u{a7}','\u{a8}','\u{aa}','\u{b2}','\u{b3}','\u{b6}','\u{b8}','\u{b9}','\u{ba}','\u{bc}','\u{bd}','\u{be}','\u{d7}','\u{f7}'];
fn escaped(c:char)->String{match c{'&'=>"&amp;".into(),'<'=>"&lt;".into(),'>'=>"&gt;".into(),_=>c.to_string()}}
fn page(content:&str,rule:&str,width:i32,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#box{{width:{width}px;line-height:20px;{rule}}}</style><body><div id=box>{content}</div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn glyphs(p:&Layout)->Vec<(char,i32,i32)>{p.runs.iter().flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|!c.is_ascii_whitespace()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn latin1_ambiguous_original_space_before_fragmented_symbol_word(){
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for policy in ["normal","anywhere","break-word"]{for word in [format!("ab{e}<span>cd</span>"),format!("ab<span>{e}cd</span>"),format!("<span>ab</span>{e}<span>cd</span>"),format!("ab{e}<span></span><!--empty--><a href='latin1-ambiguous-destination'>cd</a>")]{
  let rule=format!("white-space:{mode};overflow-wrap:{policy}");let(_,p)=page(&format!("a {word}"),&rule,60,None);let(_,q)=page(&format!("a <br>{word}"),&rule,60,None);
  println!("default Latin1 AI symbol boundary {c}/{mode}/{policy}: observed={:?} required={:?}",glyphs(&p),glyphs(&q));assert_eq!(glyphs(&p).iter().map(|g|g.0).collect::<String>(),format!("aab{c}cd"));assert_eq!(glyphs(&p),glyphs(&q),"space before complete default Latin1 AI segment/{c}/{mode}/{policy}");
 }}}}
}
#[test]
fn latin1_ambiguous_original_intrinsic_flex_grid_and_emergency_minimum(){
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for parent in ["display:flex","display:grid;grid-template-columns:1fr"]{for(policy,minimum)in[("normal",96),("break-word",96),("anywhere",12)]{
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px;line-height:20px;white-space:{mode}}}#row{{{parent};width:1px}}#box{{overflow-wrap:{policy}}}</style><body><div id=row><div id=box>ab{e}<span>cd{e}</span>ef</div></div></body>"));
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let box_node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[box_node].unwrap().width,minimum,"{c}/{mode}/{parent}/{policy}");
 }}}}
}
#[test]
fn latin1_ambiguous_original_native_spacing_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for extra in [-2,0,4]{
  let first=f.shape(&format!("AV{c}")).with_letter_spacing(extra).width();let last=f.shape("AV").with_letter_spacing(extra).width();let width=first+last;let rule=format!("white-space:{mode};font:16px Geometry;line-height:20px;letter-spacing:{extra}px");let word=format!("<a href='latin1-ambiguous-destination'>AV{e}<span>AV</span></a>");
  let(_,p)=page(&format!("A {word}"),&rule,width,Some(&fonts));let(_,q)=page(&format!("A <br>{word}"),&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/native spacing{extra}");
  for r in p.runs.iter().filter(|r|r.text.len()>1&&r.text.chars().all(|c|!c.is_ascii_whitespace())){assert_eq!(p.link_at(r.x+1,r.y+1),Some("latin1-ambiguous-destination"));assert_eq!(r.width(),f.shape(&r.text).with_letter_spacing(extra).width());}
 }}}
}
#[test]
fn latin1_ambiguous_original_overlong_normal_and_explicit_emergency_policy(){
 for c in SYMBOLS{let e=escaped(c);let text=format!("ab{c}cd{c}ef");let html=format!("ab{e}cd{e}ef");for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  let(_,p)=page(&html,&format!("white-space:{mode};overflow-wrap:normal"),48,None);let g=glyphs(&p);assert_eq!(g.iter().map(|g|g.0).collect::<String>(),text);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"normal default Latin1 AI segment must remain intact/{c}/{mode}");
  for policy in ["anywhere","break-word"]{let(_,p)=page(&html,&format!("white-space:{mode};overflow-wrap:{policy}"),48,None);let g=glyphs(&p);assert_eq!(g.len(),8);for(i,(_,x,y))in g.iter().enumerate(){assert_eq!((*x,*y-g[0].2),((i%4)as i32*12,(i/4)as i32*20),"{c}/{mode}/{policy}/{i}");}}
 }}
}
#[test]
fn latin1_ambiguous_original_controls_disabled_wrap_fitting_and_whitespace(){
 for c in SYMBOLS{let e=escaped(c);
  for mode in ["nowrap","pre","preserve-breaks nowrap","break-spaces nowrap"]{let(_,p)=page(&format!("ab{e}cd<span>ef{e}gh</span>"),&format!("white-space:{mode}"),24,None);let g=glyphs(&p);assert_eq!(g.len(),10);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"{c}/{mode}");}
  for mode in ["normal","pre-line","pre-wrap","break-spaces"]{let(_,p)=page(&format!("a ab{e}<span>cd</span>"),&format!("white-space:{mode}"),240,None);let g=glyphs(&p);assert_eq!(g.len(),6);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"fitting/{c}/{mode}");}
  for mode in ["pre-wrap","break-spaces"]{let(_,p)=page(&format!("a  ab{e}cd"),&format!("white-space:{mode}"),240,None);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),format!("a  ab{c}cd"));}
 }
}


#[test]
fn latin1_ambiguous_original_neighbor_spacing_continuity(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for quote in SYMBOLS{for neighbor in ['\u{e9}','\u{a0}','\u{22}','\u{27}']{for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for native in [false,true]{for letter in [-2,0,4]{for spacing in [-3,0,5]{
  for word in [format!("ab{quote}{neighbor}<span>cd</span>"),format!("ab<span>{quote}{neighbor}cd</span>"),format!("ab{neighbor}<a href='latin1-ambiguous-destination'>{quote}cd</a>")]{
   let font=if native{"font:16px Geometry;line-height:20px;"}else{""};let rule=format!("{font}white-space:{mode};overflow-wrap:normal;letter-spacing:{letter}px;word-spacing:{spacing}px");let book=if native{Some(&fonts)}else{None};
   let(_,wide)=page(&word,&rule,1000,book);let width=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();assert!(width>0);let(_,p)=page(&format!("a {word}"),&rule,width,book);let(_,q)=page(&format!("a <br>{word}"),&rule,width,book);assert_eq!(glyphs(&p),glyphs(&q),"default Latin1 AI symbol neighbor/{quote}/{neighbor}/{mode}/{native}/{letter}/{spacing}/{word}");
  }
 }}}}}}
}

#[test]
fn latin1_ambiguous_guard_mixed_native_sizes_spacing_and_links(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for extra in [-2,0,4]{
  let rule=format!("white-space:{mode};font:16px Geometry;letter-spacing:{extra}px");let f18=FontSpec::new(&fonts,&["Geometry".into()],400,false,18.0).unwrap();let f20=FontSpec::new(&fonts,&["Geometry".into()],400,false,20.0).unwrap();let text=format!("AV{c}");let width=f18.shape(&text).with_letter_spacing(extra).width()+f20.shape(&text).with_letter_spacing(extra).width();
  let word=format!("<span style='font-size:18px'>AV{e}</span><a href='symbol-destination' style='font-size:20px'>AV{e}</a>");let(_,p)=page(&format!("A {word}"),&rule,width,Some(&fonts));let(_,q)=page(&format!("A <br>{word}"),&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/{extra}/mixed sizes");let run=p.runs.iter().find(|r|r.text==text&&r.x>0).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("symbol-destination"));
 }}}
}
#[test]
fn latin1_ambiguous_guard_current_child_order(){
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  let rule=format!("white-space:{mode}");let(mut d,_)=page(&format!("a <span id=first>ab{e}</span><span id=second>cd{e}</span>"),&rule,72,None);let first=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let second=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("second")).unwrap();let parent=(0..d.nodes.len()).find(|&n|d.nodes[n].children.contains(&first)).unwrap();let a=d.nodes[parent].children.iter().position(|&n|n==first).unwrap();let b=d.nodes[parent].children.iter().position(|&n|n==second).unwrap();d.nodes[parent].children.swap(a,b);
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let(_,q)=page(&format!("a <br><span>cd{e}</span><span>ab{e}</span>"),&rule,72,None);assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/current order");
 }}
}
#[test]
fn latin1_ambiguous_guard_exact_caller_work_copy_and_cancellation(){
 fn build(d:&Document,work:&mut usize,copies:&mut usize)->Result<Layout,String>{let mut meter=css::CssBudget::new(work,copies);let mut prepared=prepare_viewport_cascade(d,400,480,1.0,&HashMap::new(),None,None,None)?;prepared.budget=Some(&mut meter);build_cascaded_viewport(prepared,&HashMap::new(),&Book::empty())}
 for c in SYMBOLS{let e=escaped(c);for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  let d=crate::html::parse(&format!("<body style='margin:0'><div style='width:60px;white-space:{mode}'>a ab{e}<span>cd</span></div></body>"));let allowance=10_000_000usize;let(mut work,mut copies)=(allowance,allowance);let p=build(&d,&mut work,&mut copies).unwrap();assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),format!("aab{c}cd"));let(units,bytes)=(allowance-work,allowance-copies);assert!(units>0&&bytes>=d.nodes.len()*std::mem::size_of::<usize>());
  let(mut work,mut copies)=(units,bytes);assert!(build(&d,&mut work,&mut copies).is_ok());assert_eq!((work,copies),(0,0));for(mut work,mut copies)in[(units-1,bytes),(units,bytes-1)]{assert!(build(&d,&mut work,&mut copies).is_err());}
  let interrupt=crate::javascript::ExecutionInterrupt::new();interrupt.cancel();let prepared=prepare_viewport_cascade(&d,400,480,1.0,&HashMap::new(),None,None,None).unwrap();assert!(format_viewport(prepared,&HashMap::new(),&Book::empty(),Some(&interrupt)).is_err());
 }}
}
#[test]
fn latin1_ambiguous_guard_native_chunk_boundary_keeps_normal_segment(){
 for c in SYMBOLS{let e=escaped(c);let word=format!("{}{e}<span>{}</span>","b".repeat(4095),"c".repeat(7));for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  let rule=format!("white-space:{mode};overflow-wrap:normal");let(_,p)=page(&format!("a {word}"),&rule,60,None);let(_,q)=page(&format!("a <br>{word}"),&rule,60,None);assert_eq!(glyphs(&p),glyphs(&q),"{c}/{mode}/4096-byte chunk boundary");assert_eq!(glyphs(&p).len(),4104);
 }}
}

#[test]
fn latin1_ambiguous_guard_real_whitespace_and_forced_breaks_remain_opportunities(){
 for quote in SYMBOLS{for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  for separator in [" ","\t","<br>"]{
   let(_,p)=page(&format!("{quote}ab{separator}cd{quote}"),&format!("white-space:{mode};overflow-wrap:normal"),48,None);
   let g=glyphs(&p);assert_eq!(g.iter().map(|v|v.0).collect::<String>(),format!("{quote}abcd{quote}"));
   assert!(g[..3].iter().all(|v|v.2==g[0].2),"{quote}/{mode}/{separator}/first");
   assert!(g[3..].iter().all(|v|v.2==g[3].2)&&g[3].2>g[0].2,"{quote}/{mode}/{separator}/break");
  }
 }}
}
