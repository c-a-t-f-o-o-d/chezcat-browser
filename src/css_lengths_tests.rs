//! Calculations and window units in every property of a page that takes a
//! length. https://www.w3.org/TR/css-values-4/#math
use super::*;

const WINDOW: MediaEnvironment = MediaEnvironment { width: 1000.0, height: 400.0, hover: Hover::Hover };

fn styled(sheet: &str) -> Style {
    let mut document = crate::html::parse(&format!("<!doctype html><style>html{{font-size:10px}}#p{{font-size:20px}}{sheet}</style><div id=p><div id=t>a</div></div>"));
    document.media_environment = Some(WINDOW);
    let node = (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some("t")).expect("no element");
    let mut style = Style::clone(&compute(&document, &HashMap::new())[node]);
    style.sized = [false; 2];
    style
}

/// The width for a reference of 200 px, with a font of 20 px.
fn width(value: &str) -> Option<f32> {
    let style = styled(&format!("#t{{width:7px;width:{value}}}"));
    style.width.resolve(200.0, style.font_size, style.root_font_size)
}

#[test]
fn functions_take_sums_of_units_and_percentages() {
    for (value, wanted) in [
        ("min(100%,150px)", 150.0), ("min(50%,150px)", 100.0), ("max(50%,150px,10em)", 200.0), ("clamp(10px,50%,60px)", 60.0), ("clamp(120px,50%,60px)", 120.0),
        ("clamp(none,50%,60px)", 60.0), ("MIN(1in, 100PX)", 96.0), ("calc(min(100%,150px) - 2 * 1rem)", 130.0), ("min(100% - 20px, 50em)", 180.0),
        ("calc(100% / 3)", 200.0 / 3.0), ("calc((100% - 20px) / 2)", 90.0), ("max(1px,min(2em,30%))", 40.0), ("round(up,33px,10px)", 40.0), ("round(33px,10px)", 30.0),
        ("round(down,47%,25px)", 75.0), ("mod(33px,10px)", 3.0), ("rem(33px,10px)", 3.0), ("calc(10px * sin(30deg))", 5.0), ("calc(10px * sqrt(16))", 40.0),
        ("hypot(30px,40px)", 50.0), ("abs(-3em)", 60.0), ("calc(sign(-2px) * -9px)", 9.0), ("calc(1px * pow(2,5))", 32.0), ("calc(8px / (1px / 1px))", 8.0),
        ("calc(1px * pi)", std::f32::consts::PI), ("calc(-5px)", 0.0), ("min(-5px,5px)", 0.0), ("calc(1px * (1 / 0))", 100_000.0), ("calc(0px / 0)", 0.0),
        ("calc(1px + 2)", 7.0), ("min(1px,2)", 7.0), ("min()", 7.0), ("min(1px 2px)", 7.0), ("clamp(1px,2px)", 7.0), ("calc(1px * 1px)", 7.0), ("calc(1px+2px)", 7.0),
        ("calc(1px / 1px * 9px)", 9.0), ("minimum(1px,2px)", 7.0), ("min(1px,2px)px", 7.0), ("min(1px,2px) 3px", 7.0), ("sqrt(4px)", 7.0), ("calc(1ms)", 7.0),
    ] {
        let found = width(value).unwrap_or(-1.0);
        assert!((found - wanted).abs() < 0.001, "{value}: {found} instead of {wanted}");
    }
}

#[test]
fn units_of_the_window_follow_its_sides() {
    for prefix in ["", "s", "l", "d"] {
        for (unit, wanted) in [("vw", 100.0), ("vh", 40.0), ("vmin", 40.0), ("vmax", 100.0), ("vi", 100.0), ("vb", 40.0)] {
            assert_eq!(width(&format!("10{prefix}{unit}")), Some(wanted), "{prefix}{unit}");
            assert_eq!(width(&format!("calc(10{prefix}{unit} + 1px)")), Some(wanted + 1.0), "calc {prefix}{unit}");
            assert_eq!(width(&format!("10{}", format!("{prefix}{unit}").to_ascii_uppercase())), Some(wanted), "large {prefix}{unit}");
        }
    }
    let margin = |value: &str| styled(&format!("#t{{margin-left:{value}}}")).margin[3].clone();
    assert_eq!([margin("-10vmin"), margin("-10vmax"), margin("-10dvh")], [Length::Px(-40.0), Length::Px(-100.0), Length::Px(-40.0)]);
    for value in ["10v", "10vx", "10xvw", "-1vmin", "10 vmin", "10vminx", "10svpx"] { assert_eq!(width(value), Some(7.0), "{value}"); }
}

