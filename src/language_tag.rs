//! Language tags, and the audience that a response names with them.
//! https://www.rfc-editor.org/rfc/rfc5646.html#section-2.1
//! https://www.rfc-editor.org/rfc/rfc9110.html#section-8.5

/// Registered tags that do not follow the rules. The list never changes.
const IRREGULAR: [&str; 17] = [
    "en-GB-oed", "i-ami", "i-bnn", "i-default", "i-enochian", "i-hak", "i-klingon", "i-lux", "i-mingo", "i-navajo", "i-pwn", "i-tao", "i-tay", "i-tsu",
    "sgn-BE-FR", "sgn-BE-NL", "sgn-CH-DE",
];

/// Whether a text has the form of a language tag. Nothing says whether its
/// parts are registered.
pub(crate) fn well_formed(tag: &str) -> bool {
    if IRREGULAR.iter().any(|known| known.eq_ignore_ascii_case(tag)) { return true; }
    let mut parts = tag.split('-').peekable();
    let letters = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphabetic());
    let within = |part: &str, least: usize| (least..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let private = |part: &str| part.eq_ignore_ascii_case("x");
    if !parts.peek().is_some_and(|part| private(part)) {
        let Some(language) = parts.next().filter(|part| (2..=8).contains(&part.len()) && letters(part)) else { return false };
        if language.len() < 4 { for _ in 0..3 { if parts.next_if(|part| part.len() == 3 && letters(part)).is_none() { break; } } }
        parts.next_if(|part| part.len() == 4 && letters(part));
        parts.next_if(|part| part.len() == 2 && letters(part) || part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()));
        while parts.next_if(|part| within(part, 5) || part.len() == 4 && within(part, 4) && part.as_bytes()[0].is_ascii_digit()).is_some() {}
        while parts.next_if(|part| within(part, 1) && part.len() == 1 && !private(part)).is_some() {
            if parts.next_if(|part| within(part, 2)).is_none() { return false; }
            while parts.next_if(|part| within(part, 2)).is_some() {}
        }
    }
    if parts.next_if(|part| private(part)).is_none() { return parts.next().is_none(); }
    parts.peek().is_some() && parts.all(|part| within(part, 1))
}

/// The languages of the people that a response is meant for, each once, in the
/// order of its `Content-Language` fields. It is meant for everybody if there
/// are none. A field with a wrong tag says nothing that can be relied on.
pub(crate) fn audience<'a>(fields: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut found: Vec<&str> = Vec::new();
    for tag in fields.into_iter().flat_map(|field| field.split(',')).map(|tag| tag.trim_matches([' ', '\t'])).filter(|tag| !tag.is_empty()) {
        if !well_formed(tag) { return Vec::new(); }
        if !found.iter().any(|known| known.eq_ignore_ascii_case(tag)) { found.push(tag); }
    }
    found
}

/// The language of a document that names none itself. With several languages
/// it is not known.
/// https://html.spec.whatwg.org/multipage/dom.html#language
pub(crate) fn of_response<'a>(fields: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    match audience(fields)[..] { [one] => Some(one), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_have_the_form_of_the_standard() {
        for tag in ["de", "DE", "cel", "en-us", "zh-Hant-TW", "zh-cmn-Hans-CN", "zh-yue-HK", "aa-bbb-ccc-ddd", "aa-bbb-ccc-ddd-eeee-ff", "abcd", "abcdefgh", "abcd-Latn",
            "es-419", "sl-rozaj-biske-1994", "de-1996", "de-CH-1901", "sl-Latn-IT-nedis", "de-abcde-1abc-abcdefgh", "en-a-bb", "en-a-bbb-cc-x-a-b", "de-a-aa-b-bb-0-cc", "ar-a-aaa-b-bbb-a-ccc",
            "x-a", "X-whatever-1", "de-x-1", "az-Arab-x-AZE-derbend", "i-klingon", "I-KLINGON", "en-gb-OED", "sgn-be-fr", "art-lojban", "zh-min-nan", "no-bok", "zh-guoyu"] {
            assert!(well_formed(tag), "{tag}");
        }
        for tag in ["", "-", "a", "1", "*", "en-*", "en_US", "en US", " en", "en-", "-en", "en--us", "abcdefghi", "e1", "en-abcdefghi", "i-unknown", "i", "x", "en-x", "x-", "x-abcdefghi", "en-a",
            "en-a-b", "en-a-x-b", "aa-bbb-ccc-ddd-eee", "abcd-bbb", "en-Latn-Cyrl", "en-US-GB", "en-US-Latn", "de-419-DE", "en-12", "en-abc1", "en-gb-oed-x-a", "d\u{e9}", "t\u{131}", "\u{212a}o"] {
            assert!(!well_formed(tag), "{tag}");
        }
    }

    #[test]
    fn a_response_names_the_languages_of_its_audience() {
        for (fields, wanted) in [
            (&[][..], &[][..]), (&["da"], &["da"]), (&["mi, en"], &["mi", "en"]), (&["mi", "en"], &["mi", "en"]), (&[" ,\tda ,, "], &["da"]), (&[""], &[]),
            (&["EN, en,En"], &["EN"]), (&["en_US"], &[]), (&["de, en us"], &[]), (&["de", "*"], &[]), (&["x-own"], &["x-own"]),
        ] { assert_eq!(audience(fields.iter().copied()), wanted, "{fields:?}"); }
        assert_eq!([&["de"][..], &["de, DE"], &["de,en"], &["de", "en"], &["en;q=1"], &[]].map(|fields| of_response(fields.iter().copied())), [Some("de"), Some("de"), None, None, None, None]);
    }
}
