use super::*;

fn styles(css: &str, body: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!(
        "<html><head><style>{css}</style></head><body>{body}</body></html>"
    ));
    let styles = compute(&doc, &HashMap::new());
    (doc, styles)
}
fn at<'a, S: std::borrow::Borrow<Style>>(doc: &Document, styles: &'a [S], name: &str) -> &'a Style {
    styles[(0..doc.nodes.len())
        .find(|&node| doc.attr(node, "id") == Some(name))
        .unwrap()].borrow()
}
fn factor(style: &Style, expected: f32) {
    assert!(
        matches!(style.line_height, LineHeight::Factor(n) if n == expected),
        "{:?}",
        style.line_height
    );
}
fn pixels(style: &Style, expected: f32) {
    assert!(
        matches!(style.line_height, LineHeight::Length(Length::Px(n)) if (n-expected).abs()<0.001),
        "{:?}",
        style.line_height
    );
}
fn used(style: &Style) -> f32 {
    match style.line_height {
        LineHeight::Normal => panic!("normal remains a keyword until native font metrics are available"),
        LineHeight::Factor(n) => n * style.font_size,
        LineHeight::Length(length) => length
            .resolve(style.font_size, style.font_size, style.root_font_size)
            .unwrap(),
    }
}

#[test]
fn line_height_variable_cascade_keywords_case_and_invalid_computed_values() {
    let (doc, computed) = styles(
        "#p{font-size:20px;line-height:1.25;--Leading:2;--leading:1.75}\
         #a{line-height:var(--Leading)}#b{line-height:var(--leading)}\
         #forward{line-height:var(--later);--later:3}\
         #priority{line-height:var(--Leading)!important;line-height:4}\
         #missing{line-height:3;line-height:var(--missing)}\
         #invalid{--bad:2px 3px;line-height:3;line-height:var(--bad)}\
         #empty{--blank:;line-height:3;line-height:var(--blank,2)}\
         #inherit{line-height:3;line-height:var(--missing,inherit)}\
         #unset{line-height:3;line-height:var(--missing,unset)}\
         #initial{line-height:3;line-height:var(--missing,initial)}\
         #normal{line-height:var(--missing,NoRmAl)}\
         #literal{line-height:3;line-height:bogus}\
         #malformed{line-height:3;line-height:var(not-custom)}",
        "<div id=p><div id=a></div><div id=b></div><div id=forward></div><div id=priority style='line-height:5'></div>\
         <div id=missing></div><div id=invalid></div><div id=empty></div><div id=inherit></div><div id=unset></div>\
         <div id=initial></div><div id=normal></div><div id=literal></div><div id=malformed></div></div>",
    );
    for (name, value) in [
        ("a", 2.0),
        ("b", 1.75),
        ("forward", 3.0),
        ("priority", 2.0),
        ("missing", 1.25),
        ("invalid", 1.25),
        ("empty", 1.25),
        ("inherit", 1.25),
        ("unset", 1.25),
        ("literal", 3.0),
        ("malformed", 3.0),
    ] {
        factor(at(&doc, &computed, name), value);
    }
    for name in ["initial","normal"] {assert!(matches!(at(&doc,&computed,name).line_height,LineHeight::Normal));}
    let (doc, computed) = styles(
        "#p{line-height:2}#a{line-height:3;line-height:unset}#b{line-height:3;line-height:initial}",
        "<div id=p><div id=a></div><div id=b></div></div>",
    );
    factor(at(&doc, &computed, "a"), 2.0);
    assert!(matches!(at(&doc, &computed, "b").line_height,LineHeight::Normal));
}