/// Properties with one length, and what stays when percentages are not allowed.
const PROPERTIES: &[(&str, bool)] = &[
    ("width", true), ("height", true), ("min-width", true), ("min-height", true), ("max-width", true), ("max-height", true), ("flex-basis", true), ("row-gap", true),
    ("column-gap", true), ("margin-top", true), ("margin-right", true), ("margin-bottom", true), ("margin-left", true), ("padding-top", true), ("padding-right", true),
    ("padding-bottom", true), ("padding-left", true), ("top", true), ("right", true), ("bottom", true), ("left", true), ("text-indent", true), ("font-size", true),
    ("line-height", true), ("grid-template-columns", true), ("translate", true), ("border-top-width", false), ("border-right-width", false), ("border-bottom-width", false),
    ("border-left-width", false), ("border-spacing", false), ("letter-spacing", false), ("word-spacing", false), ("tab-size", false), ("scroll-margin-top", false),
    ("scroll-padding-top", true), ("border-top-left-radius", true), ("background-position", false), ("background-size", true), ("object-position", false),
];

#[test]
fn every_property_with_lengths_takes_calculations() {
    let mut wrong = Vec::new();
    for &(name, percent) in PROPERTIES {
        // A child that inherits a value gets it with the fonts put in.
        let look = |value: &str| format!("{:?}", styled(&format!("#p,#t{{border-style:solid;{name}:3px}}#p{{{name}:{value}}}#t{{{name}:inherit}}")));
        let kept = look("bogus");
        // The size of a font itself counts in the font of its parent, 10 px.
        let em: f32 = if name == "font-size" { 10.0 } else { 20.0 };
        for (value, plain) in [("max(5px,1em)", em), ("min(20px,2vw)", 20.0), ("clamp(1px,12px,2rem)", 12.0), ("calc(1em - 4px)", em - 4.0), ("5vmin", 20.0),
            ("round(up,11px,4px)", 12.0), ("var(--none,min(12px,1em))", em.min(12.0)), ("1in", 96.0), ("calc(1px * 1px)", 3.0), ("min(3px,a)", 3.0)] {
            // Without a font of its own an element that has another size differs.
            if name == "font-size" && plain == 3.0 { if look(value) != kept { wrong.push(format!("{name}: {value}")); } continue; }
            let plain = look(&format!("{plain}px"));
            if look(value) != plain { wrong.push(format!("{name}: {value}\n  {}\n  {plain}", look(value))); }
        }
        if (look("min(5%,1px)") != kept) != percent { wrong.push(format!("{name}: percentage")); }
    }
    let short: Vec<String> = wrong.iter().map(|text| text.lines().next().unwrap_or("").to_owned()).collect();
    assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), short.join("\n"));
}

#[test]
fn shorthands_split_values_between_functions() {
    let same = |own: &str, wanted: &str| assert_eq!(format!("{:?}", styled(&format!("#t{{border-style:solid;{own}}}"))), format!("{:?}", styled(&format!("#t{{border-style:solid;{wanted}}}"))), "{own}");
    same("margin:min(5px, 9px) max(1px , 2px)", "margin:5px 2px");
    same("padding:clamp(1px, 2px, 3px) calc( 2px + 3px )", "padding:2px 5px");
    same("border-width:min(5px, 9px) 2px", "border-width:5px 2px");
    same("border:max(2px, 1px) solid red", "border:2px solid red");
    same("border-spacing:max(2px, 1px) min(3px, 4px)", "border-spacing:2px 3px");
    same("gap:max(2px, 1px) min(3px, 4px)", "gap:2px 3px");
    same("inset:max(2px, 1px) auto", "inset:2px auto");
    same("border-radius:max(2px, 1px) 5px", "border-radius:2px 5px");
    same("flex:1 1 max(2px, 1px)", "flex:1 1 2px");
    same("font:max(12px, 1px)/max(2, 1) Arial", "font:12px/2 Arial");
    same("scroll-margin:max(2px, 1px) 3px", "scroll-margin:2px 3px");
    same("grid-template-columns:minmax(max(2px, 1px), 1fr) repeat(2, min(5px, 6px))", "grid-template-columns:minmax(2px, 1fr) 5px 5px");
    same("background-size:max(2px, 1px) auto", "background-size:2px auto");
}

