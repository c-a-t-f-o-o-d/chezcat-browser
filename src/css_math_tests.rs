//! Results that follow from the definitions of the functions.
use super::*;

fn parse(text: &str, percentages: Percentages) -> Option<Calculation> {
    Calculation::parse(text, percentages, &|unit| match unit { "px" => Some(1.), "in" => Some(96.), "em" => Some(20.), _ => None })
}
fn read(text: &str) -> Calculation { parse(text, Percentages::Length).expect(text) }
fn check(cases: &[(&str, f64)]) {
    for &(text, expected) in cases {
        let found = read(text).value(200.);
        assert!(found == expected || (found - expected).abs() < 1e-9 * expected.abs().max(1.), "{found} {expected}: {text}");
    }
}

#[test]
fn css_math_compares_and_limits_values() {
    check(&[
        ("min(3px, 2px, 5px)", 2.), ("max(3px,2em,5px)", 40.), ("min(4)", 4.), ("clamp(10px, 50%, 80px)", 80.), ("clamp(10px, 20%, 80px)", 40.),
        // The lower limit wins.
        ("clamp(90px, 20%, 80px)", 90.), ("clamp(none, 5px, 3px)", 3.), ("clamp(7px, 5px, none)", 7.), ("clamp(none, 5px, none)", 5.),
        ("calc(max(1px, 2px) * 3 + min(10%, 1in))", 26.), ("max(1px + 2px, (4px - 1px) * 2)", 6.), ("MIN(1PX, 2PX)", 1.), ("abs(20% - 100px)", 60.), ("sign(-3px)", -1.),
        ("calc(2px + 3px * 4 - 6px / 2)", 11.), ("calc(10px - 3px - 2px)", 5.), ("calc(8px / 2 / 2)", 2.), ("calc(1px/* a */ + /* b */ 2px)", 3.),
        // Types cancel each other.
        ("calc(10px / 4px)", 2.5), ("calc(10px * 4px / 2px)", 20.), ("calc(1s / 1ms)", 1000.), ("calc(1turn / 1deg)", 360.), ("calc(96dpi / 1x)", 1.), ("calc(1khz / 1hz)", 1000.),
        // The end of a value closes its functions.
        ("max(1px, min(4px, 3px", 3.),
    ]);
}

#[test]
fn css_math_rounds_to_steps() {
    check(&[
        ("round(23px, 10px)", 20.), ("round(25px, 10px)", 30.), ("round(-25px, 10px)", -20.), ("round(up, 21px, 10px)", 30.), ("round(down, -21px, 10px)", -30.),
        ("round(to-zero, -29px, 10px)", -20.), ("round(to-zero, 29px, -10px)", 20.), ("round(2.5)", 3.), ("round( up , 1.2)", 2.), ("round(nearest, 20px, 10px)", 20.),
        ("mod(18px, 5px)", 3.), ("mod(-18px, 5px)", 2.), ("mod(18px, -5px)", -2.), ("rem(-18px, 5px)", -3.), ("rem(18px, -5px)", 3.),
        ("round(infinity, 5)", f64::INFINITY), ("round(5, infinity)", 0.), ("round(up, 5, infinity)", f64::INFINITY), ("round(down, -5, infinity)", f64::NEG_INFINITY),
        ("rem(5, infinity)", 5.), ("mod(5, infinity)", 5.),
        // These have no result, which counts as zero.
        ("round(5, 0)", 0.), ("mod(5, 0)", 0.), ("mod(-5, infinity)", 0.), ("rem(infinity, 5)", 0.), ("round(infinity, infinity)", 0.),
    ]);
    for (text, negative) in [("round(-2px, 5px)", true), ("round(2px, 5px)", false), ("round(up, -2, 5)", true), ("round(-2, infinity)", true), ("mod(-10, 5)", false), ("rem(-10, 5)", true), ("sign(-0)", true)] {
        let value = read(text).value(0.);
        assert!(value == 0. && value.is_sign_negative() == negative, "{value}: {text}");
    }
}

#[test]
fn css_math_has_angles_powers_and_constants() {
    let (pi, e) = (std::f64::consts::PI, std::f64::consts::E);
    check(&[
        ("sin(30deg)", 0.5), ("sin(.5turn)", 0.), ("cos(60deg)", 0.5), ("cos(100grad)", 0.), ("tan(45deg)", 1.), ("sin(pi / 6)", 0.5), ("cos(1rad)", 1f64.cos()), ("sin(-90deg)", -1.), ("sin(270deg)", -1.),
        ("tan(90deg)", f64::INFINITY), ("tan(-90deg)", f64::NEG_INFINITY), ("tan(270deg)", f64::NEG_INFINITY),
        ("asin(1)", 90.), ("acos(0)", 90.), ("atan(infinity)", 90.), ("atan2(1px, -1px)", 135.), ("atan2(-1em, 0px)", -90.),
        ("pow(2, 10)", 1024.), ("sqrt(16)", 4.), ("hypot(3px, 4px)", 5.), ("hypot(-3)", 3.), ("hypot(2, 3, 6)", 7.), ("log(e)", 1.), ("log(8, 2)", 3.), ("log(1000, 10)", 3.), ("log(81, 3)", 4.), ("exp(1)", e),
        ("calc(pi * 1px)", pi), ("calc(e)", e), ("calc(-infinity * 1px)", f64::NEG_INFINITY), ("calc(1px / 0)", f64::INFINITY), ("calc(0 / 0)", 0.), ("calc(NaN)", 0.), ("max(NaN, 3)", 0.), ("calc(1 / (0 * -1))", f64::NEG_INFINITY),
    ]);
    for (text, kind) in [("calc(1px + 5%)", Kind::LENGTH), ("atan(1)", Kind::ANGLE), ("sin(1deg)", Kind::NUMBER), ("sign(2px)", Kind::NUMBER), ("mod(9deg, 1turn)", Kind::ANGLE)] {
        assert_eq!(read(text).kind(), kind, "{text}");
    }
}

