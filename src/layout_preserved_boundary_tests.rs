//! Original preserved-whitespace word opportunities across inline fragments.
use super::*;
fn page(content:&str,rule:&str,width:i32,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#box{{width:{width}px;line-height:20px;{rule}}}</style><body><div id=box>{content}</div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn glyphs(p:&Layout)->Vec<(char,i32,i32)>{p.runs.iter().flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn preserved_boundary_original_space_before_fragmented_word(){
 for mode in ["pre-wrap","break-spaces"]{for policy in ["normal","anywhere","break-word"]{
  let rule=format!("white-space:{mode};overflow-wrap:{policy}");
  let(_,p)=page("a ab<span>cd</span>",&rule,48,None);let(_,q)=page("a <br>ab<span>cd</span>",&rule,48,None);
  println!("preserved boundary {mode}/{policy}: observed={:?} required={:?}",glyphs(&p),glyphs(&q));assert_eq!(glyphs(&p),glyphs(&q),"preserved space before whole fragmented word");
 }}
}
#[test]
fn preserved_boundary_original_tabs_markers_nested_hidden_and_termination(){
 for mode in ["pre-wrap","break-spaces"]{for gap in [" ","  ","\t"]{for word in ["ab<span></span><!--empty-->cd","<b>ab<span>cd</span></b>","ab<span style='display:none'>hidden</span>cd","ab<span>cd </span>e"]{
  let rule=format!("white-space:{mode};tab-size:2");let content=format!("a{gap}{word}");let reference=format!("a{gap}<br>{word}");
  let(_,p)=page(&content,&rule,48,None);let(_,q)=page(&reference,&rule,48,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}/{content:?}");
 }}}
}
#[test]
fn preserved_boundary_original_native_spacing_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 for mode in ["pre-wrap","break-spaces"]{for extra in [0,4,-2]{
  let half=font.shape("AVAV").with_letter_spacing(extra).width();let width=half*2+extra;let rule=format!("white-space:{mode};font:16px Geometry;line-height:20px;letter-spacing:{extra}px");
  let(_,p)=page("A <a href='preserved-word-destination'>AVAV<span>AVAV</span></a>",&rule,width,Some(&fonts));let(_,q)=page("A <br><a href='preserved-word-destination'>AVAV<span>AVAV</span></a>",&rule,width,Some(&fonts));
  assert_eq!(glyphs(&p),glyphs(&q),"{mode}/native spacing{extra}");
  for r in p.runs.iter().filter(|r|r.text.bytes().all(|c|c.is_ascii_alphanumeric())&&!r.text.is_empty()&&r.text.len()>1){assert_eq!(p.link_at(r.x+1,r.y+1),Some("preserved-word-destination"));assert_eq!(r.width(),font.shape(&r.text).with_letter_spacing(extra).width());}
 }}
}
#[test]
fn preserved_boundary_original_controls_whitespace_long_words_and_disabled_wrap(){
 for mode in ["pre-wrap","break-spaces"]{
  let rule=format!("white-space:{mode}");let(_,p)=page("a abcdefgh<span>ijklmnop</span>",&rule,48,None);let(_,q)=page("a <br>abcdefgh<span>ijklmnop</span>",&rule,48,None);assert_eq!(glyphs(&p),glyphs(&q),"overlong normal word stays unsplit");
  let(_,p)=page("a  ab<span>cd</span>",&rule,192,None);assert!(glyphs(&p).iter().all(|g|g.2==glyphs(&p)[0].2));assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"a  abcd");
 }
 for mode in ["pre","break-spaces nowrap","nowrap","preserve-breaks nowrap"]{let(_,p)=page("a ab<span>cd</span>",&format!("white-space:{mode}"),48,None);let g=glyphs(&p);assert!(g.iter().all(|x|x.2==g[0].2),"{mode}");}
}

