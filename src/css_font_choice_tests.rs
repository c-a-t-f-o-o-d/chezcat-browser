use super::*;
use crate::html::parse;

/// The value for the element with this name as its id.
fn at(source: &str, id: &str) -> Style {
    let doc = parse(source);
    let index = (0..doc.nodes.len()).find(|&index| doc.attr(index, "id") == Some(id)).unwrap();
    compute(&doc, &HashMap::new())[index].clone()
}

fn one(style: &str) -> Wanted { at(&format!("<p id=a style='{style}'>A</p>"), "a").wanted_font() }

fn usual() -> Wanted { Wanted::new(400, false) }

#[test]
fn widths_are_names_or_percentages() {
    for (value, expected) in [
        ("normal", Some(1000)), ("ultra-condensed", Some(500)), ("extra-condensed", Some(625)), ("Condensed", Some(750)), ("semi-condensed", Some(875)),
        ("semi-expanded", Some(1125)), ("expanded", Some(1250)), ("extra-expanded", Some(1500)), ("ultra-expanded", Some(2000)),
        ("0%", Some(0)), ("62.5%", Some(625)), ("+110%", Some(1100)), ("1e2%", Some(1000)), ("99999%", Some(u16::MAX)), ("calc(50% + 10%)", Some(600)), ("calc(10% - 20%)", Some(0)),
        ("-1%", None), ("100", None), ("100px", None), ("100 %", None), ("", None), ("wide", None), ("calc(1px)", None), ("calc(1)", None),
    ] {
        assert_eq!(width(value), expected, "{value}");
        for name in ["font-width", "font-stretch"] {
            assert_eq!(one(&format!("{name}:{value}")).width, expected.unwrap_or(1000), "{name}: {value}");
        }
    }
}

#[test]
fn oblique_text_can_have_an_angle() {
    for (value, expected) in [
        ("normal", Some(Slant::UPRIGHT)), ("italic", Some(Slant::Italic)), ("OBLIQUE", Some(Slant::Oblique(140))), ("oblique 20deg", Some(Slant::Oblique(200))),
        ("oblique  -12.34deg", Some(Slant::Oblique(-123))), ("oblique 0deg", Some(Slant::UPRIGHT)), ("oblique 100grad", Some(Slant::Oblique(900))), ("oblique .1turn", Some(Slant::Oblique(360))),
        ("oblique 0.5rad", Some(Slant::Oblique(286))), ("oblique calc(10deg + 5deg)", Some(Slant::Oblique(150))), ("oblique calc(200deg)", Some(Slant::Oblique(900))),
        ("oblique 90.1deg", None), ("oblique 20", None), ("oblique 0", None), ("oblique 20deg 30deg", None), ("italic 20deg", None), ("normal italic", None), ("20deg", None), ("oblique 5px", None),
    ] {
        assert_eq!(slant(value), expected, "{value}");
        let style = at(&format!("<p id=a style='font-style:italic;font-style:{value}'>A</p>"), "a");
        assert_eq!(style.wanted_font().slant, expected.unwrap_or(Slant::Italic), "{value}");
        assert_eq!(style.italic, expected != Some(Slant::UPRIGHT), "{value}");
    }
}

#[test]
fn synthesis_names_the_faces_that_can_be_made() {
    let made = |weight, style| Some(Synthesis { weight, style: if style { SlantSynthesis::Auto } else { SlantSynthesis::None } });
    for (value, expected) in [
        ("none", made(false, false)), ("weight", made(true, false)), ("style", made(false, true)), ("style weight", made(true, true)), ("small-caps", made(false, false)),
        ("position weight small-caps style", made(true, true)), ("weight weight", None), ("weight none", None), ("auto", None), ("", None),
    ] {
        assert_eq!(synthesis(value), expected, "{value}");
        assert_eq!(one(&format!("font-synthesis:{value}")).synthesis, expected.unwrap_or_default(), "{value}");
    }
    let found = one("font-synthesis:none;font-synthesis-weight:auto;font-synthesis-style:oblique-only;font-synthesis-weight:maybe;font-synthesis-style:weight").synthesis;
    assert_eq!(found, Synthesis { weight: true, style: SlantSynthesis::ObliqueOnly });
    assert_eq!(one("font-synthesis-weight:none;font-synthesis-style:none;font-synthesis-style:auto").synthesis, Synthesis { weight: false, style: SlantSynthesis::Auto });
}

