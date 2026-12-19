//! Original ordinary-opportunity priority across supported ASCII inline fragments.
use super::*;
fn page(content:&str,rule:&str,width:i32,fonts:Option<&Book>)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#box{{width:{width}px;line-height:20px;{rule}}}</style><body><div id=box>{content}</div></body>"));
 let p=if let Some(f)=fonts{build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,f)}else{build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new())};(d,p)
}
fn glyphs(p:&Layout)->Vec<(char,i32,i32)>{
 p.runs.iter().flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()
}
#[test]
fn boundary_original_space_before_fragmented_word(){
 for wrap in ["anywhere","break-word"]{for space in ["normal","pre-line"]{
  let rule=format!("white-space:{space};overflow-wrap:{wrap}");
  let(_,p)=page("a ab<span>cd</span>",&rule,48,None);
  let(_,reference)=page("a<br>ab<span>cd</span>",&rule,48,None);
  println!("boundary original {wrap}/{space}: observed={:?} required={:?}",glyphs(&p),glyphs(&reference));
  assert_eq!(glyphs(&p),glyphs(&reference),"{wrap}/{space}: ordinary whitespace must precede emergency");
 }}
}
#[test]
fn boundary_original_markers_nested_and_hidden_preserve_word_opportunity(){
 for wrap in ["anywhere","break-word"]{for (content,reference)in[
  ("a ab<span></span><!--empty-->cd","a<br>ab<span></span><!--empty-->cd"),
  ("a <b>ab<span>cd</span></b>","a<br><b>ab<span>cd</span></b>"),
  ("a ab<span style='display:none'>hidden</span>cd","a<br>ab<span style='display:none'>hidden</span>cd"),
 ]{
  let rule=format!("overflow-wrap:{wrap}");let(_,p)=page(content,&rule,48,None);let(_,q)=page(reference,&rule,48,None);
  assert_eq!(glyphs(&p),glyphs(&q),"{wrap}/{content}");
 }}
}
#[test]
fn boundary_original_native_pen_spacing_and_fragmented_link_hits(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 for extra in [0,4,-2]{
  let half=font.shape("AVAV").with_letter_spacing(extra).width();let width=half*2+extra;
  let rule=format!("font:16px Geometry;line-height:20px;letter-spacing:{extra}px;overflow-wrap:anywhere");
  let(_,p)=page("A <a href='boundary-destination'>AVAV<span>AVAV</span></a>",&rule,width,Some(&fonts));
  let(_,q)=page("A<br><a href='boundary-destination'>AVAV<span>AVAV</span></a>",&rule,width,Some(&fonts));
  assert_eq!(glyphs(&p),glyphs(&q),"native spacing {extra}");
  for r in p.runs.iter().filter(|r|r.text.len()>1){
   assert_eq!(p.link_at(r.x+1,r.y+1),Some("boundary-destination"));
   assert_eq!(r.width(),font.shape(&r.text).with_letter_spacing(extra).width());
  }
 }
}
#[test]
fn boundary_controls_nowrap_pre_and_normal_word_priority(){
 for mode in ["nowrap","pre","preserve-breaks nowrap","break-spaces nowrap"]{
  let(_,p)=page("a ab<span>cd</span>",&format!("white-space:{mode};overflow-wrap:normal"),48,None);
  for wrap in ["anywhere","break-word"]{let(_,q)=page("a ab<span>cd</span>",&format!("white-space:{mode};overflow-wrap:{wrap}"),48,None);assert_eq!(glyphs(&p),glyphs(&q),"{mode}/{wrap}");}
 }
 let(_,p)=page("a ab<span>cd</span>","overflow-wrap:normal",48,None);
 let(_,q)=page("a<br>ab<span>cd</span>","overflow-wrap:normal",48,None);
 assert_eq!(glyphs(&p),glyphs(&q));assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),"aabcd");
}


