//! Original horizontal Latin letter-spacing consumer witnesses.
use super::*;
fn page(markup:&str,rules:&str,zoom:f32)->(crate::html::Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:1000px;line-height:24px}}{rules}</style>{markup}"));let p=build_viewport(&d,1280,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn id(d:&crate::html::Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn points(d:&crate::html::Document,p:&Layout,name:&str)->Vec<(char,i32,i32)>{let n=id(d,name);p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn letter_spacing_original_fallback_signed_modes_and_line_edges(){
 for mode in ["normal","nowrap","pre-line","pre","pre-wrap","break-spaces"]{for(value,extra)in[("8px",8),("-4px",-4),("calc(1em + 4px)",20)]{
  let(d,p)=page(&format!("<div id=host style='white-space:{mode};letter-spacing:{value}'>AVA</div>"),"",1.0);let v=points(&d,&p,"host");assert_eq!(v.len(),3);assert_eq!(v[0].1,80);assert_eq!(v[1].1,92+extra,"{mode}/{value}");assert_eq!(v[2].1,104+2*extra);let n=id(&d,"host");assert_eq!(p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).map(TextRun::width).sum::<i32>(),36+2*extra,"no line edge contribution");
 }}
}
#[test]
fn letter_spacing_original_native_kerning_and_glyph_coverage(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for size in [16.0,17.0,23.0]{for extra in [8,-4]{let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,size).unwrap();let base=font.shape("AVA");
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#host{{font:{size}px Geometry;letter-spacing:{extra}px;display:inline-block;color:#a02030}}</style><span id=host>AVA</span>"));let n=id(&d,"host");let p=build_viewport_with_fonts(&d,640,360,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();
  for i in 0..3{assert_eq!(r.character_x(i),base.x(i)+extra*i as i32,"{size}/{extra}/{i}");}assert_eq!(r.width(),base.width()+2*extra);assert_eq!(p.border_rects[n].unwrap().width,(base.width()+2*extra).max(0));
  let mut actual=crate::paint::Canvas::new(640,100);actual.pixels.fill(0xffffff);r.shaped.as_ref().unwrap().draw(&mut actual,40,10,0xa02030);let mut expected=crate::paint::Canvas::new(640,100);expected.pixels.fill(0xffffff);for i in 0..3{base.draw_range(&mut expected,40+extra*i as i32,10,0xa02030,i,i+1);}assert_eq!(actual.pixels,expected.pixels);
 }}
}
#[test]
fn letter_spacing_original_inline_average_spaces_wrap_and_forced_lines(){
 let(d,p)=page("<div id=host style='letter-spacing:4px'>AA<span id=child style='letter-spacing:12px'>BB</span><span id=last style='letter-spacing:0'>CC</span></div>","",1.0);assert_eq!(points(&d,&p,"host")[0].1,80);assert_eq!(points(&d,&p,"child")[0].1,116);assert_eq!(points(&d,&p,"last")[0].1,158);
 let(d,p)=page("<div id=host style='letter-spacing:8px'> AAA  BBB </div>","",1.0);let v=points(&d,&p,"host");assert_eq!(v.len(),6);assert_eq!(v[0].1,80);assert_eq!(v[3].1,160);
 let(d,p)=page("<div id=host style='width:120px;letter-spacing:8px'>AAA BBB</div>","",1.0);let v=points(&d,&p,"host");assert_eq!((v[3].1,v[3].2-v[0].2),(80,24));
 let(d,p)=page("<div id=host style='white-space:pre-line;letter-spacing:8px'>AAA\nBBB</div>","",1.0);let v=points(&d,&p,"host");assert_eq!((v[3].1,v[3].2-v[0].2),(80,24));
}
#[test]
fn letter_spacing_original_intrinsic_alignment_zoom_and_inheritance(){
 for mode in ["normal","nowrap","pre-line","pre","pre-wrap","break-spaces"]{let(d,p)=page(&format!("<div id=host><span id=item style='display:inline-block;white-space:{mode};letter-spacing:8px'>AAA BBB</span></div>"),"",1.0);assert_eq!(p.border_rects[id(&d,"item")].unwrap().width,132,"{mode}");}
 for zoom in [0.5,1.0,2.0]{for align in ["left","center","right"]{let(d,p)=page(&format!("<div id=host style='width:200px;letter-spacing:8px;text-align:{align}'>AAA</div>"),"",zoom);let v=points(&d,&p,"host");let cell=(12.0*zoom).round()as i32;let extra=(8.0*zoom).round()as i32;let width=3*cell+2*extra;let shift=match align{"center"=>((200.0*zoom).round()as i32-width)/2,"right"=>(200.0*zoom).round()as i32-width,_=>0};assert_eq!(v[0].1,(80.0*zoom).round()as i32+shift);assert_eq!(v[1].1-v[0].1,cell+extra);}}
 for(extra,step)in[("",26),("letter-spacing:var(--Spacing)",18),("letter-spacing:9px;letter-spacing:var(--missing)",26),("letter-spacing:initial",6),("letter-spacing:unset",26),("letter-spacing:8px;letter-spacing:bad!important",14)]{let(d,p)=page(&format!("<div style='font-size:20px;letter-spacing:1em;--Spacing:12px'><div id=host style='font-size:10px;{extra}'>AAA</div></div>"),"",1.0);let v=points(&d,&p,"host");assert_eq!(v[1].1-v[0].1,step,"{extra}");}
 let(d,p)=page("<div id=host style='letter-spacing:revert-layer'>AAA</div>","#host{letter-spacing:16px}",1.0);let v=points(&d,&p,"host");assert_eq!(v[1].1-v[0].1,28);
}
#[test]
fn letter_spacing_original_signed_character_overlap(){
 let(d,p)=page("<div id=host style='white-space:pre;letter-spacing:-16px'>AAAA</div>","",1.0);let n=id(&d,"host");let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();assert_eq!(r.character_x(3),-12);assert_eq!(r.character_at(-11),3);assert_eq!(r.width(),0);
}
#[test]
fn letter_spacing_original_default_and_complex_pair_controls(){
 for value in ["normal","0px"]{for mode in ["normal","pre","pre-wrap","break-spaces"]{let(d,p)=page(&format!("<div id=host style='white-space:{mode};letter-spacing:{value}'>AVA</div>"),"",1.0);let v=points(&d,&p,"host");assert_eq!(v[1].1,92);assert_eq!(v[2].1,104);}}
 // No general grapheme, bidi or cursive shaping acceptance is inferred.
 for text in ["العربية","A\u{301}B","A\u{200b}B","é漢字"]{let(d,p)=page(&format!("<div id=host style='white-space:pre;letter-spacing:8px'>{text}</div>"),"",1.0);let v=points(&d,&p,"host");for(i,(_,x,_))in v.iter().enumerate(){assert_eq!(*x,80+12*i as i32);}}
}

