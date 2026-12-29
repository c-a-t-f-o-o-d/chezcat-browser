use super::*;

fn style(source: &str) -> Style {
    let doc = crate::html::parse(source);
    let index = (0..doc.nodes.len()).find(|&index| doc.attr(index, "id") == Some("a")).unwrap();
    compute(&doc, &HashMap::new())[index].clone()
}

/// The computed values of both properties.
fn both(source: &str) -> [String; 2] {
    let settings = style(source).font_settings;
    assert!(settings.as_deref() != Some(&FontSettings::default()));
    let settings = settings.as_deref().cloned().unwrap_or_default();
    [FEATURES, VARIATIONS].map(|name| settings.text(name).unwrap())
}

#[test]
fn values_have_one_grammar_and_a_shortest_form() {
    // As it is written, and as it is computed.
    for (value, expected) in [
        ("normal", Some(["normal"; 2])), ("NORMAL", Some(["normal"; 2])), ("'liga'", Some(["\"liga\""; 2])), ("\"liga\" 1", Some(["\"liga\""; 2])),
        ("'liga' on", Some(["\"liga\""; 2])), ("'liga' OFF", Some(["\"liga\" 0"; 2])), ("'liga'0", Some(["\"liga\" 0"; 2])), ("'salt' +3", Some(["\"salt\" 3"; 2])),
        ("'swsh' 2,/**/'liga' off", Some(["\"swsh\" 2, \"liga\" 0", "\"liga\" 0, \"swsh\" 2"])), ("'liga', 'Liga'", Some(["\"liga\", \"Liga\"", "\"Liga\", \"liga\""])),
        ("'liga' 0, 'dlig', 'liga' 2", Some(["\"liga\" 0, \"dlig\", \"liga\" 2", "\"dlig\", \"liga\" 2"])),
        ("'ab,c'", Some(["\"ab,c\""; 2])), ("'\\61 bcd'", Some(["\"abcd\""; 2])), ("'a\\'\\\\ '", Some(["\"a'\\\\ \""; 2])), ("'\\22 abc'", Some(["\"\\\"abc\""; 2])),
        ("'salt' calc(1 + 1)", Some(["\"salt\" 2"; 2])), ("'salt' calc(1 - 3)", Some(["\"salt\" 0"; 2])), ("'salt' max(1, 2.6), 'liga'", Some(["\"salt\" 3, \"liga\"", "\"liga\", \"salt\" 3"])),
        ("'salt' 99999999999", Some(["\"salt\" 4294967295"; 2])),
        ("", None), ("liga", None), ("'lig'", None), ("'ligas'", None), ("'l\u{e9}g'", None), ("'l\u{e9}ga'", None), ("'abc\\7f '", None), ("'liga' 'dlig'", None), ("'liga' -1", None),
        ("'liga' 1.5", None), ("'liga' 1.0", None), ("'liga' 1px", None), ("'liga' 1 2", None), ("'liga' yes", None), ("'liga',", None), (",'liga'", None), ("'liga", None),
        ("'liga' normal", None), ("normal, 'liga'", None), ("'liga' calc(1px)", None),
    ] {
        assert_eq!(specified(FEATURES, value).as_deref(), expected.map(|texts| texts[0]), "{value}");
        let mut settings = FontSettings::default();
        assert_eq!((settings.read(FEATURES, value), settings.text(FEATURES).as_deref()), (expected.is_some(), Some(expected.map_or("normal", |texts| texts[1]))), "{value}");
    }
    for (value, expected) in [
        ("normal", Some(["normal"; 2])), ("'wght' 700", Some(["\"wght\" 700"; 2])), ("'slnt' -12.5", Some(["\"slnt\" -12.5"; 2])), ("'wght' 1e2", Some(["\"wght\" 100"; 2])),
        ("'wght' 1, 'WDTH' .5,'wght' 2", Some(["\"wght\" 1, \"WDTH\" 0.5, \"wght\" 2", "\"WDTH\" 0.5, \"wght\" 2"])), ("'wght' calc(100 * 2.5)", Some(["\"wght\" 250"; 2])),
        ("'wght'", None), ("'wght' on", None), ("'wght' 10%", None), ("'wght' 1px", None), ("wght 1", None), ("'wgh' 1", None), ("'wght' 1 'wdth' 2", None), ("'wght' 1,", None),
    ] {
        assert_eq!(specified(VARIATIONS, value).as_deref(), expected.map(|texts| texts[0]), "{value}");
        let mut settings = FontSettings::default();
        assert_eq!((settings.read(VARIATIONS, value), settings.text(VARIATIONS).as_deref()), (expected.is_some(), Some(expected.map_or("normal", |texts| texts[1]))), "{value}");
    }
}

