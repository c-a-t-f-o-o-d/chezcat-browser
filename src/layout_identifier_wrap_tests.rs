//! Original underscore identifier wrapping and intrinsic witnesses.
use super::*;
fn page(content:&str,rule:&str,width:i32,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#box{{width:{width}px;line-height:20px;{rule}}}</style><body><div id=box>{content}</div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn glyphs(p:&Layout)->Vec<(char,i32,i32)>{p.runs.iter().flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='_').map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn identifier_original_space_before_fragmented_underscore_word(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for policy in ["normal","anywhere","break-word"]{for word in ["ab_<span>cd</span>","ab<span>_cd</span>","<span>ab</span>_<span>cd</span>","ab_<span></span><!--empty--><a href='identifier-destination'>cd</a>"]{
  let rule=format!("white-space:{mode};overflow-wrap:{policy}");let(_,p)=page(&format!("a {word}"),&rule,60,None);let(_,q)=page(&format!("a <br>{word}"),&rule,60,None);
  println!("identifier boundary {mode}/{policy}/{word}: observed={:?} required={:?}",glyphs(&p),glyphs(&q));assert_eq!(glyphs(&p),glyphs(&q),"space before complete underscore identifier");
 }}}
}
#[test]
fn identifier_original_intrinsic_flex_grid_and_emergency_minimum(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for parent in ["display:flex","display:grid;grid-template-columns:1fr"]{for(policy,minimum)in[("normal",96),("break-word",96),("anywhere",12)]{
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px;line-height:20px;white-space:{mode}}}#row{{{parent};width:1px}}#box{{overflow-wrap:{policy}}}</style><body><div id=row><div id=box>ab_<span>cd_</span>ef</div></div></body>"));
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let box_node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[box_node].unwrap().width,minimum,"{mode}/{parent}/{policy}");
 }}}
}
#[test]
fn identifier_original_native_spacing_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 for mode in ["normal","pre-line","pre-wrap","break-spaces"]{for extra in [-2,0,4]{
  let first=f.shape("AV_").with_letter_spacing(extra).width();let last=f.shape("AV").with_letter_spacing(extra).width();let width=first+last+extra;let rule=format!("white-space:{mode};font:16px Geometry;line-height:20px;letter-spacing:{extra}px");
  let(_,p)=page("A <a href='identifier-destination'>AV_<span>AV</span></a>",&rule,width,Some(&fonts));let(_,q)=page("A <br><a href='identifier-destination'>AV_<span>AV</span></a>",&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{mode}/native spacing{extra}");
  for r in p.runs.iter().filter(|r|r.text.len()>1&&r.text.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'_')){assert_eq!(p.link_at(r.x+1,r.y+1),Some("identifier-destination"));assert_eq!(r.width(),f.shape(&r.text).with_letter_spacing(extra).width());}
 }}
}
#[test]
fn identifier_original_overlong_normal_and_explicit_emergency_policy(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"]{
  let(_,p)=page("ab_cd_ef",&format!("white-space:{mode};overflow-wrap:normal"),48,None);let g=glyphs(&p);assert_eq!(g.iter().map(|g|g.0).collect::<String>(),"ab_cd_ef");assert!(g.iter().all(|glyph|glyph.2==g[0].2),"default wrapping must not split underscore identifier/{mode}");
  for policy in ["anywhere","break-word"]{let(_,p)=page("ab_cd_ef",&format!("white-space:{mode};overflow-wrap:{policy}"),48,None);let g=glyphs(&p);assert_eq!(g.len(),8);for(i,(_,x,y))in g.iter().enumerate(){assert_eq!((*x,*y-g[0].2),((i%4)as i32*12,(i/4)as i32*20),"{mode}/{policy}/{i}");}}
 }
}
#[test]
fn identifier_original_controls_disabled_wrap_fitting_and_whitespace(){
 for mode in ["nowrap","pre","preserve-breaks nowrap","break-spaces nowrap"]{let(_,p)=page("ab_cd<span>ef_gh</span>",&format!("white-space:{mode}"),24,None);let g=glyphs(&p);assert_eq!(g.len(),10);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"{mode}");}
 for mode in ["normal","pre-line","pre-wrap","break-spaces"]{let(_,p)=page("a ab_<span>cd</span>",&format!("white-space:{mode}"),240,None);let g=glyphs(&p);assert_eq!(g.len(),6);assert!(g.iter().all(|glyph|glyph.2==g[0].2),"fitting/{mode}");}
 for mode in ["pre-wrap","break-spaces"]{let(_,p)=page("a  ab_cd",&format!("white-space:{mode}"),240,None);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"a  ab_cd");}
}

