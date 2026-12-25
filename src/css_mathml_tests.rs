//! Computed defaults of MathML elements.
use super::*;

fn styles(source: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{font-size:100px}}</style><body>{source}"));
    let styles = compute(&doc, &HashMap::new());
    (doc, styles)
}
fn of(source: &str) -> Style {
    let (doc, styles) = styles(source);
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    styles[node].clone()
}

#[test]
fn mathml_sizes_follow_the_script_level() {
    for (source, size) in [
        ("<math><mi id=t>x</mi></math>", 100.0),
        ("<math><msup><mi id=t>x</mi><mn>2</mn></msup></math>", 100.0),
        ("<math><msup><mi>x</mi><mn id=t>2</mn></msup></math>", 71.0),
        ("<math><msup><mi>x</mi><msup><mi>y</mi><mn id=t>2</mn></msup></msup></math>", 50.41),
        ("<math><mroot><mi>x</mi><mn id=t>3</mn></mroot></math>", 50.41),
        ("<math><mfrac><mn id=t>1</mn><mn>2</mn></mfrac></math>", 71.0),
        ("<math display=block><mfrac><mn id=t>1</mn><mn>2</mn></mfrac></math>", 100.0),
        ("<math displaystyle=true><mfrac><mn id=t>1</mn><mn>2</mn></mfrac></math>", 100.0),
        ("<math><mover accent=true><mi>x</mi><mo id=t>^</mo></mover></math>", 100.0),
        ("<math><mover><mi>x</mi><mo id=t>^</mo></mover></math>", 71.0),
        ("<math><munderover accentunder=true><mi>x</mi><mo>_</mo><mo id=t>^</mo></munderover></math>", 71.0),
        ("<math><mstyle scriptlevel=+2><mi id=t>x</mi></mstyle></math>", 50.41),
        ("<math><mfrac><mstyle scriptlevel=0><mi id=t>x</mi></mstyle><mn>1</mn></mfrac></math>", 100.0),
        ("<math><mi id=t mathsize=50%>x</mi></math>", 50.0),
        ("<math><mfrac><mn style='font-size:30px' id=t>1</mn><mn>2</mn></mfrac></math>", 30.0),
        ("<style>msup>*{math-depth:0}</style><math><msup><mi>x</mi><mn id=t>2</mn></msup></math>", 100.0),
        ("<style>#t{math-depth:add(2)}</style><math><mi id=t>x</mi></math>", 50.41),
        ("<style>math{math-style:normal}</style><math><mfrac><mn id=t>1</mn><mn>2</mn></mfrac></math>", 100.0),
        ("<style>math{font-size:2em}</style><math><mi id=t>x</mi></math>", 200.0),
    ] {
        // A page font without its own script sizes takes the usual ones.
        let source = format!("<style>math{{font-family:Test}}</style>{source}");
        assert!((of(&source).font_size - size).abs() < 0.01, "{source} {}", of(&source).font_size);
    }
}

#[test]
fn mathml_defaults_reset_text_and_keep_page_rules() {
    let math = of("<div style='font:italic bold 20px Arial;letter-spacing:3px;direction:rtl;line-height:3;color:#123456'><math id=t></math></div>");
    assert_eq!((math.font_families, math.font_weight, math.italic, math.font_size), (vec!["math".to_string()], 400, false, 20.0));
    assert_eq!((math.letter_spacing, math.spacing_rtl, math.color), (Length::Px(0.0), false, 0x123456));
    assert!(matches!(math.line_height, LineHeight::Normal));
    assert_eq!((math.display, of("<math id=t display=BLOCK></math>").display), (Display::Inline, Display::Block));
    assert_eq!(of("<style>math{font-family:Test}</style><math id=t></math>").font_families, ["Test"]);
    assert!(of("<math dir=rtl><mi id=t>x</mi></math>").spacing_rtl);
    assert!(!of("<math><mphantom id=t></mphantom></math>").visible);
    assert_eq!(of("<math><mi id=t mathcolor=#abcdef mathbackground=red>x</mi></math>").color, 0xabcdef);
    assert_eq!(of("<math><mi id=t mathcolor=#abcdef style='color:blue'>x</mi></math>").color, 0xff);
    for hidden in ["<semantics><mi>x</mi><annotation id=t>x</annotation></semantics>", "<maction><mi>x</mi><mi id=t>y</mi></maction>"] {
        assert_eq!(of(&format!("<math>{hidden}</math>")).display, Display::None);
    }
    assert_eq!(of("<math><mrow><mi id=t>x</mi></mrow></math>").display_alias, Some("block math"));
}