#[test]
fn line_height_variable_computed_lengths_and_unitless_inheritance_use_final_fonts() {
    let (doc, computed) = styles(
        "html{font-size:20px;line-height:var(--root);--root:2rem}\
         .parent{font-size:12px} .child{font-size:18px}\
         #factor{--h:2;line-height:var(--h)}\
         #em{--h:2em;line-height:var(--h)}\
         #percent{--h:200%;line-height:var(--h)}\
         #rem{--h:1.5rem;line-height:var(--h)}\
         #late{line-height:var(--h);--h:2em;font-size:30px}\
         #early{font-size:30px;line-height:2em}",
        "<div id=factor class=parent><span id=factor-child class=child></span></div>\
         <div id=em class=parent><span id=em-child class=child></span></div>\
         <div id=percent class=parent><span id=percent-child class=child></span></div>\
         <div id=rem class=parent><span id=rem-child class=child></span></div>\
         <div id=late></div><div id=early></div>",
    );
    let root = doc
        .nodes
        .iter()
        .position(|node| matches!(&node.kind,NodeKind::Element{tag,..} if tag=="html"))
        .unwrap();
    pixels(&computed[root], 40.0);
    factor(at(&doc, &computed, "factor"), 2.0);
    factor(at(&doc, &computed, "factor-child"), 2.0);
    assert_eq!(used(at(&doc, &computed, "factor")), 24.0);
    assert_eq!(used(at(&doc, &computed, "factor-child")), 36.0);
    for name in ["em", "em-child", "percent", "percent-child"] {
        pixels(at(&doc, &computed, name), 24.0);
    }
    for name in ["rem", "rem-child"] {
        pixels(at(&doc, &computed, name), 30.0);
    }
    for name in ["late", "early"] {
        pixels(at(&doc, &computed, name), 60.0);
    }
    for (value, expected) in [
        ("24px", 24.0),
        ("18pt", 24.0),
        ("1.5pc", 24.0),
        ("2em", 24.0),
        ("200%", 24.0),
        ("1.2rem", 24.0),
    ] {
        let (doc, computed) = styles(&format!("html{{font-size:20px}}#p{{font-size:12px}}#a{{--h:{value};line-height:var(--h)}}#b{{line-height:{value}}}"),
            "<div id=p><div id=a></div><div id=b></div></div>");
        pixels(at(&doc, &computed, "a"), expected);
        pixels(at(&doc, &computed, "b"), expected);
    }
}

#[test]
fn line_height_variable_cycles_tokens_and_existing_finite_bounds() {
    for unsupported in [
        "-1",
        "-1px",
        "2 px",
        "2\u{a0}px",
        "'2'",
        "2/3",
        "2px 3px",
        "auto",
        "NaN",
        "Infinity",
    ] {
        let (doc, computed) = styles(&format!("#p{{line-height:1.25}}#literal{{line-height:3;line-height:{unsupported}}}#variable{{--h:{unsupported};line-height:3;line-height:var(--h)}}"),
            "<div id=p><div id=literal></div><div id=variable></div></div>");
        factor(at(&doc, &computed, "literal"), 3.0);
        factor(at(&doc, &computed, "variable"), 1.25);
    }
    let (doc, computed) = styles(
        "#p{line-height:1.25}#cycle{--h:var(--h);line-height:3;line-height:var(--h)}\
         #fallback{--a:var(--b);--b:var(--a);line-height:var(--a,2)}\
         #joined{--n:2;line-height:3;line-height:var(--n)px}\
         #zero{--h:0;line-height:var(--h)}#cap{--h:99;line-height:var(--h)}",
        "<div id=p><div id=cycle></div><div id=fallback></div><div id=joined></div><div id=zero></div><div id=cap></div></div>");
    for (name, n) in [
        ("cycle", 1.25),
        ("fallback", 2.0),
        ("joined", 1.25),
        ("zero", 0.0),
        ("cap", 99.0),
    ] {
        factor(at(&doc, &computed, name), n);
    }
}