#[test]
fn preserved_boundary_guard_projected_children_and_unsupported_whitespace_keep_fallback(){
 for mode in ["pre-wrap","break-spaces"]{
  let rule=format!("white-space:{mode}");
  let(_,p)=page("a ab<details style='display:inline'><summary style='display:inline'></summary>hiddenword</details>",&rule,48,None);let(_,q)=page("a ab",&rule,48,None);assert_eq!(glyphs(&p),glyphs(&q),"projected closed children/{mode}");
  for suffix in ["<span style='white-space:pre'>cd</span>","<span style='white-space:normal'>cd</span>"]{
   let(_,p)=page(&format!("a ab{suffix}"),&rule,48,None);assert_eq!(glyphs(&p)[1],('a',24,1),"unsupported suffix must retain placement fallback/{mode}/{suffix}");
  }
  // A separator of lines is a part of the word before it.
  let(_,p)=page("a ab<span>cd\u{000c}</span>",&rule,48,None);let(_,q)=page("a <br>ab<span>cd\u{000c}</span>",&rule,48,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}");
 }
}
#[test]
fn preserved_boundary_guard_fragment_font_sizes_and_current_dom_order(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"]{for extra in [-2,0,4]{
  let rule=format!("white-space:{mode};font:16px Geometry;letter-spacing:{extra}px");let content="A <span style='font-size:18px'>AV</span><span style='font-size:20px'>AV</span>";let reference="A <br><span style='font-size:18px'>AV</span><span style='font-size:20px'>AV</span>";
  let f18=FontSpec::new(&fonts,&["Geometry".into()],400,false,18.0).unwrap();let f20=FontSpec::new(&fonts,&["Geometry".into()],400,false,20.0).unwrap();let width=f18.shape("AV").with_letter_spacing(extra).width()+f20.shape("AV").with_letter_spacing(extra).width()+extra;
  let(_,p)=page(content,&rule,width,Some(&fonts));let(_,q)=page(reference,&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"{mode}/mixed fonts/{extra}");
 }}
 for mode in ["pre-wrap","break-spaces"]{
  let rule=format!("white-space:{mode}");let(mut d,_)=page("a <span id=first>ab</span><span id=second>cd</span>",&rule,48,None);let first=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let second=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("second")).unwrap();let parent=(0..d.nodes.len()).find(|&n|d.nodes[n].children.contains(&first)).unwrap();let a=d.nodes[parent].children.iter().position(|&n|n==first).unwrap();let b=d.nodes[parent].children.iter().position(|&n|n==second).unwrap();d.nodes[parent].children.swap(a,b);
  let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let(_,q)=page("a <br><span>cd</span><span>ab</span>",&rule,48,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}/current order");
 }
}
#[test]
fn preserved_boundary_guard_caller_budget_and_pre_cancelled_layout(){
 fn build(d:&Document,work:&mut usize,copies:&mut usize)->Result<Layout,String>{let mut meter=css::CssBudget::new(work,copies);let mut prepared=prepare_viewport_cascade(d,400,480,1.0,&HashMap::new(),None,None,None)?;prepared.budget=Some(&mut meter);build_cascaded_viewport(prepared,&HashMap::new(),&Book::empty())}
 for mode in ["pre-wrap","break-spaces"]{
  let d=crate::html::parse(&format!("<body style='margin:0'><div style='width:48px;white-space:{mode}'>a ab<span>cd</span></div></body>"));let allowance=10_000_000usize;let(mut work,mut copies)=(allowance,allowance);let p=build(&d,&mut work,&mut copies).unwrap();assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),"aabcd");let(units,bytes)=(allowance-work,allowance-copies);assert!(units>0&&bytes>=d.nodes.len()*std::mem::size_of::<usize>());
  let(mut work,mut copies)=(units,bytes);assert!(build(&d,&mut work,&mut copies).is_ok());assert_eq!((work,copies),(0,0));for(mut work,mut copies)in[(units-1,bytes),(units,bytes-1)]{assert!(build(&d,&mut work,&mut copies).is_err());}
  let interrupt=crate::javascript::ExecutionInterrupt::new();interrupt.cancel();let prepared=prepare_viewport_cascade(&d,400,480,1.0,&HashMap::new(),None,None,None).unwrap();assert!(format_viewport(prepared,&HashMap::new(),&Book::empty(),Some(&interrupt)).is_err());
 }
}
#[test]
fn preserved_boundary_guard_soft_wrap_hanging_alignment_is_preserved(){
 for mode in ["pre-wrap","break-spaces"]{for align in ["left","center","right"]{
  let(_,p)=page("a ab<span>cd</span>",&format!("white-space:{mode};text-align:{align}"),48,None);let first=match(align,mode){("right","pre-wrap")=>36,("right",_)=>24,("center","pre-wrap")=>18,("center",_)=>12,_=>0};assert_eq!(glyphs(&p),vec![('a',first,1),('a',0,21),('b',12,21),('c',24,21),('d',36,21)],"{mode}/{align}");
 }}
}