#[test]
fn mathml_letters_and_shifts_have_their_defaults() {
    assert!(of("<math><mi id=t>x</mi></math>").math.auto);
    assert!(!of("<math><mn id=t>x</mn></math>").math.auto);
    assert!(!of("<math><mi mathvariant=normal id=t>x</mi></math>").math.auto);
    assert!(!of("<style>mi{text-transform:none}</style><math><mi id=t>x</mi></math>").math.auto);
    assert!(of("<style>mn{--a:math-auto;text-transform:var(--a)}</style><math><mn id=t>x</mn></math>").math.auto);
    // The properties apply to and inherit through every element.
    assert!(of("<style>p{text-transform:math-auto}</style><p><b id=t>x</b></p>").math.auto);
    assert!(!of("<style>p{text-transform:math-auto}b{text-transform:none}</style><p><b id=t>x</b></p>").math.auto);
    let deep = of("<style>p{math-depth:2;math-style:compact}</style><p><b id=t>x</b></p>");
    assert_eq!((deep.math.depth, deep.math.compact, deep.font_size), (2, true, 100.0), "only MathML text shrinks by itself");
    let cramped = |source: &str| of(&format!("<math>{source}</math>")).math.cramped;
    assert!(cramped("<msqrt><mi id=t>x</mi></msqrt>"));
    assert!(cramped("<mfrac><mi>x</mi><mi id=t>x</mi></mfrac>") && !cramped("<mfrac><mi id=t>x</mi><mi>x</mi></mfrac>"));
    assert!(cramped("<msubsup><mi>x</mi><mi id=t>x</mi><mi>x</mi></msubsup>") && !cramped("<msubsup><mi>x</mi><mi>x</mi><mi id=t>x</mi></msubsup>"));
    let pairs = |at: usize| {
        let children: String = (0..5).map(|index| if index == 3 { "<mprescripts/>".to_string() } else { format!("<mi {}>x</mi>", if index == at { "id=t" } else { "" }) }).collect();
        cramped(&format!("<mmultiscripts>{children}<mi {}>x</mi></mmultiscripts>", if at == 5 { "id=t" } else { "" }))
    };
    assert_eq!([1, 2, 4, 5].map(pairs), [true, false, true, false]);
    assert!(!of("<style>#t{math-shift:normal}</style><math><msqrt><mi id=t>x</mi></msqrt></math>").math.cramped);
}

#[test]
fn mathml_script_sizes_come_from_the_math_font() {
    let scale = |from, to| script_scale(from, to, || Some([0.73, 0.6]));
    for (from, to, expected) in [(0, 0, 1.0), (0, 1, 0.73), (0, 2, 0.6), (-3, 2, 0.6 * 0.71f32.powi(3)), (0, 4, 0.6 * 0.71 * 0.71), (1, 2, 0.6 / 0.73),
        (1, 3, 0.6 / 0.73 * 0.71), (-1, 1, 0.73 * 0.71), (2, 3, 0.71), (-2, 0, 0.71 * 0.71), (1, 0, 1.0 / 0.73), (2, 0, 1.0 / 0.6), (3, 2, 1.0 / 0.71)] {
        assert!((scale(from, to) - expected).abs() < 1e-5, "{from} {to} {}", scale(from, to));
    }
    assert!((script_scale(0, 2, || None) - 0.5041).abs() < 1e-5);
    // The default family of formulas is the system font, a page font is not.
    let first = crate::mathml::script_scales(&["math".into()]).map_or(71.0, |scales| scales[0] * 100.0);
    let page = "<!doctype html><style>body{font-size:100px}#b{font-family:Other}</style><body><math><msup><mi>x</mi><mn>2</mn></msup></math><math id=b><msup><mi>x</mi><mn>2</mn></msup></math>";
    let doc = crate::html::parse(page);
    let styles = compute(&doc, &HashMap::new());
    let sizes: Vec<f32> = (0..doc.nodes.len()).filter(|&node| crate::mathml::element(&doc, node) == Some("mn")).map(|node| styles[node].font_size).collect();
    assert!((sizes[0] - first).abs() < 0.01 && (sizes[1] - 71.0).abs() < 0.01, "{sizes:?} {first}");
}

#[test]
fn mathml_display_values_come_from_the_standard_and_from_rules() {
    let doc = crate::html::parse("<!doctype html><style>#b{display:math block}#i{display:Inline  Math}#f{display:flex}#x{display:block inline math}</style>\
        <math id=m><mrow id=r><mtable id=t><mtr id=l><mtd id=c><mi id=f>x</mi></mtd></mtr></mtable></mrow><mi id=x>x</mi><semantics><mi>x</mi><annotation id=a>x</annotation></semantics></math>\
        <math id=d display=block></math><math id=b></math><math id=i display=block></math>");
    let styles = compute(&doc, &HashMap::new());
    let display = |id: &str| computed_style::style_display(&styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()]);
    let found = ["m", "r", "t", "l", "c", "f", "x", "a", "d", "b", "i"].map(display);
    assert_eq!(found, ["inline math", "block math", "inline-table", "table-row", "table-cell", "flex", "block math", "none", "block math", "block math", "inline math"]);
}
