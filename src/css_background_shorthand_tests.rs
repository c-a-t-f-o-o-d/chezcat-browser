//! Original shorthand consumer and atomicity controls.
use super::*;

fn styles(css: &str, body: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<style id=sheet>{css}</style>{body}"));
    let result = compute(&doc, &HashMap::new());
    (doc, result)
}
fn node(doc: &Document, id: &str) -> usize {
    (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap()
}
fn same_background(a: &Style, b: &Style) {
    assert_eq!(a.background, b.background);
    assert_eq!(a.background_current_color, b.background_current_color);
    assert_eq!(a.background_image, b.background_image);
    assert_eq!(a.background_clip, b.background_clip);
    assert_eq!(a.background_origin, b.background_origin);
    assert_eq!(a.background_repeat, b.background_repeat);
    assert_eq!(a.background_position, b.background_position);
    assert_eq!(a.background_size, b.background_size);
}

#[test]
fn background_shorthand_matches_longhands_with_functions_and_computed_units() {
    let (doc, values) = styles(r#"
        div{font-size:12px;color:#406080}
        #short{background:URL('Tiles/Mixed Case,(A).PPM?Key=AbC') right 2em bottom 10% / calc(50% - 2px) auto no-repeat currentColor}
        #long{background-image:URL('Tiles/Mixed Case,(A).PPM?Key=AbC');background-color:currentColor;background-position:right 2em bottom 10%;background-size:calc(50% - 2px) auto;background-repeat:no-repeat}
    "#, "<div id=short></div><div id=long></div>");
    same_background(&values[node(&doc,"short")], &values[node(&doc,"long")]);
    assert_eq!(values[node(&doc,"short")].background_image.as_ref().unwrap().url,
        "Tiles/Mixed Case,(A).PPM?Key=AbC");
}

#[test]
fn background_shorthand_omissions_reset_each_represented_longhand() {
    for shorthand in ["url(NewCase.ppm)", "none", "transparent", "currentColor", "#123456", "left / cover"] {
        let (doc, values) = styles(&format!(r#"
            #seed{{background-image:url(Seed.ppm);background-color:red;background-position:right bottom;background-size:42px 18px;background-repeat:no-repeat;background-clip:content-box;background-origin:content-box}}
            #seed{{background:{shorthand}}}#reference{{background:{shorthand}}}
        "#), "<div id=seed></div><div id=reference></div>");
        same_background(&values[node(&doc,"seed")], &values[node(&doc,"reference")]);
        assert_eq!(values[node(&doc,"seed")].background_clip, Some(BackgroundClip::BorderBox));
    }
}

#[test]
fn background_shorthand_invalid_literals_leave_the_entire_layer_unchanged() {
    for invalid in ["url(New.ppm) red fixed", "url(New.ppm) local", "url(New.ppm) border-box",
        "url(New.ppm) padding-box", "url(New.ppm),url(Other.ppm)", "linear-gradient(red,blue)",
        "red blue", "none url(New.ppm)", "repeat no-repeat repeat", "left red top", "left /",
        "/ cover", "left / cover / auto", "left / -1px", "left / 1px 2px 3px",
        "left / contain auto", "url('unterminated)", "url(a b.ppm)", "rgb(1,2,3) junk",
        "url(New.ppm) rgba(1,2,3,.5)", "url(New.ppm) round"] {
        let (doc, values) = styles(&format!(r#"
            div{{background:url(Seed.ppm) center / 42px 18px no-repeat #123456;background-clip:content-box}}
            #invalid{{background:{invalid}}}
        "#), "<div id=reference></div><div id=invalid></div>");
        same_background(&values[node(&doc,"invalid")], &values[node(&doc,"reference")]);
    }
    assert!(background_shorthand::parse(&" ".repeat(MAX_GROUPED_BOX_BYTES + 1)).is_none());
    assert!(background_shorthand::parse("left / calc((((((((((1px))))))))))").is_none());
}

#[test]
fn background_shorthand_priority_and_later_longhands_share_the_real_cascade() {
    let (doc, values) = styles(r#"
        #target{background:url(First.ppm) right / cover no-repeat #112233!important}
        #target{background:url(Loses.ppm);background-color:red;background-size:10px}
        #target{background-size:30px 40px!important;background-color:#abcdef!important}
        #later{background-size:20px;background:url(Last.ppm)}
    "#, "<div id=target style='background:url(InlineLoses.ppm)'></div><div id=later></div>");
    let target=&values[node(&doc,"target")];
    assert_eq!(target.background_image.as_ref().unwrap().url,"First.ppm");
    assert_eq!(target.background,Some(0xabcdef));
    assert_eq!(target.background_size,BackgroundSize::Dimensions([Length::Px(30.0),Length::Px(40.0)]));
    assert_eq!(target.background_repeat,[false;2]);
    assert_eq!(values[node(&doc,"later")].background_size,BackgroundSize::Auto);
}

#[test]
fn background_shorthand_variable_url_case_and_invalid_computed_reset_are_distinct() {
    let (doc, values) = styles(r#"
        div{--Card:URL('Pixels/\43 amel.PPM');--Bad:url(New.ppm) fixed;background:url(Seed.ppm) center / cover no-repeat red}
        #valid{background:var(--Card) left top / 20px 30px repeat-y}
        #missing{background:var(--missing)}#bad{background:var(--Bad)}
        #fallback{background:var(--missing, url(FallbackCase.ppm) no-repeat)}
    "#, "<div id=valid></div><div id=missing></div><div id=bad></div><div id=fallback></div>");
    let valid=&values[node(&doc,"valid")];
    assert_eq!(valid.background_image,Some(BackgroundImage {url:"Pixels/Camel.PPM".into(),stylesheet:Some(node(&doc,"sheet"))}));
    assert_eq!(valid.background_repeat,[false,true]);
    assert_eq!(valid.background_size,BackgroundSize::Dimensions([Length::Px(20.0),Length::Px(30.0)]));
    for id in ["missing","bad"] {
        let style=&values[node(&doc,id)];
        assert!(style.background_image.is_none());assert_eq!(style.background,None);
        assert_eq!(style.background_position,[ObjectPosition::START;2]);
        assert_eq!(style.background_size,BackgroundSize::Auto);assert_eq!(style.background_repeat,[true;2]);
    }
    assert_eq!(values[node(&doc,"fallback")].background_image.as_ref().unwrap().url,"FallbackCase.ppm");
}

#[test]
fn background_shorthand_external_sheet_inline_and_inheritance_keep_url_owner() {
    let doc=crate::html::parse(r#"<link id=external rel=stylesheet href=sheet><div id=p><div id=child style='background:inherit'></div></div><div id=inline style='background:url(InlineCase.ppm)'></div>"#);
    let owner=node(&doc,"external");
    let css=HashMap::from([(owner,"#p{font-size:10px;background:url(ExternalCase.ppm) right 2em bottom / 3em 4em no-repeat #112233}#child{font-size:30px}".into())]);
    let values=compute(&doc,&css);
    let parent=&values[node(&doc,"p")];
    assert_eq!(parent.background_image,Some(BackgroundImage {url:"ExternalCase.ppm".into(),stylesheet:Some(owner)}));
    same_background(parent,&values[node(&doc,"child")]);
    assert_eq!(values[node(&doc,"inline")].background_image,Some(BackgroundImage {url:"InlineCase.ppm".into(),stylesheet:None}));
}

#[test]
fn background_shorthand_clip_checkpoint_survives_inline_revert_layer() {
    let (doc, values)=styles("div{background-clip:content-box;background:url(Tile.ppm)}",
        "<div id=valid style='background-clip:padding-box;background-clip:revert-layer'></div><div id=invalid style='background:url(New.ppm) fixed;background-clip:revert-layer'></div>");
    for id in ["valid","invalid"] {assert_eq!(values[node(&doc,id)].background_clip,Some(BackgroundClip::BorderBox));}
    let (doc, values)=styles("div{background-clip:content-box;background:url(Tile.ppm) fixed}",
        "<div id=target style='background-clip:padding-box;background-clip:revert-layer'></div>");
    assert_eq!(values[node(&doc,"target")].background_clip,Some(BackgroundClip::ContentBox));
}

#[test]
fn background_shorthand_variable_resource_copy_refusal_stays_unavailable() {
    let variables=custom_properties::Variables::default();
    let source="var(--missing, url(FallbackCase.ppm) center / cover no-repeat)";
    let mut probe=custom_properties::Budget::default();
    let substituted=variables.substitute(source,&mut probe).unwrap().unwrap();
    let copies=probe.usage().1;
    // Substitution itself fits. The new decoded resource backing does not.
    let mut budget=custom_properties::Budget::with_remaining(1_000_000,copies+substituted.trim().len()-1);
    let mut style=Style::default();
    style.background=Some(0xff0000);
    let declaration=Declaration {name:"background".into(),value:source.into(),important:false,stylesheet:Some(7)};
    assert!(custom_properties::apply_box(&mut style,&Style::default(),&declaration,&variables,&mut budget));
    assert!(budget.usage().3);
    assert!(style.background_image.is_none());assert_eq!(style.background,None);
    assert_eq!(style.background_clip,None);
}

#[test]
fn background_repeat_axes_shorthand_and_variables_match_longhand_consumers() {
    for (pair, expected) in [("repeat no-repeat",[true,false]),("no-repeat repeat",[false,true]),
        ("repeat repeat",[true;2]),("no-repeat no-repeat",[false;2]),("RePeAt No-RePeAt",[true,false])] {
        let (doc, values)=styles(&format!(r#"
            div{{--Pattern:{pair}}}
            #long{{background-image:url(TileCase.PPM);background-position:right bottom;background-size:30px 20px;background-repeat:{pair};background-color:#123456}}
            #short{{background:url(TileCase.PPM) right bottom / 30px 20px {pair} #123456}}
            #first{{background:{pair} #123456 url(TileCase.PPM) right bottom / 30px 20px}}
            #variable{{background:url(TileCase.PPM) right bottom / 30px 20px var(--Pattern) #123456}}
        "#),"<div id=long></div><div id=short></div><div id=first></div><div id=variable></div>");
        let reference=&values[node(&doc,"long")];assert_eq!(reference.background_repeat,expected,"{pair}");
        for id in ["short","first","variable"] {same_background(reference,&values[node(&doc,id)]);}
    }
}

#[test]
fn background_repeat_axes_invalid_grouping_is_atomic_and_computed_failure_resets() {
    for invalid in ["repeat no-repeat repeat","repeat-x no-repeat","repeat repeat-y",
        "repeat-x repeat-y","repeat #abcdef no-repeat","no-repeat center repeat",
        "repeat space","round no-repeat","repeat,no-repeat"] {
        let (doc, values)=styles(&format!(r#"
            div{{background:url(SeedCase.ppm) repeat-y center / cover #123456;--Bad:url(NewCase.ppm) {invalid}}}
            #literal{{background:url(NewCase.ppm) {invalid}!important}}
            #variable{{background:var(--Bad)}}
        "#),"<div id=reference></div><div id=literal></div><div id=variable></div>");
        same_background(&values[node(&doc,"reference")],&values[node(&doc,"literal")]);
        let variable=&values[node(&doc,"variable")];
        assert!(variable.background_image.is_none(),"{invalid}");assert_eq!(variable.background,None);
        assert_eq!(variable.background_repeat,[true;2]);assert_eq!(variable.background_size,BackgroundSize::Auto);
    }
}
