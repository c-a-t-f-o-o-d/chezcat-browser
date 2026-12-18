//! Original HTML-root initial containing-height controls.
use super::*;
fn page(root: &str, body: &str, nested: &str, height: i32, zoom: f32) -> (crate::html::Document,Layout) {
    let doc=crate::html::parse(&format!("<!doctype html><html id=root style='{root}'><head><style>html,body,section,img,input{{margin:0;padding:0;border:0}}img,input{{display:block;height:25%}}</style></head><body id=body style='{body}'>{nested}<section id=section style='height:50%'><img id=photo src=original.ppm alt=Photograph><input type=image id=action src=original.ppm alt=Continue></section></div></body></html>"));
    let ids=["photo","action"].map(|id|(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(id)).unwrap());
    let sizes=HashMap::from([(ids[0],(80,40)),(ids[1],(80,40))]);
    let layout=build_viewport(&doc,400,height,zoom,&HashMap::new(),&sizes);(doc,layout)
}
fn node(doc: &crate::html::Document,id: &str)->usize {(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(id)).unwrap()}
fn image(doc: &crate::html::Document,page: &Layout,id: &str)->(i32,i32) {
    let n=node(doc,id);
    if let Some(c)=page.controls.iter().find(|c|c.node==n) {let i=c.image.as_ref().unwrap();return (i.width,i.height);}
    page.items.iter().find_map(|i|match i {PaintItem::Image{node:n2,width,height,..}if *n2==n=>Some((*width,*height)),_=>None}).unwrap_or((0,0))
}
#[test]
fn root_percentages_resolve_viewport_and_propagate_only_definite_content_heights() {
    for (root,outer,content) in [("height:100%",400,400),("height:50%",200,200),
        ("height:calc(50% + 20px)",220,220),("height:100%;max-height:50%",200,200),
        ("height:25%;min-height:50%",200,200),
        ("height:100%;box-sizing:border-box;padding:5px;border:5px solid red",400,380)] {
        let (doc,p)=page(root,"height:100%","",400,1.0);let r=p.border_rects[node(&doc,"root")].unwrap();let b=p.border_rects[node(&doc,"body")].unwrap();
        println!("rootpercentage {root}: root={} body={}",r.height,b.height);
        assert_eq!(r.height,outer,"{root}");assert_eq!(b.height,content,"{root}");
        let section=(content as f32*0.5).round() as i32;let h=(section as f32*0.25).round() as i32;
        assert_eq!(p.border_rects[node(&doc,"section")].unwrap().height,section);
        for id in ["photo","action"] {assert_eq!(image(&doc,&p,id),(h*2,h),"{root}/{id}");}
    }
    for viewport in [320,600,20000] {for zoom in [0.5,1.0,2.0] {
        let (doc,p)=page("height:100%","height:100%","",viewport,zoom);let height=viewport.clamp(1,16384);
        assert_eq!(p.border_rects[node(&doc,"root")].unwrap().height,height,"viewport={viewport}/zoom={zoom}");
        let h=((height as f32*0.5).round()*0.25).round() as i32;
        for id in ["photo","action"] {assert_eq!(image(&doc,&p,id),(h*2,h));}
    }}
    let (doc,p)=page("min-height:100%","height:100%","",400,1.0);
    assert_eq!(p.border_rects[node(&doc,"root")].unwrap().height,400,"root minimum uses viewport without establishing a definite child height");
    for id in ["photo","action"] {assert_eq!(image(&doc,&p,id),(80,40));}
}
#[test]
fn auto_root_body_and_intervening_auto_blocks_do_not_inherit_viewport_height() {
    for (root,body,nested) in [("","height:100%",""),("height:100%","",""),("height:100%","height:100%","<div>")] {
        let (doc,p)=page(root,body,nested,400,1.0);
        for id in ["photo","action"] {assert_eq!(image(&doc,&p,id),(80,40),"{root}/{body}/{nested}/{id}");}
    }
}
