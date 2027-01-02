use super::*;

/// The marker of a list item with this number and `list-style-type: x`.
fn marker(sheet: &str, value: i32) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><style>ol{{list-style-type:x}}</style><style>{sheet}</style><ol start='{value}'><li id=a>a</li></ol>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let page = &output.computed_properties;
    page.counter_styles().marker(&output.styles[node].list_style, page.ordinal(node)).unwrap()
}
fn markers(sheet: &str, values: &[(i32, &str)]) { for (value, wanted) in values { assert_eq!(marker(sheet, *value), *wanted, "{sheet} {value}"); } }

#[test]
fn every_system_writes_its_numbers() {
    markers("@counter-style x{system:cyclic;symbols:'\u{2023}' b;suffix:' '}", &[(1, "\u{2023} "), (2, "b "), (3, "\u{2023} "), (0, "b "), (-1, "\u{2023} ")]);
    markers("@counter-style x{system:fixed;symbols:'\u{2460}' '\u{2461}';suffix:' '}", &[(0, "0 "), (1, "\u{2460} "), (2, "\u{2461} "), (3, "3 ")]);
    markers("@counter-style x{system:fixed -1;symbols:a b c}", &[(-2, "-2. "), (-1, "a. "), (1, "c. "), (2, "2. ")]);
    markers("@counter-style x{symbols:'*' '+'}", &[(0, "0. "), (1, "*. "), (4, "++. "), (5, "***. ")]);
    markers("@counter-style x{system:symbolic;range:infinite infinite;symbols:'*'}", &[(-2, "-**. ")]);
    markers("@counter-style x{system:alphabetic;symbols:a b c}", &[(3, "c. "), (4, "aa. "), (13, "aaa. ")]);
    markers("@counter-style x{system:numeric;symbols:'0' '1' '2'}", &[(0, "0. "), (5, "12. "), (-5, "-12. "), (i32::MIN + 1, "-12112122212110202101. ")]);
    markers("@counter-style x{system:additive;additive-symbols:V 5,IV 4, 1 I}", &[(9, "VIV. "), (3, "III. "), (0, "0. ")]);
    markers("@counter-style x{system:additive;additive-symbols:5 v,0 n}", &[(0, "n. "), (10, "vv. "), (6, "6. "), (-5, "-5. ")]);
}

#[test]
fn the_other_descriptors_change_what_a_style_writes() {
    let own = |text: &str| format!("@counter-style x{{system:numeric;symbols:'0' '1' '2' '3' '4' '5' '6' '7' '8' '9';{text}}}");
    markers(&own("negative:'(' ')'"), &[(-2, "(2). "), (2, "2. ")]);
    markers(&own("prefix:'\u{a7}';suffix:')'"), &[(2, "\u{a7}2)")]);
    markers(&own("prefix:a\\62;suffix:''"), &[(2, "ab2")]);
    markers(&own("pad:3 '0'"), &[(1, "001. "), (-1, "-01. "), (1234, "1234. ")]);
    markers(&own("pad:'e\u{301}' 4;negative:'(' ')'"), &[(1, "e\u{301}e\u{301}e\u{301}1. "), (-1, "(e\u{301}1). ")]);
    markers(&own("pad:100000 '0'"), &[(1, "1. ")]);
    markers(&own("range:2 4,7 infinite;fallback:upper-roman;suffix:')'"), &[(1, "I)"), (2, "2)"), (5, "V)"), (7, "7)"), (i32::MAX, "2147483647)")]);
    markers(&own("range:infinite -1;fallback:lower-alpha"), &[(-3, "-3. "), (3, "c. ")]);
    markers(&own("range:1 2;range:AUTO"), &[(3, "3. ")]);
    // A wrong value leaves the one before it.
    for wrong in ["4 3", "1", "1 2 3", "a 2", "1.5 2", "1 2,", ""] { markers(&own(&format!("range:3 3;range:{wrong};fallback:upper-roman")), &[(2, "II. "), (3, "3. ")]); }
    for wrong in ["-1 '0'", "'0'", "2", "2 '0' '0'", "1.5 '0'"] { markers(&own(&format!("pad:2 x;pad:{wrong}")), &[(1, "x1. ")]); }
    for wrong in ["1", "'a' 'b' 'c'", "url(a.png)", "inherit", "a, b"] { markers(&own(&format!("negative:n;negative:{wrong}")), &[(-1, "n1. ")]); }
    for wrong in ["1", "a b", "", "url(a.png)", "'!' !important"] { markers(&own(&format!("suffix:')';suffix:{wrong}")), &[(1, "1)")]); }
}

#[test]
fn a_fallback_may_have_its_own_and_a_circle_ends_in_plain_numbers() {
    let sheet = "@counter-style x{system:fixed;symbols:a;fallback:y;suffix:')'}@counter-style y{system:fixed 2;symbols:b;fallback:z}@counter-style z{system:fixed 3;symbols:c;fallback:x}";
    markers(sheet, &[(1, "a)"), (2, "b)"), (3, "c)"), (4, "4)")]);
    markers("@counter-style x{system:fixed;symbols:a;fallback:x}", &[(2, "2. ")]);
    markers("@counter-style x{system:fixed;symbols:a;fallback:unknown}", &[(2, "2. ")]);
}