#[test]
fn line_height_variable_font_shorthand_and_sheet_rollback_share_one_order() {
    let (doc, computed) = styles(
        "#p{line-height:1.25;--h:3}\
         #a{line-height:var(--h);font:italic 700 12px/2 Geometry}\
         #b{font:italic 700 12px/2 Geometry;line-height:var(--h)}\
         #important{line-height:var(--h)!important;font:12px/2 Geometry}\
         #rollback{font:12px/2 Geometry}\
         #priority{font:12px/2 Geometry!important}\
         #invalid-font{line-height:2;font:bogus!important}\
         #revert{line-height:2}\
         #sheet-revert{line-height:2;line-height:revert-layer}\
         #wide{font:12px/2 Geometry;font:initial}\
         #whole{font:12px/2 Geometry;--font:24px/4 Geometry;font:var(--font);line-height:var(--h)}",
        "<div id=p><div id=a></div><div id=b></div><div id=important style='line-height:5'></div>\
         <div id=rollback style='font:30px/4 Geometry;line-height:revert-layer'></div>\
         <div id=priority style='font:30px/4 Geometry!important;line-height:var(--missing,revert-layer)!important'></div>\
         <div id=invalid-font style='line-height:3;line-height:revert-layer!important'></div>\
         <div id=revert style='line-height:4;line-height:revert'></div><div id=sheet-revert></div><div id=wide></div><div id=whole></div></div>");
    for (name, n) in [
        ("a", 2.0),
        ("b", 3.0),
        ("important", 3.0),
        ("rollback", 2.0),
        ("priority", 2.0),
        ("invalid-font", 2.0),
        ("revert", 1.25),
        ("sheet-revert", 1.25),
        ("whole", 3.0),
    ] {
        factor(at(&doc, &computed, name), n);
    }
    assert!(matches!(at(&doc,&computed,"wide").line_height,LineHeight::Normal));
    for name in ["a", "b"] {
        let style = at(&doc, &computed, name);
        assert!(style.bold && style.italic);
        assert_eq!(style.font_size, 12.0);
        assert_eq!(style.font_families, vec!["Geometry".to_owned()]);
    }
    for name in ["rollback", "priority"] {
        assert_eq!(at(&doc, &computed, name).font_size, 30.0);
    }
    assert_eq!(
        at(&doc, &computed, "whole").font_size,
        24.0,
        "Variable font shorthand supplies the size before the later line-height override"
    );
}

#[test]
fn line_height_variable_refused_substitution_inherits_without_reviving_previous_value() {
    let mut style = Style::default();
    style.line_height = LineHeight::Factor(3.0);
    style.font_size = 24.0;
    style.color = 0x123456;
    let mut parent = Style::default();
    parent.line_height = LineHeight::Length(Length::Px(28.0));
    let mut sheet = LineHeight::Factor(2.0);
    let declaration = Declaration {
        name: "line-height".into(),
        value: "var(--missing,2em)".into(),
        important: false,
        stylesheet: None,
    };
    let mut budget = custom_properties::Budget::default().operation(0, 0);
    assert!(apply(
        &mut style,
        &parent,
        &declaration,
        false,
        &mut sheet,
        &custom_properties::Variables::default(),
        &mut budget
    ).unwrap());
    pixels(&style, 28.0);
    assert!(matches!(sheet,LineHeight::Length(Length::Px(n)) if n==28.0));
    assert_eq!(style.font_size, 24.0);
    assert_eq!(style.color, 0x123456);
}


#[test]
fn line_height_number_range_literal_variable_shorthand_and_priority_preserve_authored_factors() {
 let(d,s)=styles("#p{line-height:2}#literal{line-height:24}#variable{--h:40;line-height:var(--h)}#font{font:16px/99 Geometry}#priority{line-height:24!important;line-height:2}","<div id=p><span id=literal></span><span id=variable></span><span id=font></span><span id=priority style='line-height:3'></span></div>");
 for(name,n)in[("literal",24.0),("variable",40.0),("font",99.0),("priority",24.0)]{factor(at(&d,&s,name),n);}
}
#[test]
fn line_height_number_range_inherits_numbers_and_recomputes_used_height_from_child_font() {
 let(d,s)=styles("#p{font-size:12px;line-height:24}#child{font-size:18px}#explicit{font-size:18px;line-height:inherit}#initial{line-height:initial}","<div id=p><span id=child></span><span id=explicit></span><span id=initial></span></div>");
 factor(at(&d,&s,"p"),24.0);assert_eq!(used(at(&d,&s,"p")),288.0);
 for name in["child","explicit"]{factor(at(&d,&s,name),24.0);assert_eq!(used(at(&d,&s,name)),432.0);}
 assert!(matches!(at(&d,&s,"initial").line_height,LineHeight::Normal));
}
#[test]
fn line_height_number_range_accepts_finite_representation_and_keeps_invalidity_distinct() {
 for n in[0.0,20.0,20.5,99.0,f32::MAX]{assert!(matches!(literal(&n.to_string(),LineHeight::Factor(2.0)),Some(LineHeight::Factor(value))if value==n));}
 for invalid in["-1","NaN","Infinity","1e100","99 1","99px px"]{assert!(literal(invalid,LineHeight::Factor(2.0)).is_none(),"{invalid}");}
 let(d,s)=styles("#p{line-height:99}#literal{line-height:24;line-height:-1}#invalid{line-height:24;--bad:-1;line-height:var(--bad)}","<div id=p><span id=literal></span><span id=invalid></span></div>");factor(at(&d,&s,"literal"),24.0);factor(at(&d,&s,"invalid"),99.0);
}
#[test]
fn line_height_number_range_native_declaration_names_and_authored_value_stay_exact() {
 assert_eq!(inline_declaration_names("line-height:24!important",&["line-height"],None).unwrap(),vec!["line-height".to_owned()]);
 let(mut work,mut copies)=(8*1024*1024,8*1024*1024);assert_eq!(inline_text_declarations("line-height:24 !important",&["line-height"],&mut CssBudget::new(&mut work,&mut copies)).unwrap(),vec![("line-height".into(),"24".into(),true)]);
}


