//! Original positioned decoded image dimension-hint box sizing controls.
use super::*;
fn size(button:bool,rules:&str,hints:&str,zoom:f32)->((i32,i32),(i32,i32)) {
 let element=if button{"input type=image"}else{"img"};
 let d=crate::html::parse(&format!("<!doctype html><style>html,body,section,img,input{{margin:0;padding:0;border:0}}img,input{{display:block}}</style><section style='position:relative;height:200px'><{element} id=sheet {hints} src=original.ppm alt='Image action' style='position:absolute;left:0;top:0;padding:4px;border:2px solid red;box-sizing:border-box;{rules}'></section>"));
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("sheet")).unwrap();
 let p=build_viewport(&d,400,400,zoom,&HashMap::new(),&HashMap::from([(n,(80,40))]));
 let content=if button {let c=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(c.x,c.y),Some(n));assert_eq!(p.control_at(c.x+c.width,c.y),None);c.image.as_ref().map(|i|(i.width,i.height)).unwrap_or_default()}
 else {p.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap_or_default()};
 let outer=p.border_rects[n].unwrap();(content,(outer.width,outer.height))
}
fn scaled(w:i32,h:i32,zoom:f32)->(i32,i32){((w as f32*zoom).round()as i32,(h as f32*zoom).round()as i32)}
#[test]
fn positioned_image_dimension_hints_apply_border_box_edges_once(){
 for button in [false,true]{for position in ["absolute","fixed"]{for zoom in [0.5,1.0,1.5,2.0]{for (hints,extra,cw,ch,ow,oh) in [
 ("width=100 height=60","",88,48,100,60),
 ("width=100","",88,44,100,56),
 ("height=60","",96,48,108,60),
 ("width=100","max-height:30px",88,18,100,30),
 ("width=100 height=60","width:120px",108,48,120,60),
 ("width=100 height=60","height:80px",88,68,100,80)]{
 let rules=format!("position:{position};{extra}");let actual=size(button,&rules,hints,zoom);println!("positionedhint button={button} {position} zoom={zoom} {hints} {extra} observed={actual:?}");assert_eq!(actual,(scaled(cw,ch,zoom),scaled(ow,oh,zoom)),"{hints}/{rules}");
 }}}}
}
#[test]
fn positioned_image_dimension_hint_controls_preserve_css_content_box_and_bounds(){
 for button in [false,true]{for position in ["absolute","fixed","relative"]{for zoom in [0.5,1.0,1.5,2.0]{for (extra,cw,ch,ow,oh) in [
 ("width:120px;height:80px",108,68,120,80),
 ("box-sizing:content-box",100,60,112,72),
 ("max-width:80px;max-height:40px",68,28,80,40),
 ("min-width:120px;min-height:80px",108,68,120,80)]{
 let rules=format!("position:{position};{extra}");assert_eq!(size(button,&rules,"width=100 height=60",zoom),(scaled(cw,ch,zoom),scaled(ow,oh,zoom)),"button={button} zoom={zoom} {rules}");
 }}}}
}
#[test]
fn positioned_image_dimension_hints_floor_content_at_zero(){
 for button in [false,true]{for position in ["absolute","fixed"]{for zoom in [0.5,1.0,1.5,2.0]{
 assert_eq!(size(button,&format!("position:{position}"),"width=8 height=8",zoom),((0,0),scaled(12,12,zoom)),"button={button} zoom={zoom} {position}");
 }}}
}
