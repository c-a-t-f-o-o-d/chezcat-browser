//! Original native longhand/shorthand geometry witnesses.
use super::*;
fn page(body:&str,source:&str,width:i32,zoom:f32)->(Document,Layout) {
    let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:24px;{source}}}</style><body>{body}</body>"));
    let p=build_viewport(&d,width,480,zoom,&HashMap::new(),&HashMap::new()); (d,p)
}
fn geometry(p:&Layout)->Vec<(String,i32,i32,i32)> {
    p.runs.iter().map(|r|(r.text.clone(),r.x,r.y,r.width())).collect()
}
#[test]
fn white_space_collapse_native_text_matches_each_equivalent_shorthand() {
    for zoom in [1.0,2.0] { for value in ["collapse","preserve","preserve-breaks","break-spaces"] {
        for (wrap,seed) in [("wrap","normal"),("nowrap","nowrap")] {
            let source=format!("white-space:{seed};white-space-collapse:{value};tab-size:4");
            let control=format!("white-space:{value} {wrap};tab-size:4");
            for text in ["a  b\tc  \r\nd  ","aa <span>  bb\n  cc</span> dd", "a <span style='display:inline-block;width:40px'>b</span> c"] {
                let (_,p)=page(text,&source,60,zoom); let (_,cp)=page(text,&control,60,zoom);
                assert!(!p.runs.is_empty()); assert_eq!(geometry(&p),geometry(&cp),"{value}/{wrap}/{zoom}/{text}");
            }
        }
    }}
}
#[test]
fn white_space_collapse_native_intrinsic_boxes_match_shorthand() {
    for zoom in [1.0,2.0] { for value in ["collapse","preserve","preserve-breaks","break-spaces"] {
        for (wrap,seed) in [("wrap","normal"),("nowrap","nowrap")] {
            let text="<span id=box style='display:inline-block'>aa  <span>bb\tc  \nd</span></span>";
            let (d,p)=page(text,&format!("white-space:{seed};white-space-collapse:{value}"),40,zoom);
            let (cd,cp)=page(text,&format!("white-space:{value} {wrap}"),40,zoom);
            let rect=|d:&Document,p:&Layout| {let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let r=p.border_rects[n].unwrap();(r.x,r.y,r.width,r.height)};
            assert_eq!(rect(&d,&p),rect(&cd,&cp),"{value}/{wrap}/{zoom}"); assert_eq!(geometry(&p),geometry(&cp));
        }
    }}
}
#[test]
fn white_space_collapse_native_wrap_component_still_changes_line_layout() {
    for zoom in [1.0,2.0] {
        let (_,wrapped)=page("aa  bb cc dd","white-space:normal;white-space-collapse:preserve",60,zoom);
        let (_,nowrap)=page("aa  bb cc dd","white-space:nowrap;white-space-collapse:preserve",60,zoom);
        assert!(wrapped.runs.last().unwrap().y>wrapped.runs[0].y);
        assert!(nowrap.runs.iter().all(|r|r.y==nowrap.runs[0].y));
        assert!(nowrap.runs.iter().any(|r|r.x+r.width()>60));
        assert!(nowrap.runs.iter().any(|r|r.text.contains("  ")));
    }
}