#[test]
fn line_height_normal_keyword_defaults_literals_and_variables_preserve_computed_identity() {
 let(d,s)=styles("#number{line-height:1.5}#literal{line-height:normal}#variable{--h:NoRmAl;line-height:var(--h)}#initial{line-height:initial}","<div id=default></div><div id=number></div><div id=literal></div><div id=variable></div><div id=initial></div>");
 for name in["default","literal","variable","initial"]{assert!(matches!(at(&d,&s,name).line_height,LineHeight::Normal),"{name}");}factor(at(&d,&s,"number"),1.5);
}
#[test]
fn line_height_normal_keyword_inheritance_and_font_shorthand_reset_remain_distinct_from_numbers() {
 let(d,s)=styles("#p{font-size:12px;line-height:normal}#child{font-size:24px}#inherit{line-height:inherit}#unset{line-height:unset}#shorthand{line-height:3;font:24px Geometry}#explicit{font:24px/normal Geometry}#factor{font:24px/1.5 Geometry}","<div id=p><span id=child></span><span id=inherit></span><span id=unset></span><span id=shorthand></span><span id=explicit></span><span id=factor></span></div>");
 for name in["p","child","inherit","unset","shorthand","explicit"]{assert!(matches!(at(&d,&s,name).line_height,LineHeight::Normal),"{name}");}assert_eq!(at(&d,&s,"child").font_size,24.0);factor(at(&d,&s,"factor"),1.5);
}
#[test]
fn line_height_normal_keyword_priority_invalid_variable_and_font_initial_share_native_cascade() {
 let(d,s)=styles("#p{line-height:normal}#priority{line-height:normal!important;line-height:3}#invalid{line-height:3;--bad:bad;line-height:var(--bad)}#literal{line-height:normal;line-height:bad}#font{line-height:3;font:initial}","<div id=p><span id=priority style='line-height:4'></span><span id=invalid></span><span id=literal></span><span id=font></span></div>");
 for name in["priority","invalid","literal","font"]{assert!(matches!(at(&d,&s,name).line_height,LineHeight::Normal),"{name}");}
}
#[test]
fn line_height_normal_keyword_native_authored_declarations_keep_the_keyword() {
 assert_eq!(inline_declaration_names("line-height:normal!important",&["line-height"],None).unwrap(),vec!["line-height".to_owned()]);let(mut work,mut copies)=(8*1024*1024,8*1024*1024);assert_eq!(inline_text_declarations("line-height:NoRmAl !important",&["line-height"],&mut CssBudget::new(&mut work,&mut copies)).unwrap(),vec![("line-height".into(),"NoRmAl".into(),true)]);
}