#[test]
fn the_shorthand_sets_width_and_angle_and_resets_them() {
    for (value, expected) in [
        ("oblique 20deg 700 condensed 20px serif", Some((700, 750, Slant::Oblique(200)))), ("expanded oblique 20px serif", Some((400, 1250, Slant::Oblique(140)))),
        ("oblique calc(5deg + 5deg) 20px/2 serif", Some((400, 1000, Slant::Oblique(100)))), ("italic 20px serif", Some((400, 1000, Slant::Italic))), ("20px serif", Some((400, 1000, Slant::UPRIGHT))),
        ("oblique -10deg 20px serif", Some((400, 1000, Slant::Oblique(-100)))),
        ("condensed condensed 20px serif", None), ("oblique 95deg 20px serif", None), ("75% serif", Some((400, 1000, Slant::UPRIGHT))), ("condensed 75% serif", Some((400, 750, Slant::UPRIGHT))), ("oblique italic 20px serif", None),
    ] {
        let found = one(&format!("font-width:150%;font-style:oblique 30deg;font-synthesis:none;font:{value}"));
        assert_eq!((found.weight, found.width, found.slant), expected.unwrap_or((400, 1500, Slant::Oblique(300))), "{value}");
        // The shorthand has no word for the synthesis and leaves it alone.
        assert!(!found.synthesis.weight, "{value}");
    }
    assert_eq!(one("font:condensed 20px serif;font-stretch:expanded").width, 1250);
    assert_eq!(one("font-stretch:expanded !important;font:condensed 20px serif").width, 1250);
}

#[test]
fn values_inherit_and_follow_the_words_of_all_properties() {
    let page = |own: &str| at(&format!("<style>#p{{font-width:75%;font-style:oblique 20deg;font-synthesis:weight}}</style><div id=p><p id=a style='{own}'>A</p></div>"), "a").wanted_font();
    let parent = Wanted { width: 750, slant: Slant::Oblique(200), synthesis: Synthesis { weight: true, style: SlantSynthesis::None }, ..usual() };
    for own in ["", "font-width:inherit", "font-width:unset;font-style:unset;font-synthesis:unset", "font-width:50%;font-width:inherit", "font-style:italic;font-style:inherit",
        "font:inherit", "font-stretch:var(--none)", "font-synthesis:none;font-synthesis:var(--none)", "--w:wide;font-width:var(--w)", "font-synthesis-weight:none;font-synthesis-weight:inherit"] {
        assert_eq!(page(own), parent, "{own}");
    }
    assert_eq!(page("font-width:initial;font-style:initial;font-synthesis:initial"), usual());
    assert_eq!(page("font:initial"), Wanted { synthesis: parent.synthesis, ..usual() });
    assert_eq!(page("font:20px serif"), Wanted { synthesis: parent.synthesis, ..usual() });
    assert_eq!(page("--w:62.5%;--a:10deg;font-width:var(--w);font-style:oblique var(--a)"), Wanted { width: 625, slant: Slant::Oblique(100), ..parent });
    assert_eq!(page("--f:condensed 20px serif;font:var(--f)"), Wanted { width: 750, synthesis: parent.synthesis, ..usual() });
}

#[test]
fn elements_with_a_slant_of_their_own_drop_the_inherited_angle() {
    let page = |inner: &str| at(&format!("<div style='font-style:oblique 30deg'>{inner}</div>"), "a").wanted_font().slant;
    assert_eq!(page("<b id=a>A</b>"), Slant::Oblique(300));
    assert_eq!(page("<i id=a>A</i>"), Slant::Italic);
    assert_eq!(page("<em id=a>A</em>"), Slant::Italic);
    assert_eq!(page("<i id=a style='font-style:inherit'>A</i>"), Slant::Oblique(300));
    let doc = parse("<div style='font-style:oblique 30deg'><math style='font-style:italic'></math><math></math></div>");
    let styles = compute(&doc, &HashMap::new());
    let math: Vec<Slant> = (0..doc.nodes.len()).filter(|&index| matches!(&doc.nodes[index].kind, NodeKind::Element { tag, .. } if tag == "math")).map(|index| styles[index].wanted_font().slant).collect();
    assert_eq!(math, [Slant::Italic, Slant::UPRIGHT]);
}

