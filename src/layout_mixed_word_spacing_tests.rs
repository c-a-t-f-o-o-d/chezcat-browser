//! Original U0020 spacing witnesses in mixed Unicode preserved text.
use super::*;
fn page(markup:&str,rules:&str,zoom:f32)->(crate::html::Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:1000px;line-height:24px}}{rules}</style>{markup}"));let p=build_viewport(&d,1280,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn id(d:&crate::html::Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn positions(d:&crate::html::Document,p:&Layout,name:&str)->Vec<(char,i32,i32)>{let n=id(d,name);p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().map(move|(i,c)|(c,r.x+r.character_x(i),r.y))).collect()}
#[test]
fn mixed_spacing_original_fallback_spaces_lengths_and_inheritance(){
 for mode in ["pre","pre-wrap","break-spaces"]{for ch in ['é','Ω','中','😀']{for(value,extra)in[("8px",8),("-8px",-8),("calc(1em + 4px)",20)]{
  let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>  A{ch}A  BBB </div>"),"",1.0);let v=positions(&d,&p,"host");assert_eq!(v.len(),11);assert_eq!(v[2].1,80+2*(12+extra),"{mode}/{ch}/{value} leading");assert_eq!(v[7].1,116+4*(12+extra),"{mode}/{ch}/{value} interior");let n=id(&d,"host");assert_eq!(p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).map(TextRun::width).sum::<i32>(),72+5*(12+extra));
 }}}
 let(d,p)=page("<div style='font-size:20px;word-spacing:1em'><div id=host style='font-size:10px;white-space:pre'>AéA  BBB</div></div>","",1.0);assert_eq!(positions(&d,&p,"host")[5].1,150);
}
#[test]
fn mixed_spacing_original_native_font_positions_and_glyph_coverage(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre","pre-wrap","break-spaces"]{for size in [16.0,17.0,23.0]{for text in ["A é A","A Ω A","A 中 A","A 😀 A"]{for extra in [8,-8]{
  let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,size).unwrap();assert!(font.measure(" ")>0);let base=font.shape(text);
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#host{{font:{size}px Geometry;white-space:{mode};word-spacing:{extra}px;display:inline-block;color:#a02030}}</style><span id=host>{text}</span>"));let n=id(&d,"host");let p=build_viewport_with_fonts(&d,640,360,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();
  for(i,_)in text.chars().enumerate(){let spaces=text.chars().take(i).filter(|&c|c==' ').count()as i32;assert_eq!(r.character_x(i),base.x(i)+extra*spaces,"{mode}/{size}/{text}/{extra}/{i}");}
  assert_eq!(r.width(),base.width()+2*extra);assert_eq!(p.border_rects[n].unwrap().width,base.width()+2*extra);
  let mut actual=crate::paint::Canvas::new(640,100);actual.pixels.fill(0xffffff);r.shaped.as_ref().unwrap().draw(&mut actual,40,10,0xa02030);let mut expected=crate::paint::Canvas::new(640,100);expected.pixels.fill(0xffffff);
  for(i,_)in text.chars().enumerate(){let spaces=text.chars().take(i).filter(|&c|c==' ').count()as i32;base.draw_range(&mut expected,40+extra*spaces,10,0xa02030,i,i+1);}assert_eq!(actual.pixels,expected.pixels,"{mode}/{size}/{text}/{extra} glyphs");
 }}}}
}
#[test]
fn mixed_spacing_original_tabs_and_forced_lines(){
 for mode in ["pre","pre-wrap","break-spaces"]{let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:8px;tab-size:40px'>Aé \tB\nCΩ  D</div>"),"",1.0);let v=positions(&d,&p,"host");let b=v.iter().find(|x|x.0=='B').unwrap();let dd=v.iter().find(|x|x.0=='D').unwrap();assert_eq!((b.1,b.2),(160,3));assert_eq!((dd.1,dd.2),(144,27));}
}
#[test]
fn mixed_spacing_original_intrinsic_alignment_zoom_and_owners(){
 for mode in ["pre","pre-wrap","break-spaces"]{let(d,p)=page(&format!("<div id=host><span id=item style='display:inline-block;white-space:{mode};word-spacing:8px'>AéA  BBB</span></div>"),"",1.0);assert_eq!(p.border_rects[id(&d,"item")].unwrap().width,112);}
 for zoom in [0.5,1.0,2.0]{for align in ["left","center","right"]{let(d,p)=page(&format!("<div id=host style='width:200px;white-space:pre;word-spacing:8px;text-align:{align}'>AéA  BBB</div>"),"",zoom);let v=positions(&d,&p,"host");let word=3*(12.0*zoom).round()as i32;let gap=(12.0*zoom).round()as i32+(8.0*zoom).round()as i32;let occupied=2*word+2*gap;let shift=match align{"center"=>((200.0*zoom).round()as i32-occupied)/2,"right"=>(200.0*zoom).round()as i32-occupied,_=>0};assert_eq!(v[0].1,(80.0*zoom).round()as i32+shift);assert_eq!(v[5].1-v[0].1,word+2*gap);}}
 let(d,p)=page("<div id=host style='white-space:pre;word-spacing:8px'>AéA <span id=child style='word-spacing:24px'>BΩB </span>CCC</div>","",1.0);assert_eq!(positions(&d,&p,"child")[0].1,136);assert_eq!(positions(&d,&p,"host").iter().find(|x|x.0=='C').unwrap().1,208);
}
#[test]
fn mixed_spacing_original_character_hits_overlap(){
 let(d,p)=page("<div id=host style='white-space:pre;word-spacing:-16px'>Aé B</div>","",1.0);let n=id(&d,"host");let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();assert_eq!(r.character_x(3),20);assert_eq!(r.character_at(21),3);assert_eq!(r.width(),32);
}
#[test]
fn mixed_spacing_original_default_and_no_space_controls(){
 for mode in ["pre","pre-wrap","break-spaces"]{for value in ["normal","0px"]{let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>AéA  BBB</div>"),"",1.0);assert_eq!(positions(&d,&p,"host")[5].1,140);}
 let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:8px'>AéA</div>"),"",1.0);let n=id(&d,"host");let r=p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)).unwrap();assert_eq!(r.width(),36);assert_eq!(r.character_x(2),24);}
}
