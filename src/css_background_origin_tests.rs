use super::*;
fn style(sheet:&str,inline:&str)->Style {
    let doc=crate::html::parse(&format!("<style>{sheet}</style><body id=parent><a id=target style='{inline}'></a></body>"));
    let values=compute(&doc,&HashMap::new());values[(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("target")).unwrap()].clone()
}
#[test]
fn background_origin_keywords_priority_noninheritance_and_invalid_atomicity() {
    use BackgroundOrigin::*;
    assert_eq!(style("#parent{background-origin:content-box}","").background_origin,Some(PaddingBox));
    for(value,expected)in [("BORDER-BOX",BorderBox),("padding-box",PaddingBox),("content-box",ContentBox),("inherit",ContentBox),("initial",PaddingBox),("unset",PaddingBox),("revert",PaddingBox)] {
        assert_eq!(style("#parent{background-origin:content-box}",&format!("background-origin:{value}")).background_origin,Some(expected),"{value}");
    }
    assert_eq!(style("#target{background-origin:border-box!important}","background-origin:content-box").background_origin,Some(BorderBox));
    assert_eq!(style("#target{background-origin:border-box!important}","background-origin:content-box!important").background_origin,Some(ContentBox));
    for invalid in ["bogus","text","2px","border-box padding-box","border-box, bogus"] {
        assert_eq!(style("",&format!("background-origin:content-box;background-origin:{invalid}")).background_origin,Some(ContentBox),"{invalid}");
    }
    assert_eq!(style("","background-origin:content-box;background-origin:border-box,padding-box").background_origin,None,"recognized unavailable layer winner does not resurrect old content origin");
}
#[test]
fn background_origin_shorthand_resets_inherits_and_preserves_independent_clip() {
    use BackgroundOrigin::*;
    for value in ["red","url(MixedCase.ppm)","none","initial","unset"] {
        let got=style("",&format!("background-origin:content-box;background:{value}"));assert_eq!(got.background_origin,Some(PaddingBox),"{value}");
    }
    assert_eq!(style("#parent{background-origin:border-box}","background:inherit").background_origin,Some(BorderBox));
    assert_eq!(style("","background-origin:content-box!important;background:red").background_origin,Some(ContentBox));
    assert_eq!(style("","background-origin:content-box;background:red!important").background_origin,Some(PaddingBox));
    for later in ["background-color:red","background-image:url(Tile.ppm)","background:bogus","background:url(Tile.ppm) fixed"] {
        assert_eq!(style("",&format!("background-origin:content-box;{later}")).background_origin,Some(ContentBox),"{later}");
    }
    let got=style("","background-clip:content-box;background-origin:border-box");assert_eq!(got.background_origin,Some(BorderBox));assert_eq!(got.background_clip,Some(BackgroundClip::ContentBox));
}
#[test]
fn background_origin_variables_computed_invalids_sheet_rollback_and_refusal() {
    use BackgroundOrigin::*;
    assert_eq!(style("#parent{--Origin:content-box}","background-origin:var(--Origin)").background_origin,Some(ContentBox));
    for value in ["var(--missing)","var(--missing,bogus)","var(--cycle)"] {
        assert_eq!(style("#target{--cycle:var(--cycle)}",&format!("background-origin:content-box;background-origin:{value}")).background_origin,Some(PaddingBox));
        assert_eq!(style("#target{--cycle:var(--cycle)}",&format!("background-origin:content-box;background:{value}")).background_origin,Some(PaddingBox));
    }
    assert_eq!(style("#parent{background-origin:border-box;--x:inherit}","background:var(--x)").background_origin,Some(PaddingBox));
    assert_eq!(style("#parent{background-origin:border-box;--x:var(--missing,inherit)}","background:var(--x)").background_origin,Some(PaddingBox));
    assert_eq!(style("#parent{background-origin:border-box}","background:var(--missing,inherit)").background_origin,Some(BorderBox));
    assert_eq!(style("#target{background-origin:content-box}","background:blue;background-origin:revert-layer").background_origin,Some(ContentBox));
    assert_eq!(style("#target{background-origin:content-box;background:url(Tile.ppm)}","background-origin:revert-layer").background_origin,Some(PaddingBox));
    let mut got=Style::default();got.background_origin=Some(ContentBox);
    let mut budget=custom_properties::Budget::default().operation(0,0);
    let declaration=Declaration{name:"background-origin".into(),value:"var(--missing,content-box)".into(),important:false,stylesheet:None};
    assert!(apply(&mut got,&Style::default(),&declaration,&custom_properties::Variables::default(),&mut budget));
    assert_eq!(got.background_origin,None);
}
