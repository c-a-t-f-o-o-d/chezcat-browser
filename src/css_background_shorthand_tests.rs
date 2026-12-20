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
fn background_shorthand_scroll_and_clear_colors_keep_images_and_placement() {
    for clear in ["rgba(1,2,3,0)", "rgb(22 33 44 / 0%)", "#afc0", "#abcdef00"] {
        let (doc, values) = styles(&format!(r#"
            div{{--Clear:{clear};--Attach:ScRoLL;background:currentColor}}
            #reference{{background:url(Mixed.PPM) center/18px 18px no-repeat transparent}}
            #first{{background:scroll {clear} url(Mixed.PPM) center/18px 18px no-repeat}}
            #last{{background:url(Mixed.PPM) center/18px 18px no-repeat var(--Clear) var(--Attach)}}
            #long,#variable{{background:currentColor url(Mixed.PPM) center/18px 18px no-repeat}}
            #long{{background-color:{clear}}}
            #variable{{background-color:var(--Clear)}}
        "#), "<div id=reference></div><div id=first></div><div id=last></div><div id=long></div><div id=variable></div>");
        let reference = &values[node(&doc, "reference")];
        assert_eq!(reference.background_image.as_ref().unwrap().url, "Mixed.PPM");
        assert_eq!(reference.background, None);
        assert!(!reference.background_current_color);
        for id in ["first", "last", "long", "variable"] {
            same_background(reference, &values[node(&doc, id)]);
        }
    }
}

#[test]
fn background_shorthand_hex_alpha_requires_a_clear_or_opaque_endpoint() {
    let (doc, values) = styles(r#"
        div{background:url(Seed.ppm) #123456}
        #short{background:url(Short.ppm) #abcf}
        #long{background-color:#abcdefFF}
        #partial{background-color:#abcdef01}
    "#, "<div id=short></div><div id=long></div><div id=partial></div>");
    assert_eq!(values[node(&doc, "short")].background, Some(0xaabbcc));
    assert_eq!(values[node(&doc, "long")].background, Some(0xabcdef));
    assert_eq!(values[node(&doc, "partial")].background, Some(0x123456));
}

#[test]
fn background_shorthand_omissions_reset_each_represented_longhand() {
    for shorthand in ["url(NewCase.ppm)", "none", "transparent", "currentColor", "#123456", "left / cover", "scroll"] {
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
    for invalid in ["url(New.ppm) red fixed", "url(New.ppm) local", "url(New.ppm) border-box padding-box content-box",
        "url(New.ppm) margin-box", "url(New.ppm),url(Other.ppm)", "linear-gradient(red,blue)",
        "red blue", "none url(New.ppm)", "repeat no-repeat repeat", "left red top", "left /",
        "/ cover", "left / cover / auto", "left / -1px", "left / 1px 2px 3px",
        "left / contain auto", "url('unterminated)", "url(a b.ppm)", "rgb(1,2,3) junk",
        "url(New.ppm) scroll ScRoLL", "left scroll / cover", "center / scroll cover",
        "repeat scroll no-repeat", "red #abc0", "rgba(1,2,3,0) transparent", "#12g0",
        "url(New.ppm) rgba(1,2,3,.001)", "url(New.ppm) #abcdefFE",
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
    let source="var(--missing, content-box url(FallbackCase.ppm) center / cover no-repeat border-box)";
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
    assert_eq!(style.background_clip,None);assert_eq!(style.background_origin,None);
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

#[test]
fn background_visual_boxes_single_and_pairs_match_full_longhand_layer() {
    for first in ["border-box","padding-box","content-box"] {
        for second in [None,Some("border-box"),Some("padding-box"),Some("content-box")] {
            let clip=second.unwrap_or(first);
            let boxes=second.map_or(first.to_string(),|next|format!("{first} {next}"));
            let separated=second.map_or(format!("{first} url('BoxCase.PPM')"),|next|format!("{first} url('BoxCase.PPM') {next}"));
            let (doc,values)=styles(&format!("#long{{background-image:url('BoxCase.PPM');background-position:right 2px bottom 3px;background-size:50% 100%;background-repeat:no-repeat;background-color:#123456;background-origin:{first};background-clip:{clip}}}#short{{background:url('BoxCase.PPM') right 2px bottom 3px / 50% 100% no-repeat #123456 {boxes}}}#separated{{background:{separated} right 2px bottom 3px / 50% 100% no-repeat #123456}}"),"<div id=long></div><div id=short></div><div id=separated></div>");
            for id in ["short","separated"] {same_background(&values[node(&doc,"long")],&values[node(&doc,id)]);}
        }
    }
    let (doc,values)=styles("#one{background:CoNtEnT-BoX}#two{background:padding-box border-box}","<div id=one></div><div id=two></div>");
    assert_eq!(values[node(&doc,"one")].background_origin,Some(BackgroundOrigin::ContentBox));assert_eq!(values[node(&doc,"one")].background_clip,Some(BackgroundClip::ContentBox));
    assert_eq!(values[node(&doc,"two")].background_origin,Some(BackgroundOrigin::PaddingBox));assert_eq!(values[node(&doc,"two")].background_clip,Some(BackgroundClip::BorderBox));
}

#[test]
fn background_visual_boxes_priority_longhands_and_sheet_rollback() {
    let (doc,values)=styles("#target{background:content-box url(Box.PPM) border-box!important;background-origin:padding-box;background-clip:padding-box!important}#reset{background-origin:content-box;background-clip:content-box;background:url(Box.PPM)}#rollback{background:content-box url(Box.PPM) border-box}","<div id=target style='background:border-box'></div><div id=reset></div><div id=rollback style='background:padding-box;background-origin:revert-layer;background-clip:revert-layer'></div>");
    let target=&values[node(&doc,"target")];assert_eq!(target.background_origin,Some(BackgroundOrigin::ContentBox));assert_eq!(target.background_clip,Some(BackgroundClip::PaddingBox));assert_eq!(target.background_image.as_ref().unwrap().url,"Box.PPM");
    let reset=&values[node(&doc,"reset")];assert_eq!(reset.background_origin,Some(BackgroundOrigin::PaddingBox));assert_eq!(reset.background_clip,Some(BackgroundClip::BorderBox));
    let rollback=&values[node(&doc,"rollback")];assert_eq!(rollback.background_origin,Some(BackgroundOrigin::ContentBox));assert_eq!(rollback.background_clip,Some(BackgroundClip::BorderBox));
}

#[test]
fn background_visual_boxes_variables_owner_inheritance_and_invalid_reset() {
    let doc=crate::html::parse("<link id=external rel=stylesheet href=sheet><div id=parent><div id=child style='background:inherit'></div></div><div id=variable></div><div id=invalid></div><div id=cycle></div>");let owner=node(&doc,"external");
    let css=HashMap::from([(owner,"div{--Box:content-box;--cycle:var(--cycle);background:url(Seed.PPM) border-box}#parent,#variable{background:var(--Box) URL('BoxCase.PPM') right / 50% auto no-repeat padding-box}#invalid{background:var(--missing,border-box padding-box content-box)}#cycle{background:var(--cycle)}".into())]);let values=compute(&doc,&css);
    let parent=&values[node(&doc,"parent")];same_background(parent,&values[node(&doc,"child")]);same_background(parent,&values[node(&doc,"variable")]);assert_eq!(parent.background_image,Some(BackgroundImage{url:"BoxCase.PPM".into(),stylesheet:Some(owner)}));assert_eq!(parent.background_origin,Some(BackgroundOrigin::ContentBox));assert_eq!(parent.background_clip,Some(BackgroundClip::PaddingBox));
    for id in ["invalid","cycle"] {let s=&values[node(&doc,id)];assert!(s.background_image.is_none());assert_eq!(s.background_origin,Some(BackgroundOrigin::PaddingBox));assert_eq!(s.background_clip,Some(BackgroundClip::BorderBox));assert_eq!(s.background,None);}
}

#[test]
fn background_visual_boxes_bad_third_and_unsupported_components_preserve_entire_layer() {
    for invalid in ["content-box border-box padding-box","content-box url(New.PPM) padding-box no-repeat border-box","text","content-box text","margin-box","padding-box fixed","border-box local","content-box, padding-box","padding-box / cover"] {
        let (doc,values)=styles(&format!("div{{background:content-box url(Seed.PPM) padding-box center / 20px 30px no-repeat #123456}}#invalid{{background:{invalid}!important}}"),"<div id=reference></div><div id=invalid></div>");same_background(&values[node(&doc,"reference")],&values[node(&doc,"invalid")]);
    }
}