#[test]
fn both_properties_inherit_and_the_shorthand_resets_them() {
    let page = |own: &str| both(&format!("<style>#p{{font-feature-settings:'smcp','liga' 0;font-variation-settings:'wght' 300}}</style><div id=p><p id=a style=\"{own}\">A</p></div>"));
    let parent = ["\"liga\" 0, \"smcp\"", "\"wght\" 300"];
    for own in ["", "font-feature-settings:inherit;font-variation-settings:unset", "font:inherit", "font-feature-settings:'bad'", "font-variation-settings:'wght'", "font-feature-settings:'dlig';font:inherit",
        "font-feature-settings:'dlig';font-feature-settings:var(--none);font-variation-settings:var(--none)", "--v:10%;font-variation-settings:'wght' var(--v)", "font-width:50%", "font:bad"] {
        assert_eq!(page(own), parent, "{own}");
    }
    for own in ["font:20px serif", "font-feature-settings:initial;font-variation-settings:initial", "font-feature-settings:normal;font-variation-settings:NORMAL", "font:initial",
        "font-feature-settings:'dlig';font:italic 20px serif", "--f:20px serif;font:var(--f)"] {
        assert_eq!(page(own), ["normal"; 2], "{own}");
    }
    assert_eq!(page("font:20px serif;font-feature-settings:'dlig'"), ["\"dlig\"", "normal"]);
    assert_eq!(page("font-variation-settings:'wdth' 80"), [parent[0], "\"wdth\" 80"]);
    assert_eq!(page("--t:'Case';--n:2;font-feature-settings:var(--t) var(--n), 'liga'"), ["\"Case\" 2, \"liga\"", parent[1]]);
    assert_eq!(both("<style>p{font-feature-settings:'dlig'!important}</style><p id=a style=\"font-feature-settings:'smcp'\">A"), ["\"dlig\"", "normal"]);
}

#[test]
fn a_language_of_a_font_is_a_string_of_four_characters() {
    for (value, expected) in [("normal", "normal"), ("NORMAL", "normal"), ("'SRB'", "\"SRB\""), ("\"SRB \"", "\"SRB\""), ("'trk'", "\"trk\""), ("'ZHTM'", "\"ZHTM\""), ("' a'", "\" a\""),
        ("'\\53RB'", "\"SRB\""), ("'a\"\\\\'", "\"a\\\"\\\\\""), ("''", "\"\""), (" /* a */ 'SRB' ", "\"SRB\"")] {
        assert_eq!(specified(LANGUAGE, value).as_deref(), Some(expected), "{value}");
    }
    for value in ["", "SRB", "auto", "none", "'SRB' 'TRK'", "'SRB', 'TRK'", "'SRBIA'", "'\u{e4}'", "'a\\a b'", "normal 'SRB'", "1", "'SRB", "url(a)"] {
        assert_eq!(specified(LANGUAGE, value), None, "{value}");
    }
    let page = |own: &str| {
        let doc = crate::html::parse(&format!("<style>#p{{font-language-override:'SRB'}}</style><div id=p><p id=a style=\"{own}\">A</p></div>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        compute(&doc, &HashMap::new())[node].font_settings.as_deref().unwrap_or(&FontSettings::default()).text(LANGUAGE).unwrap()
    };
    for own in ["", "font:inherit", "font-variant:small-caps", "font-variant:normal", "font-language-override:unset", "font-language-override:srb", "font-language-override:'TRK';font-language-override:var(--none)"] { assert_eq!(page(own), "\"SRB\"", "{own}"); }
    for own in ["font:20px serif", "font-language-override:initial", "font-language-override:normal"] { assert_eq!(page(own), "normal", "{own}"); }
    assert_eq!((page("font:20px serif;font-language-override:'TRK'"), page("--l:'TRK';font-language-override:var(--l)")), ("\"TRK\"".into(), "\"TRK\"".into()));
}

#[test]
fn rules_for_faces_name_an_instance_and_a_language() {
    let read = |text: &str| {
        let face = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);{text}}}")).remove(0);
        (face.settings.instance, face.settings.language)
    };
    assert_eq!(read(""), (None, None));
    assert_eq!(read("font-named-instance:'Grotesque Light';font-language-override:'SRB'"), (Some("Grotesque Light".into()), Some(*b"SRB ")));
    assert_eq!(read("font-named-instance:'A';font-named-instance:B;font-named-instance:'A' 'B';font-named-instance:none;font-named-instance:inherit;font-language-override:'SRB';font-language-override:inherit"),
        (Some("A".into()), Some(*b"SRB ")));
    assert_eq!(read("font-named-instance:'A';font-named-instance:AUTO;font-language-override:'SRB';font-language-override:normal"), (None, None));
    // The instance is no property.
    assert!(!property(INSTANCE) && specified(INSTANCE, "'A'").is_none() && !supports::declaration(INSTANCE, "'A'") && supports::declaration(LANGUAGE, "'SRB'"));
}

#[test]
fn rules_for_faces_have_settings_of_their_own() {
    let read = |text: &str| {
        let face = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);{text}}}")).remove(0);
        assert!(face.error.is_none(), "{text}");
        [FEATURES, VARIATIONS].map(|name| face.settings.text(name).unwrap())
    };
    assert_eq!(read(""), ["normal"; 2]);
    assert_eq!(read("font-feature-settings:'smcp', 'liga' off;font-variation-settings:'wght' 1, 'opsz' 9"), ["\"liga\" 0, \"smcp\"", "\"opsz\" 9, \"wght\" 1"]);
    // Values that are not valid leave the ones before them.
    assert_eq!(read("font-feature-settings:'smcp';font-feature-settings:smcp;font-variation-settings:'wght' 1;font-variation-settings:inherit"), ["\"smcp\"", "\"wght\" 1"]);
    assert_eq!(read("FONT-FEATURE-SETTINGS:'smcp';font-feature-settings:normal"), ["normal"; 2]);
}