#[test]
fn boundary_guard_closed_projected_children_do_not_move_visible_word(){
 for mode in ["normal","pre-line"]{for wrap in ["anywhere","break-word"]{
  let rule=format!("white-space:{mode};overflow-wrap:{wrap}");
  let(_,p)=page("a ab<details style='display:inline'><summary style='display:inline'></summary>hiddenword</details>",&rule,48,None);
  let(_,q)=page("a ab",&rule,48,None);
  assert_eq!(glyphs(&p),glyphs(&q),"closed children must not supply a visible word suffix: {mode}/{wrap}");
 }}
}
#[test]
fn boundary_guard_fragment_font_sizes_and_current_dom_order(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for extra in [-2,0,4]{
  let rule=format!("font:16px Geometry;letter-spacing:{extra}px;overflow-wrap:anywhere");
  let content="A <span style='font-size:18px'>AV</span><span style='font-size:20px'>AV</span>";
  let reference="A<br><span style='font-size:18px'>AV</span><span style='font-size:20px'>AV</span>";
  let f18=FontSpec::new(&fonts,&["Geometry".into()],400,false,18.0).unwrap();
  let f20=FontSpec::new(&fonts,&["Geometry".into()],400,false,20.0).unwrap();
  let width=f18.shape("AV").with_letter_spacing(extra).width()+f20.shape("AV").with_letter_spacing(extra).width()+extra;
  let(_,p)=page(content,&rule,width,Some(&fonts));let(_,q)=page(reference,&rule,width,Some(&fonts));assert_eq!(glyphs(&p),glyphs(&q),"mixed fonts/{extra}");
 }
 let(mut d,_)=page("a <span id=first>ab</span><span id=second>cd</span>","overflow-wrap:anywhere",48,None);
 let first=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let second=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("second")).unwrap();
 let parent=(0..d.nodes.len()).find(|&n|d.nodes[n].children.contains(&first)).unwrap();
 let a=d.nodes[parent].children.iter().position(|&n|n==first).unwrap();let b=d.nodes[parent].children.iter().position(|&n|n==second).unwrap();d.nodes[parent].children.swap(a,b);
 let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());let(_,q)=page("a<br><span>cd</span><span>ab</span>","overflow-wrap:anywhere",48,None);assert_eq!(glyphs(&p),glyphs(&q));
}
#[test]
fn boundary_guard_caller_budget_and_pre_cancelled_layout(){
 let d=crate::html::parse("<body style='margin:0'><div style='width:48px;overflow-wrap:anywhere'>a ab<span>cd</span></div></body>");
 fn build(d:&Document,work:&mut usize,copies:&mut usize)->Result<Layout,String>{
  let mut meter=css::CssBudget::new(work,copies);
  let mut prepared=prepare_viewport_cascade(d,400,480,1.0,&HashMap::new(),None,None,None)?;
  prepared.budget=Some(&mut meter);
  build_cascaded_viewport(prepared,&HashMap::new(),&Book::empty())
 }
 let allowance=10_000_000usize;let(mut work,mut copies)=(allowance,allowance);let p=build(&d,&mut work,&mut copies).unwrap();assert_eq!(glyphs(&p).iter().map(|x|x.0).collect::<String>(),"aabcd");
 let(units,bytes)=(allowance-work,allowance-copies);assert!(units>0&&bytes>=d.nodes.len()*std::mem::size_of::<usize>());
 let(mut work,mut copies)=(units,bytes);assert!(build(&d,&mut work,&mut copies).is_ok());assert_eq!((work,copies),(0,0));
 for(mut work,mut copies)in[(units-1,bytes),(units,bytes-1)]{assert!(build(&d,&mut work,&mut copies).is_err());}
 let interrupt=crate::javascript::ExecutionInterrupt::new();interrupt.cancel();
 let prepared=prepare_viewport_cascade(&d,400,480,1.0,&HashMap::new(),None,None,None).unwrap();
 assert!(format_viewport(prepared,&HashMap::new(),&Book::empty(),Some(&interrupt)).is_err());
}