#[test]
fn a_font_size_in_a_calculation_is_the_one_of_the_parent() {
    for (value, wanted) in [("clamp(1rem, 2vw, 3rem)", 20.0), ("clamp(1rem, 10vw, 3rem)", 30.0), ("clamp(1rem, 1vw + 1em, 3rem)", 30.0), ("max(50%, 1.5em)", 30.0), ("min(300%, 2.5rem)", 25.0)] {
        assert_eq!(styled(&format!("#t{{font-size:{value}}}")).font_size, wanted, "{value}");
    }
    // Numbers as line heights go on as numbers, and lengths as lengths.
    let leading = |sheet: &str| styled(sheet).line_height;
    assert!(matches!(leading("#t{line-height:max(1, 2)}"), LineHeight::Factor(2.0)));
    assert!(matches!(leading("#p{line-height:max(1em, 50%)}#t{font-size:5px}"), LineHeight::Length(Length::Px(20.0))));
}

/// https://www.w3.org/TR/css-syntax-3/#consume-function
#[test]
fn the_end_of_the_text_closes_a_function() {
    assert_eq!(box_spacing::length("calc(2 * 3px", false), Some(Length::Px(6.0)));
    assert_eq!(box_spacing::length("min(4px, max(1px, 3px", false), Some(Length::Px(3.0)));
}

#[test]
fn division_by_zero_ends_at_the_limits_of_a_property() {
    let plain = styled("");
    let same = |own: &str, wanted: &str| assert_eq!(format!("{:?}", styled(own)), format!("{:?}", styled(wanted)), "{own}");
    let large = Length::Px(100_000.0);
    let style = styled("#t{width:calc(1px / 0);margin:calc(-1px / 0) calc(1em / 0) calc(1px * NaN) 0;top:calc(20px / 0);letter-spacing:calc(1px / 0);word-spacing:calc(-1px / 0);border-radius:calc(4px / 0)}");
    assert_eq!((&style.width, &style.inset[0], &style.letter_spacing, &style.word_spacing), (&large, &large, &large, &Length::Px(-100_000.0)));
    assert_eq!(style.margin[2], plain.margin[2]);
    assert_eq!([0, 1].map(|side| style.margin[side].resolve(0.0, 20.0, 10.0)), [Some(-100_000.0), Some(100_000.0)]);
    assert_eq!(style.border_radius, [const { Some(Length::Px(100_000.0)) }; 4]);
    same("#t{font-size:calc(1px / 0)}", "#t{font-size:9999px}");
    same("#t{tab-size:calc(-2 / 0)}", "#t{tab-size:0}");
    same("#t{line-height:calc(-1 / 0)}", "#t{line-height:0}");
    same("#t{background-size:calc(-1px / 0)}", "#t{background-size:0px}");
}

#[test]
fn a_calculation_is_written_with_its_functions() {
    for (source, wanted) in [
        ("min(100%, 50px)", "min(100%, 50px)"), ("max(1em , 2VW)", "max(1em, 2vw)"), ("clamp(none, 10dvh, 5rem)", "clamp(none, 10dvh, 5rem)"), ("round(up, 5px, 2%)", "round(up, 5px, 2%)"),
        ("calc(2 * min(1px, 3%))", "calc(2 * min(1px, 3%))"), ("calc((1px + 2%) * sign(1%) / (2 * 3))", "calc((1px + 2%) * sign(1%) / 6)"),
        ("calc(5px - (1px - min(1%, 2px)))", "calc(5px - (1px - min(1%, 2px)))"), ("calc(1% + max(1px * infinity, 1%))", "calc(1% + max(infinity * 1px, 1%))"),
        ("min(1px + 2px * 3, 50% / 2)", "min(7px, 25%)"), ("max(min(1in, 100px), 1em * 2)", "max(96px, 1em * 2)"), ("calc(1px * sin(90deg) + 1%)", "calc(1px + 1%)"),
        ("max(1px * (4px / 2px), 1%)", "max(2px, 1%)"), ("min(5%, 10%)", "min(5%, 10%)"), ("calc(1px / 0)", "calc(infinity * 1px)"), ("calc(1px * NaN)", "calc(NaN * 1px)"),
        ("clamp(none, 3px, none)", "calc(3px)"), ("max(1px * cos(asin(0)), 1vw)", "max(1px, 1vw)"), ("calc(1px - min(1em, 2vw) - 3px)", "calc(1px - min(1em, 2vw) - 3px)"),
    ] {
        assert_eq!(math::Calculation::parse_with_units(source, Percentages::Length).unwrap().text(), wanted, "{source}");
        assert_eq!(math::Calculation::parse_with_units(wanted, Percentages::Length).unwrap().text(), wanted, "again {source}");
    }
}

