//! Finite font allowance refusal must not expose a complete stale snapshot.
use super::*;

const PROPERTIES: [&str; 4] = ["font", "font-family", "font-style", "font-weight"];

fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap()
}

fn source(property: &str, heavy: bool) -> String {
    let repeated = if heavy {
        format!("font-family:'{}';", "F".repeat(250)).repeat(4000)
    } else { String::new() };
    let source = format!(
        "#parent{{font:italic 500 20px/1.75 'Parent Face',serif;--visible:yes}}\
         #target{{font:800 27px/2.25 'Child Face',monospace;{repeated}{property}:var(--missing)}}"
    );
    let usage = StylesheetLimits::default().accept(&source, StylesheetUsage::default()).unwrap();
    assert_eq!((usage.bytes, usage.rules), (source.len(), 2), "the complete fixture must be admitted");
    source
}

fn document() -> Document {
    crate::html::parse("<!doctype html><html><head><link id=sheet rel=stylesheet href=fonts.css></head><body><div id=parent><div id=target></div></div></body></html>")
}

fn budgeted(doc: &Document, external: &HashMap<usize, String>, transform: bool) -> Result<CascadeOutput, String> {
    let (mut work, mut copies) = (usize::MAX, usize::MAX);
    let mut budget = CssBudget::new(&mut work, &mut copies);
    if transform {
        compute_with_environment_and_properties_transform_budgeted(doc, external, None, None, &mut budget)
    } else {
        compute_with_environment_and_properties_budgeted(doc, external, None, None, &mut budget)
    }
}

fn recovered(doc: &Document, result: &CascadeOutput, property: &str) {
    let target = id(doc, "target");
    let style = &result.styles[target];
    let whole = property == "font";
    assert_eq!(style.font_families, if whole || property == "font-family" {
        vec!["Parent Face", "serif"]
    } else { vec!["Child Face", "monospace"] });
    let weight = if whole || property == "font-weight" { 500 } else { 800 };
    let size = if whole { 20.0 } else { 27.0 };
    assert_eq!((style.font_weight, style.bold), (weight, weight >= 600));
    assert_eq!(style.italic, whole || property == "font-style");
    assert_eq!(style.font_size, size);
    assert!(matches!(style.line_height, LineHeight::Factor(value)
        if value == if whole { 1.75 } else { 2.25 }));
    assert_eq!(result.computed_properties.read_font_size(target), Ok(Some(size)));
    assert_eq!(result.computed_properties.read(target, "--visible"), Ok(Some("yes")));
}

#[test]
fn font_finite_allowance_refuses_both_budgeted_routes_and_fresh_sources_recover() {
    for property in PROPERTIES {
        let doc = document();
        let before = format!("{:?}", doc.nodes);
        let sheet = id(&doc, "sheet");
        let mut external = HashMap::from([(sheet, source(property, true))]);
        for transform in [false, true] {
            assert!(budgeted(&doc, &external, transform).is_err(),
                "{property}: an ample caller budget cannot hide the finite font allowance refusal, route {transform}");
            assert_eq!(format!("{:?}", doc.nodes), before);
        }
        external.insert(sheet, source(property, false));
        for transform in [false, true] {
            recovered(&doc, &budgeted(&doc, &external, transform).unwrap(), property);
            assert_eq!(format!("{:?}", doc.nodes), before);
        }
    }
}

#[test]
fn font_finite_allowance_keeps_unmetered_readback_incomplete_until_fresh_recovery() {
    for property in PROPERTIES {
        let doc = document();
        let before = format!("{:?}", doc.nodes);
        let sheet = id(&doc, "sheet");
        let target = id(&doc, "target");
        let mut external = HashMap::from([(sheet, source(property, true))]);
        let refused = compute_with_environment_and_properties(&doc, &external, None, None);
        assert_eq!(refused.computed_properties.read_font_size(target), Err(ComputedStyleUnavailable), "{property}");
        assert_eq!(refused.computed_properties.read(target, "--visible"), Err(ComputedStyleUnavailable), "{property}");
        assert_eq!(format!("{:?}", doc.nodes), before);
        external.insert(sheet, source(property, false));
        recovered(&doc, &compute_with_environment_and_properties(&doc, &external, None, None), property);
        assert_eq!(format!("{:?}", doc.nodes), before);
    }
}

#[test]
fn repeated_sheet_font_does_not_reparse_the_same_stack_per_result() {
    let source = format!(
        "<!doctype html><html><head><link id=sheet rel=stylesheet href=fonts.css></head>\
         <body>{}<span id=last></span></body></html>", "<span></span>".repeat(1200)
    );
    let doc = crate::html::parse(&source);
    let family = "Sample Display".repeat(8);
    let sheet = format!("span{{font-family:'{family}',Arial,sans-serif;font-weight:600;font-style:italic}}");
    let external = HashMap::from([(id(&doc, "sheet"), sheet)]);
    let target = id(&doc, "last");
    for transform in [false, true] {
        let output = budgeted(&doc, &external, transform).unwrap();
        let style = &output.styles[target];
        assert_eq!(style.font_families, [family.as_str(), "Arial", "sans-serif"]);
        assert!(style.italic && style.bold);
        assert_eq!(style.font_weight, 600);
        assert_eq!(output.computed_properties.read_font_size(target), Ok(Some(16.0)));
    }
}