#[test]
fn font_faces_have_ranges_of_widths_and_angles() {
    let face = |text: &str| font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);{text}}}")).remove(0);
    let upright = Slants::Oblique(0, 0);
    for (text, expected) in [
        ("", Some(((1000, 1000), upright))), ("font-stretch:75% 125%", Some(((750, 1250), upright))), ("font-width:expanded condensed", Some(((750, 1250), upright))), ("font-stretch:auto", Some(((1000, 1000), upright))),
        ("font-stretch:62.5%", Some(((625, 625), upright))), ("font-style:oblique", Some(((1000, 1000), Slants::Oblique(140, 140)))), ("font-style:oblique 0deg 10deg", Some(((1000, 1000), Slants::Oblique(0, 100)))),
        ("font-style:oblique 10deg -5deg", Some(((1000, 1000), Slants::Oblique(-50, 100)))), ("font-style:italic", Some(((1000, 1000), Slants::Italic))), ("font-style:auto", Some(((1000, 1000), upright))), ("font-style:normal", Some(((1000, 1000), upright))),
        ("font-stretch:75% 100% 125%", None), ("font-stretch:-5%", None), ("font-stretch:auto 100%", None), ("font-stretch:inherit", None), ("font-style:oblique 1deg 2deg 3deg", None), ("font-style:italic 5deg", None), ("font-style:oblique 91deg", None), ("font-style:inherit", None),
    ] {
        let face = face(text);
        // Another value is passed over.
        assert_eq!((face.widths, face.slants), expected.unwrap_or(((1000, 1000), upright)), "{text}");
    }
    let all = face("font-weight:100 900;font-stretch:75% 100%;font-style:oblique 0deg 12deg");
    assert_eq!(all.extent(), Extent { weights: (100, 900), widths: (750, 1000), slants: Slants::Oblique(0, 120) });
    assert_eq!((all.wanted(), face("font-style:italic;font-weight:700").wanted()), (Wanted::new(400, false), Wanted::new(700, true)));
}

#[test]
fn font_faces_have_measures_of_their_own() {
    let measures = |text: &str| {
        let face = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);{text}}}")).remove(0);
        assert!(face.error.is_none(), "{text}");
        (face.measures.size, face.measures.lines)
    };
    let usual = (100.0, [None; 3]);
    for (text, expected) in [
        ("", usual), ("size-adjust:125%", (125.0, usual.1)), ("size-adjust:0%", (0.0, usual.1)), ("SIZE-ADJUST: +6.25e1% ", (62.5, usual.1)), ("size-adjust:/**/90%/**/", (90.0, usual.1)),
        ("size-adjust:calc(50% + 2 * 10%)", (70.0, usual.1)), ("size-adjust:calc(10% - 20%)", (0.0, usual.1)),
        ("ascent-override:80%", (100.0, [Some(80.0), None, None])), ("descent-override:0%", (100.0, [None, Some(0.0), None])), ("line-gap-override:12.5%", (100.0, [None, None, Some(12.5)])),
        ("ascent-override:80%;ascent-override:Normal", usual),
        // Values that are not valid leave the ones before them.
        ("size-adjust:90%;size-adjust:-1%", (90.0, usual.1)), ("size-adjust:90%;size-adjust:1", (90.0, usual.1)), ("size-adjust:90%;size-adjust:normal", (90.0, usual.1)),
        ("size-adjust:90%;size-adjust:10px", (90.0, usual.1)), ("size-adjust:90%;size-adjust:80% 70%", (90.0, usual.1)), ("size-adjust:90%;size-adjust:inherit", (90.0, usual.1)), ("size-adjust:80%!important", usual),
        ("ascent-override:80%;ascent-override:-1%", (100.0, [Some(80.0), None, None])), ("descent-override:80%;descent-override:0", (100.0, [None, Some(80.0), None])),
        ("line-gap-override:5%;line-gap-override:auto", (100.0, [None, None, Some(5.0)])), ("ascent-override:initial", usual), ("descent-override:calc(1px)", usual),
    ] {
        assert_eq!(measures(text), expected, "{text}");
    }
}
