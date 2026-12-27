use super::*;

fn style(source: &str) -> Style {
    let doc = crate::html::parse(source);
    let index = (0..doc.nodes.len()).find(|&index| doc.attr(index, "id") == Some("a")).unwrap();
    compute(&doc, &HashMap::new())[index].clone()
}

/// The computed value of a property for an element with this declaration.
fn computed(property: &str, own: &str) -> String {
    style(&format!("<p id=a style=\"{own}\">A")).font_settings.as_deref().cloned().unwrap_or_default().text(property).unwrap()
}

#[test]
fn the_words_of_each_longhand_have_one_order() {
    for (property, value, expected) in [
        (LONGHANDS[0], "NONE", Some("none")), (LONGHANDS[0], "normal", Some("normal")),
        (LONGHANDS[0], "contextual no-common-ligatures  discretionary-ligatures historical-ligatures", Some("no-common-ligatures discretionary-ligatures historical-ligatures contextual")),
        (LONGHANDS[0], "common-ligatures no-common-ligatures", None), (LONGHANDS[0], "none contextual", None), (LONGHANDS[0], "normal contextual", None), (LONGHANDS[0], "small-caps", None),
        (LONGHANDS[1], "Small-Caps", Some("small-caps")), (LONGHANDS[1], "all-small-caps", Some("all-small-caps")), (LONGHANDS[1], "petite-caps", Some("petite-caps")),
        (LONGHANDS[1], "all-petite-caps", Some("all-petite-caps")), (LONGHANDS[1], "unicase", Some("unicase")), (LONGHANDS[1], "titling-caps", Some("titling-caps")),
        (LONGHANDS[1], "none", None), (LONGHANDS[1], "small-caps unicase", None), (LONGHANDS[1], "small-caps small-caps", None), (LONGHANDS[1], "", None), (LONGHANDS[1], "small-caps,", None),
        (LONGHANDS[2], "swash( Flowing )historical-forms/**/stylistic(a-1)", Some("stylistic(a-1) historical-forms swash(Flowing)")),
        (LONGHANDS[2], "character-variant(a,b) styleset(c , \u{e9}) annotation(d) ornaments(e)", Some("styleset(c, \u{e9}) character-variant(a, b) ornaments(e) annotation(d)")),
        (LONGHANDS[2], "swash(a, b)", None), (LONGHANDS[2], "swash()", None), (LONGHANDS[2], "swash(1)", None), (LONGHANDS[2], "swash(a;", None), (LONGHANDS[2], "swash", None), (LONGHANDS[2], "swash (a)", None),
        (LONGHANDS[2], "swash(a b)", None), (LONGHANDS[2], "swash(a) swash(b)", None), (LONGHANDS[2], "historical-forms(a)", None),
        (LONGHANDS[3], "slashed-zero ordinal stacked-fractions tabular-nums oldstyle-nums", Some("oldstyle-nums tabular-nums stacked-fractions ordinal slashed-zero")),
        (LONGHANDS[3], "lining-nums oldstyle-nums", None), (LONGHANDS[3], "proportional-nums tabular-nums", None), (LONGHANDS[3], "diagonal-fractions stacked-fractions", None),
        (LONGHANDS[4], "ruby full-width jis04", Some("jis04 full-width ruby")), (LONGHANDS[4], "simplified traditional", None), (LONGHANDS[4], "full-width proportional-width", None),
        (LONGHANDS[5], "super", Some("super")), (LONGHANDS[5], "sub super", None),
        (KERNING, "Auto", Some("auto")), (KERNING, "none", Some("none")), (KERNING, "normal", Some("normal")), (KERNING, "normal none", None), (KERNING, "1", None),
        (WHOLE, "super ruby ordinal swash(a) small-caps contextual", Some("contextual small-caps swash(a) ordinal ruby super")),
        (WHOLE, "none", Some("none")), (WHOLE, "normal", Some("normal")), (WHOLE, "none small-caps", None), (WHOLE, "auto", None), (WHOLE, "small-caps lining-nums unicase", None),
    ] {
        assert_eq!(specified(property, value).as_deref(), expected, "{property}: {value}");
        assert_eq!(super::super::font_settings::specified(property, value).as_deref(), expected, "{property}: {value}");
        let before = if property == KERNING { "auto" } else { "normal" };
        assert_eq!(computed(property, &format!("{property}:{value}")), expected.unwrap_or(before), "{property}: {value}");
    }
}

