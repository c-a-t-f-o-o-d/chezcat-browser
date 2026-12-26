//! Original retained Unicode word separator geometry witnesses.
use super::*;
const SEPARATORS:[char;6]=['\u{a0}','\u{1361}','\u{10100}','\u{10101}','\u{1039f}','\u{1091f}'];
fn page(markup:&str,rules:&str,zoom:f32)->(crate::html::Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:1000px;line-height:24px}}{rules}</style>{markup}"));let p=build_viewport(&d,1280,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn id(d:&crate::html::Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn positions(d:&crate::html::Document,p:&Layout,name:&str)->Vec<(char,i32,i32)>{let n=id(d,name);p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
// Repoint the original in-house fixture's single U0020 cmap group. The directory,
// table length and glyph count stay unchanged; rebuild its checksums afterward.
fn separator_font(separator:char,zero:bool)->crate::font::Font{
 let mut bytes=crate::font::tests::fixture_font();
 let read32=|b:&[u8],at:usize|u32::from_be_bytes(b[at..at+4].try_into().unwrap())as usize;
 let count=u16::from_be_bytes(bytes[4..6].try_into().unwrap())as usize;
 let mut head=0;
 for i in 0..count{let at=12+i*16;let start=read32(&bytes,at+8);
  if &bytes[at..at+4]==b"cmap"{bytes[start+28..start+32].copy_from_slice(&(separator as u32).to_be_bytes());bytes[start+32..start+36].copy_from_slice(&(separator as u32).to_be_bytes());
   // Keep format-12 groups sorted after replacing the first mapping.
   let groups=read32(&bytes,start+24);let mut entries=bytes[start+28..start+28+groups*12].chunks_exact(12).map(|c|<[u8;12]>::try_from(c).unwrap()).collect::<Vec<_>>();entries.sort_by_key(|c|u32::from_be_bytes(c[..4].try_into().unwrap()));for(j,e)in entries.iter().enumerate(){bytes[start+28+j*12..start+40+j*12].copy_from_slice(e);}}
  if &bytes[at..at+4]==b"hmtx"&&zero{bytes[start+4..start+6].copy_from_slice(&0u16.to_be_bytes());}
  if &bytes[at..at+4]==b"head"{head=start;}
 }
 bytes[head+8..head+12].fill(0);
 let checksum=|b:&[u8]|b.chunks(4).fold(0u32,|s,c|{let mut w=[0u8;4];w[..c.len()].copy_from_slice(c);s.wrapping_add(u32::from_be_bytes(w))});
 for i in 0..count{let at=12+i*16;let start=read32(&bytes,at+8);let len=read32(&bytes,at+12);let sum=checksum(&bytes[start..start+len]);bytes[at+4..at+8].copy_from_slice(&sum.to_be_bytes());}
 let adjustment=0xb1b0afbau32.wrapping_sub(checksum(&bytes));bytes[head+8..head+12].copy_from_slice(&adjustment.to_be_bytes());
 let font=crate::font::Font::parse(&bytes).unwrap();assert_eq!(font.glyph_index(separator),1);assert_eq!(font.advance(1,20.0),if zero{0.0}else{6.0});font
}
#[test]
fn separator_spacing_original_fallback_modes_signed_and_inherited(){
 for mode in ["normal","nowrap","pre-line","pre","pre-wrap","break-spaces"]{for separator in SEPARATORS{for(value,extra)in[("8px",8),("-8px",-8),("calc(1em + 4px)",20)]{
  let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>{separator}AA{separator}BB{separator}</div>"),"",1.0);let v=positions(&d,&p,"host");assert_eq!(v.len(),7);assert_eq!(v[1].1,92+extra,"{mode}/{separator}/{value} leading");assert_eq!(v[4].1,128+2*extra,"{mode}/{separator}/{value} interior");let n=id(&d,"host");assert_eq!(p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).map(TextRun::width).sum::<i32>(),84+3*extra);
 }}}
 let(d,p)=page("<div style='font-size:20px;word-spacing:1em'><div id=host style='font-size:10px;white-space:normal'>AA\u{a0}BB</div></div>","",1.0);assert_eq!(positions(&d,&p,"host")[3].1,118);
}
#[test]
fn separator_spacing_original_native_positions_and_glyph_coverage(){
 for separator in SEPARATORS{let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(separator_font(separator,false))).unwrap();
 for mode in ["normal","nowrap","pre","pre-wrap","break-spaces"]{for size in [16.0,17.0,23.0]{for extra in [8,-4]{
  let text=format!("A{separator}VA{separator}A");let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,size).unwrap();let base=font.shape(&text);
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#host{{font:{size}px Geometry;white-space:{mode};word-spacing:{extra}px;display:inline-block;color:#a02030}}</style><span id=host>{text}</span>"));let n=id(&d,"host");let p=build_viewport_with_fonts(&d,640,360,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();
  for(i,_)in text.chars().enumerate(){let count=text.chars().take(i).filter(|&c|c==separator).count()as i32;assert_eq!(r.character_x(i),base.x(i)+extra*count,"{mode}/{size}/{separator}/{extra}/{i}");}assert_eq!(r.width(),base.width()+2*extra);assert_eq!(p.border_rects[n].unwrap().width,base.width()+2*extra);
  let mut actual=crate::paint::Canvas::new(640,100);actual.pixels.fill(0xffffff);r.shaped.as_ref().unwrap().draw(&mut actual,40,10,0xa02030);let mut expected=crate::paint::Canvas::new(640,100);expected.pixels.fill(0xffffff);for(i,_)in text.chars().enumerate(){let count=text.chars().take(i).filter(|&c|c==separator).count()as i32;base.draw_range(&mut expected,40+extra*count,10,0xa02030,i,i+1);}assert_eq!(actual.pixels,expected.pixels);
 }}}}
}
#[test]
fn separator_spacing_original_zero_advance_native_control(){
 for separator in SEPARATORS{let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(separator_font(separator,true))).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,17.0).unwrap();let text=format!("A{separator}VA");let base=font.shape(&text);
  for extra in [-20,8]{let shape=font.shape(&text).with_word_spacing(extra);assert_eq!(shape.width(),base.width());for i in 0..=4{assert_eq!(shape.x(i),base.x(i));}let mut plain=crate::text::Pen::default();let mut spaced=crate::text::Pen::default();for c in text.chars(){assert_eq!(font.advance_pen_letter_spaced(&mut spaced,c,extra,0),font.advance_pen(&mut plain,c));}}
 }
}
#[test]
fn separator_spacing_original_intrinsic_alignment_zoom(){
 for mode in ["normal","nowrap","pre-line","pre","pre-wrap","break-spaces"]{for separator in SEPARATORS{let(d,p)=page(&format!("<div id=host><span id=item style='display:inline-block;white-space:{mode};word-spacing:8px'>AA{separator}BB</span></div>"),"",1.0);assert_eq!(p.border_rects[id(&d,"item")].unwrap().width,68,"{mode}/{separator}");}}
 for zoom in [0.5,1.0,2.0]{for align in ["left","center","right"]{let(d,p)=page(&format!("<div id=host style='width:200px;white-space:pre;word-spacing:8px;text-align:{align}'>AA\u{a0}BB</div>"),"",zoom);let v=positions(&d,&p,"host");let cell=(12.0*zoom).round()as i32;let extra=(8.0*zoom).round()as i32;let width=5*cell+extra;let shift=match align{"center"=>((200.0*zoom).round()as i32-width)/2,"right"=>(200.0*zoom).round()as i32-width,_=>0};assert_eq!(v[0].1,(80.0*zoom).round()as i32+shift);assert_eq!(v[3].1-v[0].1,3*cell+extra);}}
}
#[test]
fn separator_spacing_original_character_overlap(){
 let(d,p)=page("<div id=host style='white-space:pre;word-spacing:-16px'>AA\u{a0}B</div>","",1.0);let n=id(&d,"host");let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();assert_eq!(r.character_x(3),20);assert_eq!(r.character_at(21),3);assert_eq!(r.width(),32);
}
#[test]
fn separator_spacing_original_exclusions_and_default_controls(){
 for mode in ["normal","pre","pre-wrap","break-spaces"]{for separator in ['\u{2000}','\u{2003}','\u{200a}','\u{3000}','\u{200b}','é','。']{let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:8px'>AA{separator}BB</div>"),"",1.0);let v=positions(&d,&p,"host");assert_eq!(v[3].1,116);let n=id(&d,"host");assert_eq!(p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).map(TextRun::width).sum::<i32>(),60);}
 for separator in SEPARATORS{for value in ["normal","0px"]{let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>AA{separator}BB</div>"),"",1.0);assert_eq!(positions(&d,&p,"host")[3].1,116);}}}
}

#[test]
fn separator_spacing_candidate_coordinate_ceiling_intrinsic_matches_run(){
 let text=format!("{}A","\u{a0}".repeat(50_000));
 let(d,p)=page(&format!("<div id=host><span id=item style='display:inline-block;white-space:nowrap;word-spacing:-10px'>{text}</span></div>"),"",2.0);
 let n=id(&d,"item");let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();assert_eq!(r.text.chars().count(),50_001);assert_eq!(r.width(),0);assert_eq!(p.border_rects[n].unwrap().width,0);assert_eq!(r.character_x(50_000),0);
}