#[test]
fn calculated_leading_typed_inheritance_shorthand_variables_and_native_admission() {
    let (d,s)=styles("html{font-size:20px}#p{font-size:12px;line-height:calc(1 + 1)}#child{font-size:18px}#length{font-size:12px;line-height:calc(100% + 1em)}#length-child{font-size:18px}#font{font:italic 700 12px/calc(1 + 1) Geometry}#variable{--h:calc(1rem + 50%);font-size:12px;line-height:var(--h)}",
        "<div id=p><span id=child></span></div><div id=length><span id=length-child></span></div><div id=font></div><div id=variable></div>");
    println!("calculated-leading observed parent={:?} child={:?} length={:?} shorthand={:?}",at(&d,&s,"p").line_height,at(&d,&s,"child").line_height,at(&d,&s,"length").line_height,at(&d,&s,"font").line_height);
    factor(at(&d,&s,"p"),2.0);factor(at(&d,&s,"child"),2.0);assert_eq!(used(at(&d,&s,"child")),36.0);
    pixels(at(&d,&s,"length"),24.0);pixels(at(&d,&s,"length-child"),24.0);pixels(at(&d,&s,"variable"),26.0);
    factor(at(&d,&s,"font"),2.0);assert_eq!(at(&d,&s,"font").font_size,12.0);assert!(at(&d,&s,"font").bold&&at(&d,&s,"font").italic);
    for value in ["calc(1 + 1)","calc(100% + 1em)","calc(1in / 4)","calc(-1)","calc(0% + 0px)"] {
        assert_eq!(inline_declaration_names(&format!("line-height:{value}"),&["line-height"],None).unwrap(),vec!["line-height".to_owned()],"{value}");
    }
}


#[test]
fn calculated_leading_invalidity_ranges_priority_and_budget_recovery() {
    for (source, expected) in [("calc(1 + 1 / 2)",1.5),("calc(-2)",0.0),("calc(2 * calc(1 + 1))",4.0)] {
        assert!(matches!(literal(source,LineHeight::Normal),Some(LineHeight::Factor(n)) if n==expected),"{source}");
    }
    for source in ["calc(1 + 1px)","calc(1% + 1)","calc(1 / 0)","calc(1e100)","calc(1px*1px)","calc(1px / 1px)","calc(1px+ 1px)","calc(1px +1px)","calc(1 px)","calc(1px) junk","calc(1px +\u{b} 1px)","calc(NaN)"] {
        assert!(literal(source,LineHeight::Normal).is_none(),"{source}");
    }
    assert!(literal(&format!("calc({}1)"," ".repeat(2048)),LineHeight::Normal).is_none());
    let (d,s)=styles("#p{line-height:1.25}#literal{line-height:3;line-height:calc(1 + 1px)}#invalid{--bad:calc(1 + 1px);line-height:3;line-height:var(--bad)}#priority{line-height:calc(1 + 1)!important}#negative{line-height:calc(1px - 20%);font-size:12px}#physical{line-height:calc(.25in + 0px)}#shorthand{line-height:3;font:italic 700 12px/calc(100% + 1em) Geometry}#rollback{font:12px/calc(1 + 1) Geometry}","<div id=p><span id=literal></span><span id=invalid></span><span id=priority style='line-height:4'></span><span id=negative></span><span id=physical></span><span id=shorthand></span><span id=rollback style='line-height:4;line-height:revert-layer'></span></div>");
    factor(at(&d,&s,"literal"),3.0);factor(at(&d,&s,"invalid"),1.25);factor(at(&d,&s,"priority"),2.0);pixels(at(&d,&s,"negative"),0.0);pixels(at(&d,&s,"physical"),24.0);pixels(at(&d,&s,"shorthand"),24.0);factor(at(&d,&s,"rollback"),2.0);
    for source in ["12px/inherit Geometry","12px/calc(1 + 1 Geometry","12px/calc(1 + 1)) Geometry","12px/calc(1 + 1)Geometry","12px/calc(1 + 1) / Geometry"] {assert!(font_shorthand(source,400).is_none(),"{source}");}
    let declaration=Declaration{name:"line-height".into(),value:"calc(1 + 1)".into(),important:false,stylesheet:None};let mut parent=Style::default();parent.line_height=LineHeight::Factor(1.25);let mut style=Style::default();style.line_height=LineHeight::Factor(3.0);let mut sheet=LineHeight::Factor(2.0);
    let (work,copies)=sizing_math::cost(&declaration.value);
    for (w,c) in [(work-1,copies),(work,copies-1)] {
        let mut budget=custom_properties::Budget::default().operation(w,c);
        assert!(apply(&mut style,&parent,&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut budget).is_err());factor(&style,3.0);assert!(matches!(sheet,LineHeight::Factor(2.0)));
    }
    let mut budget=custom_properties::Budget::default();assert!(apply(&mut style,&parent,&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut budget).unwrap());factor(&style,2.0);
    let doc=crate::html::parse("<style>span{font:12px/calc(100% + 1em) Geometry}#large{font-size:24px}</style><span id=first></span><div id=large><span id=second></span></div>");let before=format!("{:?}",doc.nodes);
    for transform in [false,true] {
        let(mut w,mut c)=(0,usize::MAX);let mut budget=CssBudget::new(&mut w,&mut c);
        let failed=if transform{compute_with_environment_and_properties_transform_budgeted(&doc,&HashMap::new(),None,None,&mut budget)}else{compute_with_environment_and_properties_budgeted(&doc,&HashMap::new(),None,None,&mut budget)};assert!(failed.is_err());assert_eq!(format!("{:?}",doc.nodes),before);
        let(mut w,mut c)=(usize::MAX,usize::MAX);let mut budget=CssBudget::new(&mut w,&mut c);
        let result=if transform{compute_with_environment_and_properties_transform_budgeted(&doc,&HashMap::new(),None,None,&mut budget)}else{compute_with_environment_and_properties_budgeted(&doc,&HashMap::new(),None,None,&mut budget)}.unwrap();pixels(at(&doc,&result.styles,"first"),24.0);pixels(at(&doc,&result.styles,"second"),24.0);assert_eq!(format!("{:?}",doc.nodes),before);
    }
}