#[test]
fn reused_literals_keep_inheritance_relative_units_and_substitutions_local() {
    let doc = crate::html::parse(
        "<style>span {font:bolder 150%/1.25 Arial} i {font-family:var(--face)} b {font-family:inherit}</style>\
         <div style='font:400 10px First;--face:One'><span id=a></span><i id=u></i><b id=p></b></div>\
         <div style='font:400 20px Second;--face:Two'><span id=b></span><i id=v></i><b id=q></b></div>\
         <div style='font:700 20px Third'><span id=c></span></div>"
    );
    let output = budgeted(&doc, &HashMap::new(), false).unwrap();
    let style = |name: &str| &output.styles[id(&doc, name)];
    for (name, size, weight) in [("a", 15.0, 700), ("b", 30.0, 700), ("c", 30.0, 900)] {
        assert_eq!((style(name).font_size, style(name).font_weight), (size, weight));
        assert!(matches!(style(name).line_height, LineHeight::Factor(1.25)));
    }
    for (name, face) in [("u", "One"), ("v", "Two"), ("p", "First"), ("q", "Second")] {
        assert_eq!(style(name).font_families, [face]);
    }
}

#[test]
fn reused_family_still_requires_copy_admission_before_assignment() {
    let mut cache = font_values::LiteralCache::default();
    let declarations = parse_declarations("font-family:'Sample Face',serif");
    let mut apply = |style: &mut Style, budget: &mut custom_properties::Budget| {
        font_values::apply(style, &Style::default(), &declarations[0],
            &custom_properties::Variables::default(), budget, true,
            &mut true, true, true, &mut cache, Some((0, 0)))
    };
    let mut first = Style::default();
    assert_eq!(apply(&mut first, &mut custom_properties::Budget::default()), Ok(true));
    let mut later = Style::default();
    let before = later.font_families.clone();
    assert_eq!(apply(&mut later, &mut custom_properties::Budget::with_remaining(1000, 0)), Err(()));
    assert_eq!(later.font_families, before);
    assert_eq!(apply(&mut later, &mut custom_properties::Budget::with_remaining(1000, 100)), Ok(true));
    assert_eq!(later.font_families, first.font_families);
}

#[test]
fn calculated_font_size_refusal_and_cancelled_metric_dependencies_recover_truthfully() {
    let parent=Style{font_size:20.0,..Style::default()};
    let environment=Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover});
    for (work,copies) in [(0,usize::MAX),(usize::MAX,0)] {
        let d=Declaration{name:"font-size".into(),value:"calc(5vw + 50%)".into(),important:false,stylesheet:None};
        let mut style=Style::default();let mut known=true;
        let mut budget=custom_properties::Budget::with_remaining(work,copies);
        custom_properties::apply_font_size_with_environment(&mut style,&parent,&d,
            &custom_properties::Variables::default(),&mut budget,&mut known,true,true,environment);
        assert!(!known);assert_eq!(style.font_size,20.0);
        let (_,_,work_refused,copy_refused)=budget.usage();assert!(work_refused||copy_refused);
        custom_properties::apply_font_size_with_environment(&mut style,&parent,&d,
            &custom_properties::Variables::default(),&mut custom_properties::Budget::default(),&mut known,true,true,environment);
        assert!(known);assert_eq!(style.font_size,42.0);
    }
    for (value,parent_known,root_known,expected_known,expected) in [
        ("calc(2em - 2em + 24px)",false,true,false,24.0),
        ("calc(1rem - 1rem + 24px)",true,false,false,24.0),
        ("calc(24px + 0%)",false,true,false,24.0),
        ("calc(24px + 0px)",false,false,true,24.0),
        ("calc(1px - 20px)",true,true,true,1.0),
        ("calc(1px * 1000)",true,true,true,256.0),
    ] {
        let d=Declaration{name:"font-size".into(),value:value.into(),important:false,stylesheet:None};
        let mut style=Style::default();let mut known=true;
        custom_properties::apply_font_size_with_environment(&mut style,&parent,&d,
            &custom_properties::Variables::default(),&mut custom_properties::Budget::default(),&mut known,parent_known,root_known,environment);
        assert_eq!(known,expected_known,"{value}");assert_eq!(style.font_size,expected,"{value}");
    }
}

#[test]
fn calculated_font_shorthand_cache_pays_before_reparse_and_recomputes_element_metrics() {
    let d=Declaration{name:"font".into(),value:"italic 700 calc(5vw + 50%)/calc(100% + 1em) Geometry".into(),important:false,stylesheet:None};
    let mut cache=font_values::LiteralCache::default();
    let mut parent=Style{font_size:20.0,..Style::default()};
    let mut first=Style::default();let mut known=true;
    assert_eq!(font_values::apply_with_environment(&mut first,&parent,&d,
        &custom_properties::Variables::default(),&mut custom_properties::Budget::default(),true,
        &mut known,true,true,&mut cache,Some((0,0)),
        Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover})),Ok(true));
    assert!(known);assert_eq!(first.font_size,42.0);
    for (work,copies) in [(1,usize::MAX),(usize::MAX,0)] {
        let mut style=Style::default();let before=format!("{style:?}");known=true;
        assert_eq!(font_values::apply_with_environment(&mut style,&parent,&d,
            &custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies),true,
            &mut known,true,true,&mut cache,Some((0,0)),
            Some(MediaEnvironment{width:560.0,height:440.0,hover:Hover::Hover})),Err(()));
        assert!(!known);assert_eq!(format!("{style:?}"),before);
    }
    parent.font_size=30.0;
    let mut later=Style::default();known=true;
    assert_eq!(font_values::apply_with_environment(&mut later,&parent,&d,
        &custom_properties::Variables::default(),&mut custom_properties::Budget::default(),true,
        &mut known,true,true,&mut cache,Some((0,0)),
        Some(MediaEnvironment{width:560.0,height:440.0,hover:Hover::Hover})),Ok(true));
    assert!(known);assert_eq!(later.font_size,43.0);assert!(later.bold&&later.italic);
    assert_eq!(later.font_families,["Geometry"]);
}