#[test]
fn identifier_guard_mixed_native_sizes_and_spacing() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] { for extra in [-2,0,4] {
  let rule=format!("white-space:{mode};font:16px Geometry;letter-spacing:{extra}px");
  let f18=FontSpec::new(&fonts,&["Geometry".into()],400,false,18.0).unwrap();let f20=FontSpec::new(&fonts,&["Geometry".into()],400,false,20.0).unwrap();
  let width=f18.shape("AV_").with_letter_spacing(extra).width()+f20.shape("AV_").with_letter_spacing(extra).width()+extra;
  let word="<span style='font-size:18px'>AV_</span><a href='identifier-destination' style='font-size:20px'>AV_</a>";
  let(_,p)=page(&format!("A {word}"),&rule,width,Some(&fonts));let(_,q)=page(&format!("A <br>{word}"),&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{mode}/{extra}/mixed sizes");
  let run=p.runs.iter().find(|r|r.text=="AV_"&&r.x>0).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("identifier-destination"));
 }}
}
#[test]
fn identifier_guard_current_child_order() {
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {
  let rule=format!("white-space:{mode}");let(mut d,_)=page("a <span id=first>ab_</span><span id=second>cd_</span>",&rule,72,None);
  let first=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let second=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("second")).unwrap();let parent=(0..d.nodes.len()).find(|&n|d.nodes[n].children.contains(&first)).unwrap();
  let a=d.nodes[parent].children.iter().position(|&n|n==first).unwrap();let b=d.nodes[parent].children.iter().position(|&n|n==second).unwrap();d.nodes[parent].children.swap(a,b);
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let(_,q)=page("a <br><span>cd_</span><span>ab_</span>",&rule,72,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}/current order");
 }
}
#[test]
fn identifier_guard_exact_caller_work_copy_and_cancellation() {
 fn build(d:&Document,work:&mut usize,copies:&mut usize)->Result<Layout,String>{let mut meter=css::CssBudget::new(work,copies);let mut prepared=prepare_viewport_cascade(d,400,480,1.0,&HashMap::new(),None,None,None)?;prepared.budget=Some(&mut meter);build_cascaded_viewport(prepared,&HashMap::new(),&Book::empty())}
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {
  let d=crate::html::parse(&format!("<body style='margin:0'><div style='width:60px;white-space:{mode}'>a ab_<span>cd</span></div></body>"));let allowance=10_000_000usize;let(mut work,mut copies)=(allowance,allowance);let p=build(&d,&mut work,&mut copies).unwrap();assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),"aab_cd");let(units,bytes)=(allowance-work,allowance-copies);assert!(units>0&&bytes>=d.nodes.len()*std::mem::size_of::<usize>());
  let(mut work,mut copies)=(units,bytes);assert!(build(&d,&mut work,&mut copies).is_ok());assert_eq!((work,copies),(0,0));for(mut work,mut copies)in[(units-1,bytes),(units,bytes-1)]{assert!(build(&d,&mut work,&mut copies).is_err());}
  let interrupt=crate::javascript::ExecutionInterrupt::new();interrupt.cancel();let prepared=prepare_viewport_cascade(&d,400,480,1.0,&HashMap::new(),None,None,None).unwrap();assert!(format_viewport(prepared,&HashMap::new(),&Book::empty(),Some(&interrupt)).is_err());
 }
}
#[test]
fn identifier_guard_native_chunk_boundary_keeps_normal_segment() {
 let word=format!("{}_<span>{}</span>","b".repeat(4095),"c".repeat(7));
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {
  let rule=format!("white-space:{mode};overflow-wrap:normal");let(_,p)=page(&format!("a {word}"),&rule,60,None);let(_,q)=page(&format!("a <br>{word}"),&rule,60,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}/4096-byte chunk boundary");assert_eq!(glyphs(&p).len(),4104);
 }
}
