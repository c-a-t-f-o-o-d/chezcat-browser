//! Original positioned decoded-image and image-button constraint controls.
use super::*;
fn size(button:bool,container:&str,rules:&str,hints:&str,zoom:f32)->((i32,i32),(i32,i32)) {
    let element=if button{"input type=image"}else{"img"};
    let d=crate::html::parse(&format!("<!doctype html><style>html,body,section,img,input{{margin:0;padding:0;border:0}}img,input{{display:block}}</style><section style='position:relative;height:100px;{container}'><{element} id=sheet {hints} src=original.ppm alt='Image action' style='position:absolute;left:0;top:0;{rules}'><div style='height:100px'></div></section>"));
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("sheet")).unwrap();
    let p=build_viewport(&d,400,400,zoom,&HashMap::new(),&HashMap::from([(n,(80,40))]));
    let content=if button {let c=p.controls.iter().find(|c|c.node==n).unwrap();let i=c.image.as_ref().unwrap();assert_eq!(p.control_at(c.x,c.y),Some(n));assert_eq!(p.control_at(c.x+c.width,c.y),None);(i.width,i.height)}
        else {p.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap()};
    let outer=p.border_rects[n].unwrap();(content,(outer.width,outer.height))
}
#[test]
fn positioned_decoded_images_and_buttons_apply_ratio_constraints_before_used_styles() {
    for button in [false,true] {for zoom in [0.5,1.0,2.0] {for (rules,w,h) in [
        ("max-height:20%",40,20),("min-height:80%",160,80),
        ("max-width:60px;max-height:20%",40,20),
        ("min-height:80%;max-height:20%",160,80),
        ("max-width:40px;min-height:80%",40,80),("min-width:120px;max-height:20%",120,20),
        ("max-height:calc(20% + 10px)",60,30),("min-height:calc(50% + 10px)",120,60),
        ("height:100px;max-height:25%",50,25),("height:30px;min-height:60px",120,60),
        ("height:50%;max-height:20%",40,20),("width:100px;max-width:60px",60,30),
        ("width:100px;min-height:80%",100,80),("height:100px;max-width:60px",60,100),
        ("width:100px;height:80px;max-height:25%",100,25)] {
        let actual=size(button,"",rules,"",zoom);let expected_height=(h as f32*zoom).round() as i32;
        // Layout rounds the definite height bound in device pixels before
        // deriving automatic width from the decoded 2:1 ratio.
        let expected_width=if rules=="height:100px;max-height:25%" {expected_height*2}else{(w as f32*zoom).round() as i32};
        let expected=(expected_width,expected_height);
        println!("positioneddecoded button={button} zoom={zoom} {rules} observed={actual:?}");assert_eq!(actual,(expected,expected),"{rules}");
    }
    let content=((40.0*zoom) as i32,(20.0*zoom) as i32);let outer=((52.0*zoom) as i32,(32.0*zoom) as i32);
    assert_eq!(size(button,"","box-sizing:border-box;max-height:32px;padding:4px;border:2px solid red","",zoom),(content,outer));
    }}
    for button in [false,true] {
        assert_eq!(size(button,"padding:10px;border:5px solid red","max-height:25%","",1.0),((60,30),(60,30)),"positioned padding-box basis");
        assert_eq!(size(button,"height:auto","max-height:20%","",1.0),((40,20),(40,20)),"resolved auto-height containing basis");
    }
}
#[test]
fn fixed_decoded_images_and_buttons_constrain_ratio_against_viewport_height() {
    for button in [false,true] {for zoom in [0.5,1.0,2.0] {for (rules,expected) in [
        ("position:fixed;max-height:2.5%",(20,10)),
        ("position:fixed;min-height:25%",(200,100)),
        ("position:fixed;height:25%;max-height:10%",(80,40))] {
        let actual=size(button,"",rules,"",zoom);println!("fixeddecoded button={button} zoom={zoom} {rules} observed={actual:?}");assert_eq!(actual,(expected,expected));
    }}}
}
#[test]
fn positioned_decoded_images_and_buttons_preserve_fixed_axes_and_hints() {
    for button in [false,true] {for zoom in [0.5,1.0,2.0] {for (rules,hints,w,h) in [
        ("width:60px;height:30px;max-height:20px","",60,20),
        ("width:100px;height:100px;max-height:20px","",100,20),
        ("height:30px;max-width:40px","",40,30),
        ("width:100px;max-height:20px","",100,20),
        ("width:120px;height:50%","",120,50),
        ("max-height:20px","width=60 height=30",60,20)] {
        let expected=((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32);assert_eq!(size(button,"",rules,hints,zoom),(expected,expected),"{rules}/{hints}");
    }
    let content=((88.0*zoom) as i32,(38.0*zoom) as i32);let outer=((100.0*zoom) as i32,(50.0*zoom) as i32);
    assert_eq!(size(button,"","box-sizing:border-box;width:100px;height:60px;padding:4px;border:2px solid red;max-height:50px","",zoom),(content,outer));
    }}
}