#[test]
fn css_math_refuses_what_has_no_type() {
    for text in [
        "", "calc()", "min()", "min(1px 2px)", "min(1px, 2)", "max(1px,)", "clamp(1px, 2px)", "clamp(1px, none, 2px)", "clamp(none + 1px, 2px, 3px)", "clamp((none), 2px, 3px)", "min(none, 1px)",
        "calc(1px + 2)", "calc(1px+2px)", "calc(1px +2px)", "calc(1px -2px)", "calc(1px, 2px)", "calc((1px, 2px))", "calc(2 * )", "calc(* 2)", "calc(1 2)", "calc(1px))", "calc(1px) 2", "calc(1) + calc(2)", "(1px)", "1px", "pi", "calc(-pi)",
        "round(5px)", "round(up 5, 2)", "round(sideways, 5, 2)", "round(1, 2, 3)", "mod(5)", "mod(5px, 2)", "sin(5px)", "asin(1deg)", "atan2(1, 1px)", "pow(2px, 2)", "pow(2)", "sqrt(4px)", "log(1, 2, 3)", "exp(1%)", "abs(1, 2)", "sign()",
        "calc(1foo)", "foo(1)", "calc(foo)", "calc(1px /* open", "calc(#1)", "calc(1 + -pi)",
    ] {
        assert!(parse(text, Percentages::Length).is_none(), "{text}");
    }
    assert!(["calc(5% + 1px)", "calc(5% + 1)"].iter().all(|text| parse(text, Percentages::Separate).is_none()) && parse("calc(5%)", Percentages::Invalid).is_none());
    let share = parse("min(50%, 25%)", Percentages::Separate).unwrap();
    assert_eq!((share.kind(), share.value(0.)), (Kind::PERCENT, 25.));
}

#[test]
fn css_math_keeps_percentages_until_their_size_is_known() {
    for (text, linear) in [
        ("calc(10px + 5% * 2 - 1px)", Some((9., 10.))), ("calc((4px + 8%) / 4)", Some((1., 2.))), ("calc(2 * 3%)", Some((0., 6.))), ("max(1px, 2px)", Some((2., 0.))),
        ("min(5px, 5%)", None), ("calc(10% / 1px)", Some((0., 10.))), ("calc(1px / 10%)", None), ("calc(5% + NaN * 1px)", Some((0., 0.))),
    ] {
        assert_eq!(read(text).linear(), linear, "{text}");
    }
    let value = read("min(50px, 10% + 5px)");
    assert_eq!([0., 100., 1000.].map(|size| value.value(size)), [5., 15., 50.]);
}

#[test]
fn css_math_nesting_uses_no_native_stack() {
    let depth = 200_000;
    let text = format!("calc({}1px{})", "(".repeat(depth), ")".repeat(depth));
    let nested = format!("{}1px{}", "max(0px,".repeat(depth), ")".repeat(depth));
    std::thread::Builder::new().stack_size(128 << 10).spawn(move || {
        assert_eq!(read(&text).value(0.), 1.);
        assert_eq!(read(&nested).value(0.), 1.);
    }).unwrap().join().unwrap();
    // Powers of a unit have an end too.
    assert!(parse(&format!("calc(1px{})", " * 1px".repeat(200)), Percentages::Length).is_none());
}

#[test]
fn math_names_stand_for_numbers_that_are_known_later() {
    let read = |text: &str| Calculation::parse_with_names(text, Percentages::Separate, &|_| None, &["l", "alpha"]);
    let sum = read("calc(l * 2 + Alpha / 4)").unwrap();
    assert_eq!(sum.kind(), Kind::NUMBER);
    assert_eq!([sum.value_with(0., &[3., 2.]), sum.value_with(0., &[-1., 0.]), sum.value(0.)], [6.5, -2., 0.]);
    assert_eq!(sum.linear(), None);
    // Names are numbers, and no other word becomes one.
    for text in ["calc(l + 1%)", "calc(l + x)", "calc(1l)", "calc(l l)", "l", "l(1)"] {
        assert_eq!(read(text), None, "{text}");
    }
}
