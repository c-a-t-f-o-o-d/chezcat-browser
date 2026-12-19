//! Original ordinary-image used-size controls.
use super::*;
fn size(rules: &str, hints: &str, zoom: f32) -> (i32, i32) {
    let doc = crate::html::parse(&format!("<!doctype html><style>html,body,img{{margin:0;padding:0;border:0}}img{{display:block;{rules}}}</style><img id=target {hints} src=original.ppm>"));
    let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("target")).unwrap();
    let sizes = HashMap::from([(node, (80, 40))]);
    let page = build_viewport(&doc, 400, 400, zoom, &HashMap::new(), &sizes);
    page.items.iter().find_map(|item| match item {
        PaintItem::Image { node: n, width, height, .. } if *n == node => Some((*width, *height)),
        _ => None,
    }).unwrap_or((0, 0))
}
#[test]
fn ordinary_intrinsic_image_min_max_constraint_table() {
    let cases = [
        ("", (80, 40)), ("max-width:40px", (40, 20)),
        ("max-height:20px", (40, 20)), ("min-width:160px", (160, 80)),
        ("min-height:80px", (160, 80)),
        ("max-width:60px;max-height:20px", (40, 20)),
        ("max-width:40px;max-height:30px", (40, 20)),
        ("min-width:100px;min-height:80px", (160, 80)),
        ("min-width:160px;min-height:50px", (160, 80)),
        ("min-width:100px;max-height:20px", (100, 20)),
        ("max-width:40px;min-height:80px", (40, 80)),
        ("min-width:100px;max-width:50px", (100, 50)),
        ("min-height:80px;max-height:20px", (160, 80)),
        ("max-height:0px", (0, 0)),
    ];
    let observations: Vec<_> = cases.into_iter().map(|(r,e)|(r,size(r,"",1.0),e)).collect();
    println!("intrinsic image constraints: {observations:?}");
    for (r,o,e) in observations { assert_eq!(o,e,"{r}"); }
}
#[test]
fn ordinary_image_definite_axes_hints_and_box_sizing_constraints() {
    for (rules,hints,expected) in [
        ("width:60px;height:30px;max-height:20px", "", (60,20)),
        ("width:60px;height:30px;min-width:100px", "", (100,30)),
        ("width:60px;max-height:20px", "", (60,20)),
        ("height:30px;max-width:40px", "", (40,30)),
        ("width:60px;max-width:40px", "", (40,20)),
        ("height:30px;min-height:60px", "", (120,60)),
        ("max-height:20px", "width=60 height=30", (60,20)),
        ("box-sizing:border-box;width:100px;height:60px;padding:5px;border:5px solid red;max-height:50px", "", (80,30)),
        ("min-width:25%;max-height:30px", "", (100,30)),
        ("min-height:50%;max-height:10%", "", (80,40)),
    ] { assert_eq!(size(rules,hints,1.0),expected,"{rules}/{hints}"); }
    for zoom in [1.0,2.0] {
        assert_eq!(size("--bound:20px;max-height:calc(var(--bound) + 0px)","",zoom),((40.0*zoom) as i32,(20.0*zoom) as i32));
    }
}


fn decoded_video_size(container:&str,rules:&str,hints:&str,zoom:f32,decoded:bool)->((i32,i32),Option<(i32,i32)>) {
    let doc=crate::html::parse(&format!("<!doctype html><style>html,body,section,video{{margin:0;padding:0;border:0}}video{{display:block}}</style><section style='position:relative;{container}'><video id=video {hints} style='{rules}'></video><div style='height:100px'></div></section>"));
    let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("video")).unwrap();
    let sizes=if decoded{HashMap::from([(n,(80,40))])}else{HashMap::new()};
    let page=build_viewport(&doc,400,400,zoom,&HashMap::new(),&sizes);
    let content=page.items.iter().find_map(|i|match i{PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap_or_default();
    (content,page.border_rects[n].map(|r|(r.width,r.height)))
}
#[test]
fn decoded_video_normal_constraints_use_natural_ratio_and_definite_axes() {
    for zoom in [0.5,1.0,2.0] {for (rules,hints,w,h) in [
        ("max-height:20px","",40,20),("min-height:80px","",160,80),
        ("min-width:160px","",160,80),("max-width:60px;max-height:20px","",40,20),
        ("min-width:100px;max-height:20px","",100,20),("max-width:40px;min-height:80px","",40,80),
        ("min-height:80px;max-height:20px","",160,80),
        ("width:60px;height:30px;max-height:20px","",60,20),
        ("width:60px;max-height:20px","",60,20),("height:30px;min-height:60px","",120,60),
        ("max-height:20px","width=60 height=30",60,20),
        ("height:50%;max-height:20%","",40,20),
        ("--bound:20px;max-height:calc(var(--bound) + 0px)","",40,20),
    ] {
        let expected=((w as f32*zoom).round()as i32,(h as f32*zoom).round()as i32);
        let observed=decoded_video_size("height:100px",rules,hints,zoom,true);println!("decoded-video normal {zoom} {rules}/{hints}: {observed:?}");assert_eq!(observed,(expected,Some(expected)),"{rules}/{hints}");
    }}
    assert_eq!(decoded_video_size("","min-height:50%;max-height:10%","",1.0,true),((80,40),Some((80,40))),"auto normal height supplies no percentage basis");
}
#[test]
fn decoded_video_positioned_constraints_hints_edges_and_zero_boxes() {
    for position in ["relative","absolute","fixed"] {for zoom in [0.5,1.0,2.0] {for (rules,hints,w,h,ow,oh) in [
        ("max-height:20px","",40,20,40,20),
        ("height:30px;min-height:60px","",120,60,120,60),
        ("box-sizing:border-box;width:100px;height:60px;padding:4px;border:2px solid red;max-height:50px","",88,38,100,50),
        ("box-sizing:border-box;padding:4px;border:2px solid red","width=100 height=60",88,48,100,60),
        ("box-sizing:border-box;padding:4px;border:2px solid red","width=8 height=8",0,0,12,12),
        ("max-height:0px;padding:4px;border:2px solid red","",0,0,12,12),
    ] {
        let scale=|v:i32|(v as f32*zoom).round()as i32;
        let rules=format!("position:{position};left:0;top:0;{rules}");let actual=decoded_video_size("height:100px",&rules,hints,zoom,true);
        println!("decoded-video {position} {zoom} {rules}/{hints}: {actual:?}");assert_eq!(actual,((scale(w),scale(h)),Some((scale(ow),scale(oh)))),"{rules}/{hints}");
    }}}
    for position in ["absolute","fixed"] {
        let (percent,expected)=if position=="fixed"{("2.5%",(20,10))}else{("20%",(40,20))};
        assert_eq!(decoded_video_size("height:100px",&format!("position:{position};max-height:{percent}"),"",1.0,true),(expected,Some(expected)));
    }
}
#[test]
fn decoded_video_unconstrained_and_undecoded_fallback_controls() {
    assert_eq!(decoded_video_size("","","",1.0,true),((80,40),Some((80,40))));
    assert_eq!(decoded_video_size("","","",1.0,false),((300,150),Some((300,150))));
    assert_eq!(decoded_video_size("","width:120px;height:80px","",1.0,false),((120,80),Some((120,80))));
}
