//! Original decoded image-button constraint and box-model controls.
use super::*;
fn size(rules: &str, hints: &str, zoom: f32) -> ((i32,i32),(i32,i32)) {
    let doc=crate::html::parse(&format!("<!doctype html><style>html,body,input{{margin:0;padding:0;border:0}}input{{display:block;{rules}}}</style><input type=image id=target {hints} src=original.ppm alt=Continue>"));
    let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("target")).unwrap();
    let page=build_viewport(&doc,400,400,zoom,&HashMap::new(),&HashMap::from([(node,(80,40))]));
    let Some(control)=page.controls.iter().find(|c|c.node==node) else {return ((0,0),(0,0));};
    let image=control.image.as_ref().unwrap();
    assert_eq!(page.control_at(control.x,control.y),Some(node));
    assert_eq!(page.control_at(control.x+control.width,control.y),None);
    ((image.width,image.height),(control.width,control.height))
}
#[test]
fn intrinsic_image_buttons_apply_minimum_and_maximum_constraint_table() {
    let cases=[("",(80,40)),("max-width:40px",(40,20)),("max-height:20px",(40,20)),
        ("min-width:160px",(160,80)),("min-height:80px",(160,80)),
        ("max-width:60px;max-height:20px",(40,20)),("max-width:40px;max-height:30px",(40,20)),
        ("min-width:100px;min-height:80px",(160,80)),("min-width:160px;min-height:50px",(160,80)),
        ("min-width:100px;max-height:20px",(100,20)),("max-width:40px;min-height:80px",(40,80)),
        ("min-width:100px;max-width:50px",(100,50)),("min-height:80px;max-height:20px",(160,80)),
        ("max-height:0px",(0,0))];
    let observations:Vec<_>=cases.into_iter().map(|(r,e)|(r,size(r,"",1.0),e)).collect();
    println!("image button constraints: {observations:?}");
    for (r,o,e) in observations {assert_eq!(o,(e,e),"{r}");}
}
#[test]
fn image_button_definite_axes_hints_border_box_percentages_math_and_zoom() {
    for (rules,hints,content,outer) in [
        ("width:60px;height:30px;max-height:20px","",(60,20),(60,20)),
        ("width:60px;height:30px;min-width:100px","",(100,30),(100,30)),
        ("width:60px;max-height:20px","",(60,20),(60,20)),
        ("height:30px;max-width:40px","",(40,30),(40,30)),
        ("height:30px;min-height:60px","",(120,60),(120,60)),
        ("max-height:20px","width=60 height=30",(60,20),(60,20)),
        ("box-sizing:border-box;max-height:32px;padding:4px;border:2px solid red","",(40,20),(52,32)),
        ("box-sizing:border-box;min-width:112px;max-height:32px;padding:4px;border:2px solid red","",(100,20),(112,32)),
        ("box-sizing:border-box;width:100px;height:60px;padding:5px;border:5px solid red;max-height:50px","",(80,30),(100,50)),
        ("box-sizing:border-box;padding:5px;border:5px solid red;max-height:50px","width=100 height=60",(80,30),(100,50)),
        ("min-width:25%;max-height:30px","",(100,30),(100,30)),
        ("min-height:50%;max-height:10%","",(80,40),(80,40)),
    ] {assert_eq!(size(rules,hints,1.0),(content,outer),"{rules}/{hints}");}
    for zoom in [0.5,1.0,2.0] {
        let expected=((40.0*zoom) as i32,(20.0*zoom) as i32);
        assert_eq!(size("--bound:20px;max-height:calc(var(--bound) + 0px)","",zoom),(expected,expected));
    }
}