#[test]
fn viewport_leading_literal_calculation_inheritance_shorthand_variables_and_native_admission() {
    let doc=crate::html::parse("<html><head><style>html{font-size:20px}#p{font-size:12px;line-height:calc(5vw + 100% + 1em)}#c{font-size:18px}#vw{line-height:5vw}#vh{line-height:5vh}#font{font:italic 700 12px/calc(5vw + 4px) Geometry}#variable{font-size:12px;--h:calc(5vh + 1rem + 50%);line-height:var(--h)}</style></head><body><div id=p><span id=c></span></div><div id=vw></div><div id=vh></div><div id=font></div><div id=variable></div></body></html>");
    for(width,height)in[(640.0,360.0),(560.0,440.0)] {
        let env=Some(MediaEnvironment{width,height,hover:Hover::Hover});let s=compute_with_environment(&doc,&HashMap::new(),None,env);
        println!("viewport-leading observed {width}x{height}: parent={:?} child={:?} vw={:?} vh={:?} font={:?}",at(&doc,&s,"p").line_height,at(&doc,&s,"c").line_height,at(&doc,&s,"vw").line_height,at(&doc,&s,"vh").line_height,at(&doc,&s,"font").line_height);
        for name in ["p","c"]{pixels(at(&doc,&s,name),width as f32*0.05+24.0);}
        pixels(at(&doc,&s,"vw"),width as f32*0.05);pixels(at(&doc,&s,"vh"),height as f32*0.05);
        pixels(at(&doc,&s,"font"),width as f32*0.05+4.0);assert!(at(&doc,&s,"font").bold&&at(&doc,&s,"font").italic);
        pixels(at(&doc,&s,"variable"),height as f32*0.05+26.0);
    }
    for value in ["5vw","5vh","calc(5vw + 1em)","calc(5vh + 50%)"] {
        assert_eq!(inline_declaration_names(&format!("line-height:{value}"),&["line-height"],None).unwrap(),vec!["line-height".to_owned()],"{value}");
    }
}

#[test]
fn viewport_leading_missing_invalid_environment_preserves_unresolved_and_defining_font() {
    let doc=crate::html::parse("<style>#p{font-size:12px;line-height:calc(5vw + 100% + 1em)}#c{font-size:18px}</style><div id=p><span id=c></span></div>");
    for env in [None,Some(MediaEnvironment{width:f64::NAN,height:360.0,hover:Hover::Hover}),Some(MediaEnvironment{width:640.0,height:-1.0,hover:Hover::Hover})] {
        let s=compute_with_environment(&doc,&HashMap::new(),None,env);
        println!("viewport-leading unavailable parent={:?} child={:?}",at(&doc,&s,"p").line_height,at(&doc,&s,"c").line_height);
        for name in ["p","c"] {
            let style=at(&doc,&s,name);let LineHeight::Length(length)=style.line_height else{panic!("Viewport leading must remain an unresolved length: {:?}",style.line_height)};
            assert!(length.resolve(style.font_size,style.font_size,style.root_font_size).is_none());
            let resolved=sizing_math::resolve_viewport(length,Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover}));
            assert_eq!(resolved.resolve(18.0,18.0,20.0),Some(56.0),"Defining percentage/font must not rebind to child");
        }
    }
}


