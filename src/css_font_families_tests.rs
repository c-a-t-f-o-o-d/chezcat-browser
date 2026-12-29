use super::*;

fn named(name: &str) -> FontFamily { FontFamily::Named(name.into()) }
fn list(value: &str) -> Option<String> { read(value).map(|families| families.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")) }

#[test]
fn only_words_without_quotes_are_kinds_of_fonts() {
    assert_eq!(read("Serif, 'serif', \"Sans-Serif\", sans-serif"), Some(vec![FontFamily::Generic(Generic::Serif), named("serif"), named("Sans-Serif"), FontFamily::Generic(Generic::SansSerif)]));
    for (generic, word) in WORDS { assert_eq!(read(&word.to_uppercase()), Some(vec![FontFamily::Generic(generic)]), "{word}"); }
    for (generic, word) in SCRIPTS {
        assert_eq!(read(&format!("Generic( {word} )")), Some(vec![FontFamily::Generic(generic)]), "{word}");
        // The word alone is a name.
        assert_eq!(read(word), Some(vec![named(word)]));
    }
    // Several words are a name, and so is a word that only starts like one.
    assert_eq!(read("sans-serif bold, serif2, m\\61th, -apple-system"), Some(vec![named("sans-serif bold"), named("serif2"), FontFamily::Generic(Generic::Math), named("-apple-system")]));
}

#[test]
fn words_of_the_property_need_quotes_as_names() {
    for word in ["caption", "Icon", "menu", "message-box", "small-caption", "status-bar", "default", "inherit", "revert-layer"] {
        assert_eq!((read(word), read(&format!("a, {word}"))), (None, None), "{word}");
        assert_eq!(read(&format!("'{word}'")), Some(vec![named(word)]));
    }
    for value in ["", "a,", "generic()", "generic(serif)", "generic(fangsong kai)", "generic('kai')", "generic(kai) b", "generic", "a(b)", "url(a)", "\"\"", "12", "a!", "serif \"a\""] {
        let word = value == "generic";
        assert_eq!(read(value).is_some(), word, "{value}");
    }
}

#[test]
fn a_list_can_be_written_and_read_again() {
    let written = "\"serif\", serif, generic(khmer-mul), \"A \\\"b\\\\ c\", \"游ゴシック\", ui-rounded, \"tab\\9 .\"";
    assert_eq!(list(written).as_deref(), Some(written));
    assert_eq!(read(written), read(&list(written).unwrap()));
    assert_eq!(list("New   Century\\20Schoolbook , Serif").as_deref(), Some("\"New Century Schoolbook\", serif"));
}

#[test]
fn rules_name_their_family_and_no_kind() {
    let family = |value: &str| crate::css::font_faces(&format!("@font-face{{font-family:Before;font-family:{value};src:url(a.ttf)}}")).remove(0).family;
    assert_eq!(["'serif'", "Own Font", "serif", "generic(kai)", "menu", "a, b"].map(family), ["serif", "Own Font", "Before", "Before", "Before", "Before"]);
}

#[test]
fn styles_keep_names_and_kinds_apart() {
    let doc = crate::html::parse("<style>#a{font-family:\"serif\",generic(fangsong)}#b{font:12px fantasy}#c{font-family:x;font-family:menu}</style><p id=a>a<p id=b>b<p id=c>c");
    let styles = crate::css::compute(&doc, &std::collections::HashMap::new());
    let of = |id: &str| styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()].font_families.clone();
    assert_eq!([of("a"), of("b"), of("c")], [vec![named("serif"), FontFamily::Generic(Generic::Fangsong)], vec![FontFamily::Generic(Generic::Fantasy)], vec![named("x")]]);
    for (value, valid) in [("generic(kai)", true), ("\"serif\"", true), ("menu", false), ("generic(serif)", false)] { assert_eq!(crate::css::supports::declaration("font-family", value), valid, "{value}"); }
}
