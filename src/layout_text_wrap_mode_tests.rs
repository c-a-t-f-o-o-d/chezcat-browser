//! Original wrap-component native geometry witnesses.
use super::*;
fn page(body:&str,source:&str,width:i32,zoom:f32)->(Document,Layout) {
    let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:24px;{source}}}</style><body>{body}</body>"));
    let p=build_viewport(&d,width,480,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn geometry(p:&Layout)->Vec<(String,i32,i32,i32)>{p.runs.iter().map(|r|(r.text.clone(),r.x,r.y,r.width())).collect()}
#[test]
fn text_wrap_mode_native_text_and_atomic_geometry_match_shorthand() {
    for zoom in [1.0,2.0] {for collapse in ["collapse","preserve","preserve-breaks","break-spaces"] {
        for (mode,seed) in [("wrap","nowrap"),("nowrap","wrap")] {
            let source=format!("white-space:{collapse} {seed};text-wrap-mode:{mode};tab-size:4");
            let control=format!("white-space:{collapse} {mode};tab-size:4");
            for body in ["a  b\tc  \r\nd  ","aa <span>  bb\n cc</span> dd","a<span style='display:inline-block;width:40px'> b </span><span style='display:inline-block;width:40px'> c </span><br>d"] {
                let(_,p)=page(body,&source,60,zoom);let(_,cp)=page(body,&control,60,zoom);
                assert!(!p.runs.is_empty());assert_eq!(geometry(&p),geometry(&cp),"{collapse}/{mode}/{zoom}/{body}");
            }
        }
    }}
}
#[test]
fn text_wrap_mode_native_intrinsic_boxes_match_shorthand() {
    for zoom in [1.0,2.0] {for collapse in ["collapse","preserve","preserve-breaks","break-spaces"] {
        for (mode,seed) in [("wrap","nowrap"),("nowrap","wrap")] {
            let body="<span id=box style='display:inline-block'>aa  <span>bb\tc  \nd</span></span>";
            let(d,p)=page(body,&format!("white-space:{collapse} {seed};text-wrap-mode:{mode}"),40,zoom);
            let(cd,cp)=page(body,&format!("white-space:{collapse} {mode}"),40,zoom);
            let rect=|d:&Document,p:&Layout|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let r=p.border_rects[n].unwrap();(r.x,r.y,r.width,r.height)};
            assert_eq!(rect(&d,&p),rect(&cd,&cp),"{collapse}/{mode}/{zoom}");assert_eq!(geometry(&p),geometry(&cp));
        }
    }}
}
#[test]
fn text_wrap_mode_native_nowrap_keeps_forced_breaks_and_preserved_spaces() {
    for zoom in [1.0,2.0] {
        let body="aa  bb cc dd<br>e  ";
        let(_,nowrap)=page(body,"white-space:preserve;text-wrap-mode:nowrap",60,zoom);
        let(_,wrapped)=page(body,"white-space:preserve nowrap;text-wrap-mode:wrap",60,zoom);
        let lines=|p:&Layout|p.runs.iter().map(|r|r.y).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(lines(&nowrap).len(),2);assert!(lines(&wrapped).len()>2);
        assert!(nowrap.runs.iter().any(|r|r.x+r.width()>60));
        assert!(nowrap.runs.iter().any(|r|r.text.contains("  ")));
    }
}