#[test]
fn viewport_leading_resource_cascade_and_zero_recovery() {
    let env=Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover});
    for source in ["-1vw","1 vw","1vh 2px","calc(1vw + 1)","calc(1vh / 0)","calc(1vw*1px)","calc(1vmin + 1px)","calc(1vw +\u{b} 1px)"] {
        assert!(literal(source,LineHeight::Normal).is_none(),"{source}");
    }
    for source in ["0vw","0vh","calc(0vh)","calc(-1vw)"] {
        let value=computed(literal(source,LineHeight::Normal).unwrap(),12.0,20.0,env);
        assert!(matches!(value,LineHeight::Length(Length::Px(n)) if n==0.0),"{source}: {value:?}");
    }
    let d=crate::html::parse("<style>#p{font-size:12px;line-height:2}#literal{line-height:5vw!important}#invalid{--h:calc(1vw + 1);line-height:5vw;line-height:var(--h)}#rollback{line-height:5vh}#font{font:12px/calc(5vw + 4px) Geometry}</style><div id=p><span id=literal style='line-height:5vh'></span><span id=invalid></span><span id=rollback style='line-height:3;line-height:revert-layer'></span><span id=font></span></div>");
    let s=compute_with_environment(&d,&HashMap::new(),None,env);pixels(at(&d,&s,"literal"),32.0);factor(at(&d,&s,"invalid"),2.0);pixels(at(&d,&s,"rollback"),18.0);pixels(at(&d,&s,"font"),36.0);
    let declaration=Declaration{name:"line-height".into(),value:"calc(5vw + 1em)".into(),important:false,stylesheet:None};let parent=Style::default();let mut style=Style::default();style.line_height=LineHeight::Factor(3.0);let mut sheet=LineHeight::Factor(2.0);let(work,copies)=sizing_math::cost(&declaration.value);
    for(w,c)in[(work-1,copies),(work,copies-1)] {
        let mut budget=custom_properties::Budget::default().operation(w,c);
        assert!(apply(&mut style,&parent,&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut budget).is_err());factor(&style,3.0);assert!(matches!(sheet,LineHeight::Factor(n)if n==2.0));
    }
    let mut budget=custom_properties::Budget::default();assert!(apply(&mut style,&parent,&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut budget).unwrap());style.line_height=computed(style.line_height,12.0,20.0,env);pixels(&style,44.0);
    let before=format!("{:?}",d.nodes);
    for transform in [false,true] {
        let(mut w,mut c)=(0,usize::MAX);let mut budget=CssBudget::new(&mut w,&mut c);
        let failed=if transform{compute_with_environment_and_properties_transform_budgeted(&d,&HashMap::new(),None,env,&mut budget)}else{compute_with_environment_and_properties_budgeted(&d,&HashMap::new(),None,env,&mut budget)};assert!(failed.is_err());assert_eq!(format!("{:?}",d.nodes),before);
        let(mut w,mut c)=(usize::MAX,usize::MAX);let mut budget=CssBudget::new(&mut w,&mut c);
        let result=if transform{compute_with_environment_and_properties_transform_budgeted(&d,&HashMap::new(),None,env,&mut budget)}else{compute_with_environment_and_properties_budgeted(&d,&HashMap::new(),None,env,&mut budget)}.unwrap();pixels(at(&d,&result.styles,"font"),36.0);assert_eq!(format!("{:?}",d.nodes),before);
    }
    let zero=Some(MediaEnvironment{width:0.0,height:0.0,hover:Hover::Hover});
    let value=computed(literal("calc(5vw + 1em)",LineHeight::Normal).unwrap(),12.0,20.0,zero);assert!(matches!(value,LineHeight::Length(Length::Px(n))if n==12.0));
}