#[test]
fn the_shorthand_sets_all_longhands_and_leaves_kerning() {
    let all = |own: &str| LONGHANDS.map(|name| computed(name, own));
    assert_eq!(all("font-variant-numeric:ordinal;font-variant:small-caps super"), ["normal", "small-caps", "normal", "normal", "normal", "super"]);
    assert_eq!(all("font-variant-numeric:ordinal;font-variant:none"), ["none", "normal", "normal", "normal", "normal", "normal"]);
    assert_eq!(all("font-variant:small-caps;font-variant-numeric:ordinal"), ["normal", "small-caps", "normal", "ordinal", "normal", "normal"]);
    assert_eq!(all("font-variant:small-caps;font-variant:bad"), ["normal", "small-caps", "normal", "normal", "normal", "normal"]);
    assert_eq!(computed(KERNING, "font-kerning:none;font-variant:normal"), "none");
    assert_eq!(computed(WHOLE, "font-variant-position:sub;font-variant-ligatures:no-contextual"), "no-contextual sub");
    // No value of the shorthand says this.
    assert_eq!(computed(WHOLE, "font-variant-position:sub;font-variant-ligatures:none"), "");
    let split = split("ruby small-caps").unwrap();
    assert_eq!(split, ["normal", "small-caps", "normal", "normal", "ruby", "normal"]);
    assert_eq!(join(&split.iter().map(String::as_str).collect::<Vec<_>>()).as_deref(), Some("small-caps ruby"));
    assert_eq!(join(&["inherit", "normal", "normal", "normal", "normal", "normal"]), None);
}

#[test]
fn the_font_shorthand_asks_for_small_capitals_and_resets_the_rest() {
    let caps = |own: &str| [WHOLE, KERNING].map(|name| computed(name, own));
    assert_eq!(caps("font-variant:ruby;font-kerning:none;font:small-caps 20px serif"), ["small-caps", "auto"]);
    assert_eq!(caps("font-variant:ruby;font-kerning:none;font:italic SMALL-CAPS bold 20px/2 serif"), ["small-caps", "auto"]);
    assert_eq!(caps("font-variant:ruby;font-kerning:none;font:20px serif"), ["normal", "auto"]);
    assert_eq!(caps("font-variant:ruby;font:20px small-caps"), ["normal", "auto"]);
    // Only the two values of CSS 2 can be in it, and each once.
    for bad in ["all-small-caps 20px serif", "small-caps small-caps 20px serif", "ruby 20px serif"] {
        assert_eq!(caps(&format!("font-variant:ordinal;font:{bad}")), ["ordinal", "auto"], "{bad}");
    }
    assert_eq!(caps("--f:small-caps 20px serif;font:var(--f)"), ["small-caps", "auto"]);
}

#[test]
fn the_properties_inherit_and_know_the_words_of_all_properties() {
    let page = |own: &str| {
        let settings = style(&format!("<style>#p{{font-variant:small-caps ordinal;font-kerning:none}}</style><div id=p><p id=a style=\"{own}\">A</p></div>")).font_settings;
        [WHOLE, KERNING].map(|name| settings.as_deref().cloned().unwrap_or_default().text(name).unwrap())
    };
    for own in ["", "font-variant:inherit;font-kerning:unset", "font-variant:var(--none);font-kerning:var(--none)", "font-variant:normal;font-variant:unset", "font:inherit"] {
        assert_eq!(page(own), ["small-caps ordinal", "none"], "{own}");
    }
    assert_eq!(page("font-variant:initial;font-kerning:initial"), ["normal", "auto"]);
    assert_eq!(page("font-variant-caps:initial"), ["ordinal", "none"]);
    assert_eq!(page("--v:unicase;font-variant-caps:var(--v)"), ["unicase ordinal", "none"]);
    assert_eq!(page("font-variant:ruby;font-variant-numeric:inherit"), ["ordinal ruby", "none"]);
}

#[test]
fn the_variants_become_features_below_those_by_name() {
    let settings = style("<p id=a style=\"font-variant:no-common-ligatures oldstyle-nums historical-forms full-width;font-kerning:none;font-feature-settings:'onum' 0,'ss01'\">A").font_settings.unwrap();
    assert_eq!(settings.variants().features, [(*b"liga", 0), (*b"clig", 0), (*b"hist", 1), (*b"onum", 1), (*b"fwid", 1), (*b"kern", 0), (*b"vkrn", 0)]);
    assert_eq!(settings.all().iter().filter(|own| own.0 == *b"onum").collect::<Vec<_>>(), [&(*b"onum", 0)]);
    assert!(settings.all().contains(&(*b"ss01", 1)) && settings.all().contains(&(*b"hist", 1)));
    // Names without a number from the page choose nothing.
    assert!(style("<p id=a style=\"font-variant-alternates:swash(a)\">A").font_settings.unwrap().all().is_empty());
    // A rule for a face has none of these.
    let face = font_faces("@font-face{font-family:A;src:url(a.ttf);font-variant:small-caps;font-kerning:none}").remove(0);
    assert_eq!(face.settings, FontSettings::default());
}