// Horizontal text boundary, intrinsic and guarded preview regression checks.
#[test]
fn letter_spacing_candidate_nested_word_minima_and_whitespace_boundaries(){
 for mode in ["normal","pre-line","pre-wrap"]{for text in ["AAA <span>BBB</span>CCC","AAA <span><em>BBB</em></span>CCC","AAA <span>BBB<span></span></span>CCC","<span>AAA BBB</span>CCC"]{
  let(d,p)=page(&format!("<div id=host style='display:flex;width:1px;letter-spacing:8px;white-space:{mode}'><span id=item>{text}</span></div>"),"",1.0);let n=id(&d,"item");assert_eq!(p.border_rects[n].unwrap().width,112,"{mode}/{text}");
 }}
 for text in ["AA<span>BB</span>CC","AA<span></span>BB<!--empty-->CC","<span>AA<span>BB</span></span>CC"]{
  let(d,p)=page(&format!("<div id=host style='display:flex;width:1px;letter-spacing:8px'><span id=item>{text}</span></div>"),"",1.0);assert_eq!(p.border_rects[id(&d,"item")].unwrap().width,112,"{text}");
 }
 let(d,p)=page("<div id=host><span id=item style='display:inline-block;letter-spacing:4px'>AA<span id=child style='letter-spacing:12px'>BB</span><span id=last style='letter-spacing:0'>CC</span></span></div>","",1.0);assert_eq!(p.border_rects[id(&d,"item")].unwrap().width,102);assert_eq!(points(&d,&p,"last")[0].1,158);
}
#[test]
fn letter_spacing_candidate_collapsed_space_owner_and_preserved_tab_barriers(){
 for mode in ["normal","nowrap","pre-line"]{
  let(d,p)=page(&format!("<div id=host style='letter-spacing:4px;white-space:{mode}'>AA <span id=child style='letter-spacing:12px'>BB </span>CC</div>"),"",1.0);assert_eq!(points(&d,&p,"child")[0].1,132);assert_eq!(points(&d,&p,"host")[2].1,200);
 }
 for mode in ["pre","pre-wrap","break-spaces"]{
  let(d,p)=page(&format!("<div id=host style='letter-spacing:8px;white-space:{mode};tab-size:80px'>AA\tBB\nCC</div>"),"",1.0);let v=points(&d,&p,"host");let b=v.iter().find(|x|x.0=='B').unwrap();let cc=v.iter().find(|x|x.0=='C').unwrap();assert_eq!(b.1,160,"{mode}");assert_eq!((cc.1,cc.2-v[0].2),(80,24));
 }
}
#[test]
fn letter_spacing_candidate_bounded_chunk_continuity_and_preserved_wrap(){
 for mode in ["normal","nowrap","pre","pre-wrap","break-spaces"]{
  let text="A".repeat(4098);let(d,p)=page(&format!("<div id=host style='letter-spacing:3px;white-space:{mode}'>{text}</div>"),"",1.0);let v=points(&d,&p,"host");assert_eq!(v.len(),4098);for index in [0,1,4095,4096,4097]{assert_eq!((v[index].1,v[index].2),(80+15*index as i32,v[0].2),"{mode}/{index}");}
 }
 for mode in ["pre-wrap","break-spaces"]{
  let(d,p)=page(&format!("<div id=host style='letter-spacing:8px;white-space:{mode};width:150px'>AAA BBB CCC</div>"),"",1.0);let v=points(&d,&p,"host");let c=v.iter().find(|x|x.0=='C').unwrap();assert_eq!((c.1,c.2-v[0].2),(80,24),"{mode}");
 }
}
#[test]
fn letter_spacing_candidate_preview_cancellation_and_native_pen_positions(){
 let text="A".repeat(crate::text::MAX_SHAPED_CHARACTERS+1);let calls=std::cell::Cell::new(0usize);let next=preserved_letter_preview(&text,None,12,crate::text::Pen::default(),0,0,false,3,||{calls.set(calls.get()+1);calls.get()<3});assert!(next.is_none());assert_eq!(calls.get(),3);
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,17.0).unwrap();
 for text in ["AVA A","A\tVA","A\u{301}V"]{for letter in [-16,-4,0,3,8]{let shape=font.shape(text).with_word_spacing(5).with_letter_spacing(letter);let mut pen=crate::text::Pen::default();let mut width=0;for c in text.chars(){width=font.advance_pen_letter_spaced(&mut pen,c,5,letter);}assert_eq!(width,shape.width(),"{text}/{letter}");}}
}
