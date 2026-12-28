use super::super::*;
use super::SizeKeyword::*;

fn style(css: &str) -> Style {
    let doc = crate::html::parse(&format!("<style>div{{width:3px;min-height:4px;max-width:5px;max-height:6px}}{css}</style><section id=around><div id=target></div></section>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("target")).unwrap();
    compute(&doc, &HashMap::new())[node].clone()
}

#[test]
fn every_size_takes_the_words() {
    for (text, word) in [("min-content", MinContent), ("max-content", MaxContent), ("fit-content", FitContent), ("stretch", Stretch), ("Fit-CONTENT", FitContent)] {
        let word = Length::Keyword(word);
        let used = style(&format!("#target{{width:{text};height:{text};min-width:{text};min-height:{text};max-width:{text};max-height:{text};flex-basis:{text}}}"));
        for size in [&used.width, &used.height, &used.min_width, &used.min_height, &used.flex_basis] { assert_eq!(*size, word, "{text}"); }
        for size in [&used.max_width, &used.max_height] { assert_eq!(size.as_ref(), Some(&word), "{text}"); }
        for name in ["width", "height", "min-width", "min-height", "max-width", "max-height", "flex-basis"] {
            assert!(supports::declaration(name, text), "{name}: {text}");
        }
        // The shorthand and custom properties carry them too.
        assert_eq!(style(&format!("#target{{flex:1 0 {text}}}")).flex_basis, word);
        assert_eq!(style(&format!("#target{{--size:{text};width:var(--size);max-width:var(--size)}}")).width, word);
        assert_eq!(style(&format!("#around{{width:{text}}}#target{{width:inherit}}")).width, word);
        assert_eq!(style(&format!("#target{{width:{text};width:initial}}")).width, Length::Auto);
    }
}

#[test]
fn other_values_and_properties_refuse_the_words() {
    for text in ["min-content max-content", "fit-content(20px)", "fit-content()", "content-fit", "min-contents", "stretch 2px", "-1px"] {
        for name in ["width", "min-height", "max-width", "flex-basis"] { assert!(!supports::declaration(name, text), "{name}: {text}"); }
        assert_eq!(style(&format!("#target{{width:{text};max-width:{text}}}")).width, Length::Px(3.0), "{text}");
    }
    for (name, text) in [("max-width", "auto"), ("width", "none"), ("margin-left", "min-content"), ("padding", "fit-content"), ("left", "stretch"),
        ("column-gap", "min-content"), ("row-gap", "stretch"), ("gap", "fit-content"), ("text-indent", "max-content"), ("font-size", "min-content"),
        ("grid-template-columns", "stretch"), ("grid-template-columns", "fit-content"), ("border-spacing", "min-content")] {
        assert!(!supports::declaration(name, text), "{name}: {text}");
    }
    assert!(supports::declaration("grid-template-columns", "min-content max-content"));
    assert_eq!(drawing_size("min-content"), None);
}
