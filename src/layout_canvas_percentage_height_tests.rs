//! Original normal-flow canvas percentage-height controls.
use super::*;
fn page(container: &str, canvas: &str, zoom: f32) -> (crate::html::Document,Layout) {
    let mut doc=crate::html::parse(&format!("<!doctype html><html><head><style>html,body,section,canvas{{margin:0;padding:0;border:0}}canvas{{display:block}}</style></head><body><section style='{container}'><canvas id=sheet width=80 height=40 style='{canvas}'></canvas></section></body></html>"));
    doc.scripting_enabled=true;
    let layout=build_viewport(&doc,400,400,zoom,&HashMap::new(),&HashMap::new());(doc,layout)
}
fn image(doc:&crate::html::Document,p:&Layout)->(i32,i32) {
    let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("sheet")).unwrap();
    p.items.iter().find_map(|i|match i {PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap()
}
#[test]
fn canvas_percentages_use_definite_content_height_for_size_and_vertical_constraints() {
    for zoom in [0.5,1.0,2.0] {for (style,w,h) in [
        ("height:50%",100,50), ("height:calc(50% + 10px)",120,60),
        ("width:120px;height:100px;max-height:25%",120,25),
        ("width:80px;height:10px;min-height:50%",80,50),
        ("height:50%;box-sizing:border-box;padding:5px;border:5px solid red",60,30)] {
        let (doc,p)=page("height:100px",style,zoom);let actual=image(&doc,&p);
        println!("canvaspercentage {style} zoom={zoom} observed={actual:?}");
        let expected = if style.contains("border-box") {
            // Each edge rounds independently before border-box subtraction.
            let edge=(5.0*zoom).round() as i32;
            let content=(50.0*zoom).round() as i32-4*edge;
            (2*content,content)
        } else {((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32)};
        assert_eq!(actual,expected);
    }}
    let (doc,p)=page("height:120px;box-sizing:border-box;padding:5px;border:5px solid red","height:50%",1.0);
    assert_eq!(image(&doc,&p),(100,50),"percentage basis is container content height");
}
#[test]
fn canvas_indefinite_percentages_keep_natural_dimensions_and_existing_fixed_sizes() {
    for zoom in [0.5,1.0,2.0] {for container in ["","min-height:100px"] {for style in ["height:50%","height:50%;min-height:75%;max-height:25%"] {
        let (doc,p)=page(container,style,zoom);assert_eq!(image(&doc,&p),((80.0*zoom).round() as i32,(40.0*zoom).round() as i32));
    }}
    for (style,w,h) in [("",80,40),("width:100px",100,50),("height:20px",40,20)] {
        let (doc,p)=page("height:100px",style,zoom);assert_eq!(image(&doc,&p),((w as f32*zoom).round() as i32,(h as f32*zoom).round() as i32));
    }}
}
