//! Original canvas intrinsic-ratio constraint controls.
use super::*;
fn page(container:&str,style:&str,attrs:&str,zoom:f32)->(crate::html::Document,Layout) {
    let mut doc=crate::html::parse(&format!("<!doctype html><html><head><style>html,body,section,canvas{{margin:0;padding:0;border:0}}canvas{{display:block}}</style></head><body><section style='{container}'><canvas id=sheet {attrs} style='{style}'></canvas></section></body></html>"));doc.scripting_enabled=true;
    let p=build_viewport(&doc,400,400,zoom,&HashMap::new(),&HashMap::new());(doc,p)
}
fn image(d:&crate::html::Document,p:&Layout)->(i32,i32) {
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("sheet")).unwrap();
    p.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap()
}
#[test]
fn canvas_intrinsic_ratio_handles_constraint_table_and_definite_axis_order() {
    for zoom in [0.5,1.0,2.0] {for (style,w,h) in [
        ("max-height:20px",40,20),("min-height:80px",160,80),
        ("max-width:60px;max-height:20px",40,20),("max-width:40px;max-height:30px",40,20),
        ("min-width:100px;min-height:80px",160,80),("min-width:200px;min-height:60px",200,100),
        ("min-width:120px;max-height:20px",120,20),("max-width:40px;min-height:80px",40,80),
        ("min-height:80px;max-height:20px",160,80),
        ("height:100px;min-height:120px",240,120),("height:100px;max-height:20px",40,20),
        ("max-height:25%",40,20),("max-height:calc(25% + 10px)",60,30),
        ("max-height:32px;box-sizing:border-box;padding:4px;border:2px solid red",40,20)] {
        let(d,p)=page("height:80px",style,"width=80 height=40",zoom);let actual=image(&d,&p);println!("canvasratio {style} zoom={zoom} observed={actual:?}");
        assert_eq!(actual,((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32),"{style} zoom={zoom}");
    }}
}
#[test]
fn canvas_ratio_preserves_fixed_axes_zero_dimensions_and_raw_large_ratios() {
    for zoom in [0.5,1.0,2.0] {for (style,w,h) in [
        ("",80,40),("max-width:60px",60,30),("min-width:100px",100,50),
        ("width:100px;max-width:60px",60,30),("width:100px;min-height:80px",100,80),
        ("height:100px;max-width:60px",60,100),("width:100px;height:100px;max-height:20px",100,20)] {
        let(d,p)=page("height:80px",style,"width=80 height=40",zoom);assert_eq!(image(&d,&p),((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32));
    }}
    for (attrs,style,expected) in [("width=0 height=40","max-height:20px",(0,20)),("width=80 height=0","max-height:20px",(80,0)),("width=0 height=0","min-width:20px;min-height:10px",(20,10))] {
        let(d,p)=page("height:80px",style,attrs,1.0);assert_eq!(image(&d,&p),expected);
    }
    let zeros="0".repeat(400);
    for (w,h,expected) in [("8","4",(40,20)),("2","4",(10,20))] {
        let attrs=format!("width={w}{zeros} height={h}{zeros}");let(d,p)=page("height:80px","max-height:20px",&attrs,1.0);assert_eq!(image(&d,&p),expected,"raw natural ratio beyond coordinate range");
    }
    let(d,p)=page("height:80px","",&format!("width=8{zeros} height=4{zeros}"),1.0);assert_eq!(image(&d,&p),(32768,32768),"existing unbounded natural coordinate safety remains");
    let(d,p)=page("","max-height:25%","width=80 height=40",1.0);assert_eq!(image(&d,&p),(80,40),"indefinite percentage maximum remains unresolved");
}
