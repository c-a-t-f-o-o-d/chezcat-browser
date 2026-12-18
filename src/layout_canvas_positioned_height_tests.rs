//! Original positioned canvas percentage-basis and ratio controls.
use super::*;
fn page(container:&str,style:&str,zoom:f32)->(crate::html::Document,Layout) {
    let mut d=crate::html::parse(&format!("<!doctype html><html><head><style>html,body,section,canvas{{margin:0;padding:0;border:0}}canvas{{display:block}}</style></head><body><section style='position:relative;{container}'><canvas id=sheet width=80 height=40 style='position:absolute;left:0;top:0;{style}'></canvas><div style='height:100px'></div></section></body></html>"));d.scripting_enabled=true;
    let p=build_viewport(&d,400,400,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn image(d:&crate::html::Document,p:&Layout)->(i32,i32) {
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("sheet")).unwrap();
    p.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap()
}
#[test]
fn canvas_positioned_percentages_use_containing_height_before_automatic_width() {
    for zoom in [0.5,1.0,2.0] {for (style,w,h) in [
        ("height:50%",100,50),("height:calc(50% + 10px)",120,60),
        ("max-height:20%",40,20),("max-height:calc(20% + 10px)",60,30),
        ("min-height:80%",160,80),("min-height:80%;max-height:20%",160,80),
        ("height:50%;max-height:20%",40,20),("height:50%;min-height:80%",160,80),
        ("height:50%;box-sizing:border-box;padding:4px;border:2px solid red",76,38)] {
        let(d,p)=page("height:100px",style,zoom);let actual=image(&d,&p);println!("positionedcanvas {style} zoom={zoom} observed={actual:?}");
        assert_eq!(actual,((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32),"{style} zoom={zoom}");
    }}
    let(d,p)=page("height:100px;padding:10px;border:5px solid red","height:50%",1.0);assert_eq!(image(&d,&p),(120,60),"positioned containing basis includes padding and excludes border");
    let(d,p)=page("height:auto","height:50%",1.0);assert_eq!(image(&d,&p),(100,50),"positioned percentages use resolved auto-height containing block");
}
#[test]
fn canvas_fixed_percentages_use_viewport_height_for_automatic_width() {
    for zoom in [0.5,1.0,2.0] {for (style,expected) in [
        ("position:fixed;height:25%",(200,100)),
        ("position:fixed;min-height:25%",(200,100)),
        ("position:fixed;max-height:2.5%",(20,10))] {
        let(d,p)=page("height:100px",style,zoom);let actual=image(&d,&p);println!("fixedcanvas {style} zoom={zoom} observed={actual:?}");assert_eq!(actual,expected,"viewport-relative percentage is already in layout coordinates");
    }}
}
#[test]
fn canvas_positioned_retains_fixed_axes_pixels_and_width_percentages() {
    for zoom in [0.5,1.0,2.0] {for (style,w,h) in [
        ("",80,40),("width:100px",100,50),("height:20px",40,20),
        ("width:100px;height:20px",100,20),
        ("width:120px;height:100px;max-height:25%",120,25),
        ("width:100px;min-height:80%",100,80),
        ("width:100px;max-height:20%",100,20)] {
        let(d,p)=page("height:100px",style,zoom);assert_eq!(image(&d,&p),((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32),"{style} zoom={zoom}");
    }}
    let(d,p)=page("height:100px;width:200px","width:50%",1.0);assert_eq!(image(&d,&p),(100,50));
}
