//! Original decoded empty-content outer-box and flow controls.
use super::*;
fn probe(button:bool,display:&str,position:&str,rules:&str,hints:&str,zoom:f32)->(Option<(i32,i32)>,Option<(i32,i32)>) {
 let element=if button{"input type=image"}else{"img"};
 let d=crate::html::parse(&format!("<!doctype html><style>html,body,section,img,input{{margin:0;padding:0;border:0}}section{{height:200px}}img,input{{display:{display}}}</style><section><{element} id=sheet {hints} src=original.ppm alt='Image action' style='position:{position};padding:4px;border:2px solid red;box-sizing:border-box;{rules}'></section>"));
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("sheet")).unwrap();
 let p=build_viewport(&d,400,400,zoom,&HashMap::new(),&HashMap::from([(n,(80,40))]));
 let content=if button{p.controls.iter().find(|c|c.node==n).map(|c|{assert_eq!(p.control_at(c.x,c.y),Some(n));assert_eq!(p.control_at(c.x+c.width,c.y),None);let i=c.image.as_ref().unwrap();(i.width,i.height)})}else{p.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None})};
 (content,p.border_rects[n].map(|r|(r.width,r.height)))
}
fn scaled(w:i32,h:i32,z:f32)->(i32,i32){((w as f32*z).round()as i32,(h as f32*z).round()as i32)}
fn empty_cases(button:bool){
 for display in ["block","inline","inline-block"]{for position in ["static","relative"]{for z in [0.5,1.0,1.5,2.0]{for (hints,rules,cw,ch,ow,oh) in [
 ("width=8 height=8","",0,0,12,12),
 ("","width:8px;height:40px",0,28,12,40),
 ("","width:40px;height:8px",28,0,40,12),
 ("","width:80px;height:40px;max-width:0;max-height:0",0,0,12,12),
 ("","box-sizing:content-box;width:0;height:20px",0,20,12,32)]{
 let actual=probe(button,display,position,rules,hints,z);println!("emptyimage button={button} {display} {position} zoom={z} {hints} {rules} observed={actual:?}");assert_eq!(actual,(Some(scaled(cw,ch,z)),Some(scaled(ow,oh,z))));
 }}}}
}
#[test]fn decoded_empty_image_outer_boxes_survive_normal_flow(){empty_cases(false)}
#[test]fn decoded_empty_image_control_outer_boxes_survive_normal_flow(){empty_cases(true)}
#[test]fn decoded_empty_image_box_controls_preserve_positive_positioned_and_absent_boxes(){
 for button in [false,true]{for z in [0.5,1.0,1.5,2.0]{
  for display in ["block","inline","inline-block"]{assert_eq!(probe(button,display,"static","","width=80 height=40",z),(Some(scaled(68,28,z)),Some(scaled(80,40,z))));}
  for position in ["absolute","fixed"]{assert_eq!(probe(button,"block",position,"","width=8 height=8",z),(Some((0,0)),Some(scaled(12,12,z))));}
  for rules in ["width:0;height:0;padding:0;border:0","display:none;width:8px;height:8px"]{assert_eq!(probe(button,"block","static",rules,"",z),(None,None));}
 }}
}