/// Numbers and whole numbers from calculations. A half goes up, and what is
/// outside the range of a property ends at its limit.
/// https://www.w3.org/TR/css-values-4/#calc-range
#[test]
fn every_property_with_numbers_takes_calculations() {
    let look = |own: &str| format!("{:?}", styled(&format!("#t{{{own}}}")));
    for (name, value, wanted) in [
        ("z-index", "calc(1 + 1)", "2"), ("z-index", "calc(2.5)", "3"), ("z-index", "calc(-2.5)", "-2"), ("z-index", "calc(-2.6)", "-3"), ("z-index", "max(1, 7)", "7"),
        ("z-index", "calc(1 / 0)", "2147483647"), ("z-index", "calc(-1 / 0)", "-2147483648"), ("z-index", "calc(NaN)", "0"), ("z-index", "calc(1px / 1px)", "1"),
        ("z-index", "var(--none, calc(3 * 2))", "6"), ("order", "calc(1 + 1)", "2"), ("order", "calc(0.4)", "0"), ("order", "min(3, -4)", "-4"),
        ("flex-grow", "calc(1 / 4)", "0.25"), ("flex-grow", "calc(1 - 2)", "0"), ("flex-shrink", "clamp(1, 5, 3)", "3"), ("flex", "calc(1 + 1) max(3, 2) min(5px, 6px)", "2 3 5px"),
        ("flex", "calc(1 + 1)", "2"), ("font-weight", "calc(100 * 7)", "700"), ("font-weight", "calc(5000)", "1000"), ("font-weight", "calc(-5)", "1"), ("font-weight", "550.4", "550"), ("font-weight", "5e2", "500"),
        ("font", "calc(300 + 400) 12px a", "700 12px a"), ("opacity", "calc(1 / 4)", "0.25"), ("line-height", "calc(3 / 2)", "1.5"), ("tab-size", "round(4.4)", "4"),
        ("grid-column", "calc(1 + 1) / span calc(4 / 2)", "2 / span 2"), ("grid-column-start", "calc(-1)", "-1"), ("grid-column-end", "span calc(-3)", "span 1"),
        ("grid-column", "calc(6 / 2)", "3"), ("grid-template-columns", "repeat(calc(1 + 1), 5px)", "5px 5px"), ("grid-template-columns", "repeat(calc(-1), 5px)", "5px"),
    ] {
        assert_eq!(look(&format!("{name}:{value}")), look(&format!("{name}:{wanted}")), "{name}: {value}");
    }
    for (name, first, wrong) in [("z-index", "4", ["calc(1px)", "calc(1 + 1px)", "calc(1%)", "calc(1)px"]), ("order", "4", ["calc(1px)", "min()", "calc(1%)", "calc(1) 2"]),
        ("flex-grow", "4", ["calc(1px)", "calc(1%)", "-1", "calc(1 +1)"]), ("font-weight", "300", ["calc(1px)", "calc(1%)", "0", "1000.5"]),
        ("grid-column", "4", ["calc(0)", "calc(1px)", "calc(1) / 0", "calc(1) / 2 / 3"]), ("grid-template-columns", "1px", ["repeat(calc(1px), 1px)", "repeat(calc(1%), 1px)", "repeat(0, 1px)", "calc(1fr)"])] {
        for value in wrong { assert_eq!(look(&format!("{name}:{first};{name}:{value}")), look(&format!("{name}:{first}")), "{name}: {value}"); }
    }
}

#[test]
fn a_declaration_keeps_a_calculated_number_as_it_is() {
    for (source, wanted) in [("calc(1 + 1.5)", "calc(2.5)"), ("max(1, 2)", "calc(2)"), ("calc(1 / 0)", "calc(infinity)"), ("4", "4")] {
        assert_eq!([z_index::specified(source), order::specified(source)], [Some(wanted.to_owned()), Some(wanted.to_owned())], "{source}");
    }
}
