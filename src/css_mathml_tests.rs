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
        assert!((of(source).font_size - size).abs() < 0.01, "{source} {}", of(source).font_size);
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
    assert_eq!(of("<math><mrow><mi id=t>x</mi></mrow></math>").display, Display::Inline);
}

#[test]
fn mathml_letters_and_shifts_have_their_defaults() {
    assert!(of("<math><mi id=t>x</mi></math>").math.auto);
    assert!(!of("<math><mn id=t>x</mn></math>").math.auto);
    assert!(!of("<math><mi mathvariant=normal id=t>x</mi></math>").math.auto);
    assert!(!of("<style>mi{text-transform:none}</style><math><mi id=t>x</mi></math>").math.auto);
    assert!(of("<style>mn{--a:math-auto;text-transform:var(--a)}</style><math><mn id=t>x</mn></math>").math.auto);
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
