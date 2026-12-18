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
