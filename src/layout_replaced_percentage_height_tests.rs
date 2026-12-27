//! Original definite versus indefinite normal-flow replaced height controls.
use super::*;
fn size(tag: &str, parent: &str, rules: &str, hints: &str, nested: &str, zoom: f32) -> (i32,i32) {
    let doc=crate::html::parse(&format!("<!doctype html><style>html,body,img,input{{margin:0;padding:0;border:0}}img,input{{display:block;{rules}}}</style><div style='{parent}'>{nested}<{tag} id=target {hints} src=original.ppm alt=Continue></div></div>"));
    let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("target")).unwrap();
    let page=build_viewport(&doc,400,400,zoom,&HashMap::new(),&HashMap::from([(node,(80,40))]));
    if let Some(c)=page.controls.iter().find(|c|c.node==node) {let i=c.image.as_ref().unwrap();return (i.width,i.height);}
    page.items.iter().find_map(|i|match i {PaintItem::Image{node:n,width,height,..} if *n==node=>Some((*width,*height)),_=>None}).unwrap_or((0,0))
}
#[test]
fn decoded_replaced_percentage_heights_use_definite_content_height() {
    for tag in ["img","input type=image"] {
        let cases=[
            ("height:50%","",(100,50)),
            ("width:50px;height:50%","",(50,50)),
            ("max-height:20%","",(40,20)),
            ("min-height:60%","",(120,60)),
            ("height:50%;max-height:30%","",(60,30)),
            ("min-width:100px;max-height:20%","",(100,20)),
            ("box-sizing:border-box;height:50%;padding:5px;border:5px solid red","",(60,30)),
            ("height:50%","height=20",(100,50)),
            ("height:calc(50% + 10px)","",(120,60)),
            ("min-height:60%;max-height:20%","",(120,60)),
        ];
        let observed:Vec<_>=cases.into_iter().map(|(r,h,e)|(r,size(tag,"height:100px",r,h,"",1.0),e)).collect();
        println!("percentage replaced {tag}: {observed:?}");
        for (r,o,e) in observed {assert_eq!(o,e,"{tag}/{r}");}
        assert_eq!(size(tag,"height:200px","height:50%","","<div style=height:50%>",1.0),(100,50));
        assert_eq!(size(tag,"box-sizing:border-box;height:120px;padding:5px;border:5px solid red","height:50%","","",1.0),(100,50));
        assert_eq!(size(tag,"height:200px;max-height:100px","height:50%","","",1.0),(100,50));
        for z in [0.5,1.0,2.0] {assert_eq!(size(tag,"height:100px","height:50%","","",z),((100.0*z) as i32,(50.0*z) as i32));}
    }
}
#[test]
fn indefinite_and_intrinsic_percentage_replaced_controls_remain_unresolved() {
    for tag in ["img","input type=image"] {
        for (parent,nested) in [("",""),("height:100px","<div>"),("height:100px","<div style=display:inline-block>")] {
            assert_eq!(size(tag,parent,"height:50%;min-height:60%;max-height:20%","",nested,1.0),(80,40),"{tag}/{parent}/{nested}");
            // The percentage has replaced the attribute, and counts as `auto`.
            assert_eq!(size(tag,parent,"height:50%","height=20",nested,1.0),(80,40),"indefinite HTML hint/{tag}/{nested}");
        }
    }
}
