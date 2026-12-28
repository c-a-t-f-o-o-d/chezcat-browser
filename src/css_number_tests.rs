//! Numbers and comments in the values of every property that takes them.
//! https://www.w3.org/TR/css-syntax-3/#consume-number
use super::*;
use super::super::*;

/// The computed style of a box, as text.
fn style(declarations: &str) -> String {
    let doc = crate::html::parse(&format!("<html><head><style>#a{{{declarations}}}</style></head><body><p id=a>x</p></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let out = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    format!("{:?} {:?} {:?} {:?}", out.styles[node], out.computed_properties.read_opacity(node), out.computed_properties.read_transform(node), out.computed_properties.read_font_size(node))
}

/// Properties with a value in which N stands for a number.
const PROPERTIES: &[(&str, &str)] = &[
    ("width", "Npx"), ("height", "N%"), ("min-width", "Nem"), ("max-height", "Nrem"), ("margin-left", "Npt"), ("padding-top", "Npc"), ("margin", "1px Npx"),
    ("padding", "Nin 1px"), ("top", "Ncm"), ("inset", "Nmm"), ("border-top-width", "Npx"), ("border", "Npx solid red"), ("border-spacing", "Npx"),
    ("border-radius", "Npx"), ("font-size", "Npx"), ("line-height", "N"), ("line-height", "Npx"), ("letter-spacing", "Npx"), ("word-spacing", "Nem"),
    ("text-indent", "Npx"), ("tab-size", "N"), ("tab-size", "Npx"), ("flex-grow", "N"), ("flex-shrink", "N"), ("flex-basis", "Npx"), ("flex", "N 1 0px"),
    ("gap", "Npx"), ("column-gap", "N%"), ("grid-template-columns", "Npx Nfr"), ("grid-template-columns", "minmax(1px, Nfr)"), ("background-size", "Npx auto"),
    ("background-position", "Npx 3px"), ("object-position", "N% 3px"), ("background-color", "rgb(N 1 2)"), ("background-color", "rgb(N% 1% 2%)"),
    ("color", "hsl(Ndeg 50% 50%)"), ("border-color", "rgb(1 2 3 / N%)"), ("opacity", ".N"), ("opacity", "N%"), ("transform", "translate(Npx, 2px)"), ("translate", "Npx"),
    ("scroll-margin-top", "Npx"), ("scroll-padding-top", "Npx"), ("font", "Npx/N serif"), ("width", "calc(Npx + 1px)"), ("width", "calc(1px * N)"),
];

fn value(property: &str, template: &str, number: &str) -> String { format!("{property}:{};", template.replace('N', number)) }

#[test]
fn every_property_reads_all_spellings_of_a_number() {
    let none = style("");
    for &(property, template) in PROPERTIES {
        let plain = style(&value(property, template, "20"));
        assert_ne!(plain, none, "{property}:{template} has an effect");
        if template.starts_with('.') { continue; }
        for number in ["+20", "20.0", "2e1", "2E+1", "200e-1", "020", "+.2e2", "20.000000000000000000001", "/**/20"] {
            assert_eq!(style(&value(property, template, number)), plain, "{property}:{template} {number}");
        }
        // The name of a font is kept as it is written.
        if property == "font" { continue; }
        assert_eq!(style(&value(property, template, "20").to_ascii_uppercase().replace("CALC", "calc")), plain, "{property}:{template} in capitals");
    }
}

#[test]
fn no_property_takes_what_is_no_number() {
    for &(property, template) in PROPERTIES {
        let plain = style(&value(property, template, "20"));
        for number in ["7.", "7.e1", "inf", "nan", "infinity", "-inf", "+nan", "NaN", "7 ", "+ 7", "--7", "+-7", "7e", "7e+", "7e1.5", ".", "+", "-", "", "7_", "0x7", "7,", "7/**/", "+/**/7", "7.7.7", "\u{0667}", "\u{ff17}", "7\u{b}"] {
            // Some templates have a space behind the number anyway.
            if (template.ends_with('N') || template.contains("N ") || template.contains("N)")) && matches!(number, "7 " | "7/**/") || template.starts_with('.') && matches!(number, "7e1.5" | "7e") { continue; }
            // The other two numbers are enough without the first.
            if property == "flex" && number.is_empty() { continue; }
            // Only these take a number and a word, or a list.
            if template == "N" && number == "7," { continue; }
            // Inside a calculation these words are numbers.
            // https://www.w3.org/TR/css-values-4/#calc-error-constants
            if template == "calc(1px * N)" && matches!(number, "nan" | "infinity" | "NaN") { continue; }
            assert_eq!(style(&(value(property, template, "20") + &value(property, template, number))), plain, "{property}:{template} {number:?}");
        }
    }
}

#[test]
fn numbers_have_the_range_of_the_styles() {
    for (text, expected) in [
        ("1", Some((1.0, ""))), ("-0", Some((-0.0, ""))), ("+.5e1px", Some((5.0, "px"))), ("1e3em", Some((1000.0, "em"))), ("1em", Some((1.0, "em"))), ("1e-x", Some((1.0, "e-x"))),
        ("1e999", Some((f64::from(f32::MAX), ""))), ("-1e999%", Some((-f64::from(f32::MAX), "%"))), ("1e-999", Some((0.0, ""))), ("1.", None), ("inf", None), ("", None), ("+", None), ("e1", None), (" 1", None),
    ] {
        assert_eq!(number(text), expected, "{text}");
        assert_eq!(whole_number(text), expected.filter(|(_, rest)| rest.is_empty()).map(|(value, _)| value), "{text}");
    }
    // Large numbers are cut and not refused. Transforms do not have them yet.
    for &(property, template) in PROPERTIES {
        if matches!(property, "transform" | "translate") || template.starts_with('.') { continue; }
        let before = style(&value(property, template, "20"));
        for large in ["1e999", "1e39", "9999999999999999999999999999999999999999999"] {
            let large = value(property, template, large);
            let alone = style(&large);
            assert_ne!(alone, before, "{large}");
            assert_eq!(style(&(value(property, template, "20") + &large)), alone, "{large}");
        }
    }
    // An angle is cut to a whole turn.
    for unit in ["deg", "grad", "rad", "turn"] { assert_eq!(style(&format!("color:hsl(1e999{unit} 50% 50%)")), style("color:hsl(0 50% 50%)"), "{unit}"); }
    assert_eq!(style("color:hsl(1e999 50% 50%)"), style("color:hsl(0 50% 50%)"));
    assert_eq!(style("width:calc(1px + 1e999px)"), style("width:10000px"));
}

#[test]
fn comments_are_no_white_space_around_the_signs_of_a_calculation() {
    for (text, expected) in [
        ("a/**/b", "a b"), ("a/*x*//*y*/b", "a b"), ("1/**/px", "1 px"), ("calc(16px / 2)/**/12px", "calc(16px / 2) 12px"), ("a/**/(b)", "a (b)"), ("#ff/**/f", "#ff f"), ("url(a/**/b)", "url(a/**/b)"),
        ("-/**/1px", "- 1px"), ("+/**/n", "+n"), ("+ /**/n", "+  n"), ("n/**/+/**/1", "n + 1"), ("'/*'/**/'*/'", "'/*' '*/'"), ("a/**", "a "),
        ("calc(1px/**/+/**/2px)", "calc(1px+ 2px)"), ("calc(1px +/**/2px)", "calc(1px +2px)"), ("calc(1px/**/+ 2px)", "calc(1px+ 2px)"), ("calc(1px /**/+/**/ 2px)", "calc(1px  + 2px)"),
        ("calc(1px /**/-/**/2px)", "calc(1px  -2px)"), ("calc((1px) -/**/2px)", "calc((1px) -2px)"), ("calc( +/**/2px)", "calc( + 2px)"), ("calc(1px * -/**/2)", "calc(1px * - 2)"), ("f(1px -/**/2px)", "f(1px - 2px)"),
        ("MAX(1px, (2px +/**/3px))", "MAX(1px, (2px +3px))"), ("f(calc(1px) -/**/2px)", "f(calc(1px) - 2px)"), ("calc(1px/**/*/**/2)", "calc(1px * 2)"), ("calc(1px -/**/calc(2px))", "calc(1px -calc(2px))"),
    ] {
        assert_eq!(without_comments(text), expected, "{text}");
    }
    let wide = |value: &str| style(&format!("width:40px;width:{value}"));
    for value in ["calc(8px/**/+/**/8px)", "calc(8px +/**/8px)", "calc(8px/**/+ 8px)", "calc(8px+/**/ 8px)", "calc(8px -/**/8px)", "calc(+/**/8px)", "calc((8px) +/**/8px)", "1/**/6px", "16/**/px", "calc/**/(16px)"] {
        assert_eq!(wide(value), wide("40px"), "{value}");
    }
    for value in ["calc(8px /**/+/**/ 8px)", "calc(8px + /**/8px)", "calc(/**/8px/**/*/**/2/**/)", "calc(32px/**///**/2)", "/**/16px/**/"] {
        assert_eq!(wide(value), wide("16px"), "{value}");
    }
}