#[test]
fn a_style_can_extend_another_one() {
    markers("@counter-style x{system:extends decimal;suffix:') '}", &[(3, "3) ")]);
    markers("@counter-style x{system:extends Upper-Roman;prefix:'<';range:1 3}", &[(3, "<III. "), (4, "<4. ")]);
    markers("@counter-style x{system:extends y;suffix:'!'}@counter-style y{system:extends z;prefix:'y'}@counter-style z{symbols:z;suffix:'z'}", &[(2, "yzz!")]);
    markers("@counter-style x{system:extends trad-chinese-informal;suffix:''}", &[(-12, "\u{8ca0}\u{5341}\u{4e8c}")]);
    // An unknown style and the styles of a circle stand for plain numbers.
    markers("@counter-style x{system:extends unknown;suffix:'!'}", &[(3, "3!")]);
    markers("@counter-style x{system:extends x;suffix:'!'}", &[(3, "3!")]);
    markers("@counter-style x{system:extends y;suffix:'!'}@counter-style y{system:extends z;prefix:'y'}@counter-style z{system:extends y;prefix:'z'}", &[(3, "y3!")]);
    // Such a style has no symbols of its own.
    markers("@counter-style x{system:extends decimal;symbols:a b}", &[(2, "2. ")]);
    markers("@counter-style x{symbols:a}@counter-style x{system:extends decimal;additive-symbols:1 a}", &[(2, "aa. ")]);
}

#[test]
fn a_rule_that_defines_nothing_leaves_the_one_before_it() {
    for rule in ["x{}", "x{system:cyclic}", "x{system:numeric;symbols:b}", "x{system:alphabetic;symbols:b}", "x{system:additive;symbols:b}", "x{system:additive;additive-symbols:1 b,2 c}", "x{system:additive;additive-symbols:1 b,1 c}",
        "x{symbols:b,c}", "x{symbols:b url(a.png)}", "x{symbols:b initial}", "x{symbols:b !important}", "x y{symbols:b}", "{symbols:b}", "'x'{symbols:b}", "X{symbols:b}", "none{symbols:b}", "initial{symbols:b}"] {
        markers(&format!("@counter-style x{{symbols:a}}@counter-style {rule}"), &[(1, "a. ")]);
    }
    markers("@counter-style x{symbols:a}@COUNTER-STYLE/**/x/**/{SYMBOLS:b;system:nonsense}", &[(1, "b. ")]);
    markers("@counter-style x{symbols:b;speak-as:bullets;other:1}", &[(1, "b. ")]);
    let long: String = (0..5_000).map(|at| format!("'s{at}' ")).collect();
    markers(&format!("@counter-style x{{system:fixed;symbols:{long}}}"), &[(5_000, "s4999. ")]);
}

#[test]
fn rules_are_part_of_the_cascade() {
    markers("@counter-style x{symbols:a}@counter-style x{symbols:b}", &[(1, "b. ")]);
    markers("@media print{@counter-style x{symbols:a}}", &[(1, "1. ")]);
    markers("@media all{@supports (color:red){@counter-style x{symbols:a}}}", &[(1, "a. ")]);
    markers("@counter-style x{symbols:a}@layer one{@counter-style x{symbols:b}}", &[(1, "a. ")]);
    markers("@layer one,two;@layer two{@counter-style x{symbols:b}}@layer one{@counter-style x{symbols:a}}", &[(1, "b. ")]);
}

#[test]
fn predefined_names_can_be_defined_again_but_for_six() {
    let named = |name: &str, rule: &str| marker(&format!("ol{{list-style-type:{name}}}@counter-style {rule}{{system:cyclic;symbols:z}}"), 1);
    assert_eq!(named("lower-roman", "LOWER-Roman"), "z. ");
    assert_eq!(named("cjk-decimal", "cjk-decimal"), "z. ");
    for (name, wanted) in [("decimal", "1. "), ("disc", "\u{2022} "), ("square", "\u{25aa} "), ("circle", "\u{25e6} "), ("disclosure-open", "\u{25be} "), ("disclosure-closed", "\u{25b8} ")] { assert_eq!(named(name, name), wanted); }
    assert_eq!(named("Own", "Own"), "z. ");
    assert_eq!(named("own", "Own"), "1. ", "names of the page have a case");
}

/// One style can have many symbols and many styles can extend each other.
#[test]
fn long_ways_of_styles_end() {
    let sheet: String = (0..3_000).map(|at| format!("@counter-style s{at}{{system:extends s{};fallback:s{}}}", at + 1, at + 1)).collect();
    markers(&format!("{sheet}@counter-style s3000{{system:fixed;symbols:end;suffix:'!'}}@counter-style x{{system:extends s0}}"), &[(1, "end!"), (2, "2!")]);
}
