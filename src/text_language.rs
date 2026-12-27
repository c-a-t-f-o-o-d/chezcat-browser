//! The language of text, and the name that fonts have for it.
//! https://html.spec.whatwg.org/multipage/dom.html#the-lang-and-xml:lang-attributes
//! https://learn.microsoft.com/en-us/typography/opentype/spec/languagetags
pub(crate) type Tag = [u8; 4];

/// ISO 639 codes in order, with the language systems of fonts.
const LANGUAGES: &[(&str, Tag)] = &[
    ("af", *b"AFK "), ("afr", *b"AFK "), ("ar", *b"ARA "), ("ara", *b"ARA "), ("as", *b"ASM "), ("asm", *b"ASM "),
    ("az", *b"AZE "), ("aze", *b"AZE "), ("bal", *b"BLI "), ("ben", *b"BEN "), ("ber", *b"BBR "), ("bft", *b"BLT "), ("bn", *b"BEN "), ("br", *b"BRE "),
    ("bre", *b"BRE "), ("brh", *b"BRH "), ("ca", *b"CAT "), ("cat", *b"CAT "), ("ces", *b"CSY "), ("cop", *b"COP "),
    ("crh", *b"CRT "), ("cs", *b"CSY "), ("cy", *b"WEL "), ("cym", *b"WEL "), ("da", *b"DAN "), ("dan", *b"DAN "), ("de", *b"DEU "),
    ("deu", *b"DEU "), ("div", *b"DIV "), ("dsb", *b"LSB "), ("dv", *b"DIV "), ("el", *b"ELL "), ("ell", *b"ELL "),
    ("en", *b"ENG "), ("eng", *b"ENG "), ("eo", *b"NTO "), ("epo", *b"NTO "), ("es", *b"ESP "), ("est", *b"ETI "),
    ("et", *b"ETI "), ("eu", *b"EUQ "), ("eus", *b"EUQ "), ("fa", *b"FAR "), ("fao", *b"FOS "), ("fas", *b"FAR "),
    ("ff", *b"FUL "), ("fi", *b"FIN "), ("fin", *b"FIN "), ("fo", *b"FOS "), ("fr", *b"FRA "), ("fra", *b"FRA "),
    ("fry", *b"FRI "), ("ful", *b"FUL "), ("fy", *b"FRI "), ("ga", *b"IRI "), ("gag", *b"GAG "), ("gle", *b"IRI "), ("gu", *b"GUJ "),
    ("guj", *b"GUJ "), ("ha", *b"HAU "), ("hau", *b"HAU "), ("he", *b"IWR "), ("heb", *b"IWR "), ("hi", *b"HIN "),
    ("hin", *b"HIN "), ("hno", *b"HND "), ("hr", *b"HRV "), ("hrv", *b"HRV "), ("hsb", *b"USB "), ("hu", *b"HUN "),
    ("hun", *b"HUN "), ("hy", *b"HYE "), ("hye", *b"HYE "), ("is", *b"ISL "), ("isl", *b"ISL "), ("it", *b"ITA "),
    ("ita", *b"ITA "), ("ka", *b"KAT "), ("kal", *b"GRN "), ("kan", *b"KAN "), ("kas", *b"KSH "), ("kat", *b"KAT "),
    ("kau", *b"KNR "), ("kdt", *b"KUY "), ("khm", *b"KHM "), ("khw", *b"KHW "), ("kl", *b"GRN "), ("km", *b"KHM "),
    ("kn", *b"KAN "), ("ko", *b"KOR "), ("kok", *b"KOK "), ("kor", *b"KOR "), ("kr", *b"KNR "), ("ks", *b"KSH "),
    ("ku", *b"KUR "), ("kur", *b"KUR "), ("kxu", *b"KUI "), ("la", *b"LAT "), ("lad", *b"JUD "), ("lao", *b"LAO "),
    ("lat", *b"LAT "), ("lav", *b"LVI "), ("lbj", *b"LDK "), ("lit", *b"LTH "), ("lo", *b"LAO "), ("lt", *b"LTH "),
    ("lv", *b"LVI "), ("mal", *b"MAL "), ("mar", *b"MAR "), ("ml", *b"MAL "), ("mlt", *b"MTS "), ("mni", *b"MNI "),
    ("mnk", *b"MND "), ("mr", *b"MAR "), ("ms", *b"MLY "), ("msa", *b"MLY "), ("mt", *b"MTS "), ("nb", *b"NOR "),
    ("ne", *b"NEP "), ("nep", *b"NEP "), ("nl", *b"NLD "), ("nld", *b"NLD "), ("no", *b"NOR "), ("nob", *b"NOR "),
    ("nor", *b"NOR "), ("pa", *b"PAN "), ("pan", *b"PAN "), ("pi", *b"PAL "), ("pl", *b"PLK "), ("pli", *b"PAL "),
    ("pol", *b"PLK "), ("por", *b"PTG "), ("pro", *b"PRO "), ("ps", *b"PAS "), ("pt", *b"PTG "), ("pus", *b"PAS "),
    ("rm", *b"RMS "), ("ro", *b"ROM "), ("roh", *b"RMS "), ("rom", *b"ROY "), ("ron", *b"ROM "), ("ru", *b"RUS "),
    ("rus", *b"RUS "), ("sa", *b"SAN "), ("san", *b"SAN "), ("sat", *b"SAT "), ("sd", *b"SND "), ("sk", *b"SKY "),
    ("skr", *b"SRK "), ("sl", *b"SLV "), ("slk", *b"SKY "), ("slv", *b"SLV "), ("snd", *b"SND "), ("so", *b"SML "),
    ("som", *b"SML "), ("spa", *b"ESP "), ("sv", *b"SVE "), ("sw", *b"SWK "), ("swa", *b"SWK "), ("swe", *b"SVE "),
    ("syr", *b"SYR "), ("ta", *b"TAM "), ("tam", *b"TAM "), ("te", *b"TEL "), ("tel", *b"TEL "), ("th", *b"THA "),
    ("tha", *b"THA "), ("tr", *b"TRK "), ("tur", *b"TRK "), ("ug", *b"UYG "), ("uig", *b"UYG "), ("ur", *b"URD "),
    ("urd", *b"URD "), ("vi", *b"VIT "), ("vie", *b"VIT "), ("vls", *b"FLE "), ("yi", *b"JII "), ("yid", *b"JII "),
];

/// Chinese and Japanese in their own writing systems.
/// https://www.w3.org/TR/css-text-4/#script-tagging
pub(crate) fn chinese_or_japanese(language: Tag) -> bool { matches!(&language, b"JAN " | b"ZHS " | b"ZHT " | b"ZHH ") }

fn chinese(parts: &[&str]) -> Tag {
    let has = |names: &[&str]| parts.iter().any(|part| names.iter().any(|name| part.eq_ignore_ascii_case(name)));
    if has(&["Hans"]) { *b"ZHS " }
    else if has(&["HK", "MO"]) { *b"ZHH " }
    else if has(&["Hant", "TW"]) { *b"ZHT " }
    else { *b"ZHS " }
}

/// The language system for a language tag of a page. The first part names the
/// language. Script and region choose other forms only for Chinese.
pub(crate) fn system(language: &str) -> Option<Tag> {
    let code = language.split('-').next()?;
    if !matches!(code.len(), 2 | 3) { return None; }
    let code = code.to_ascii_lowercase();
    if matches!(code.as_str(), "ja" | "jpn" | "zh" | "zho" | "chi") {
        let parts: Vec<&str> = language.split('-').skip(1).collect();
        // Written in another script, it follows the rules of that one.
        let script = parts.iter().find(|part| part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_alphabetic()));
        let own = ["Hani", "Hans", "Hant", "Hanb", "Bopo", "Jpan", "Hrkt", "Hira", "Kana"];
        if script.is_some_and(|script| !own.iter().any(|name| script.eq_ignore_ascii_case(name))) { return None; }
        return Some(if code.starts_with('j') { *b"JAN " } else { chinese(&parts) });
    }
    LANGUAGES.binary_search_by(|(known, _)| (*known).cmp(&code)).ok().map(|at| LANGUAGES[at].1)
}

/// The language of an element: its own one, or else that of its parent. An
/// empty value says that the language is not known.
pub(crate) fn inherited(xml: Option<&str>, own: Option<&str>, parent: Option<Tag>) -> Option<Tag> {
    xml.or(own).map_or(parent, system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_the_names_that_fonts_use() {
        assert!(LANGUAGES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (language, tag) in [("mr", b"MAR "), ("mar", b"MAR "), ("MR-Deva-IN", b"MAR "), ("tr", b"TRK "), ("ro-MD", b"ROM "), ("ur", b"URD ")] {
            assert_eq!(system(language), Some(*tag), "{language}");
        }
        for language in ["", "-", "x-mr", "m", "marathi", "mr_IN", "zz", "\u{fc}r"] { assert_eq!(system(language), None, "{language}"); }
    }

    #[test]
    fn chinese_and_japanese_depend_on_script_and_region() {
        for (language, name) in [("ja", b"JAN "), ("ja-JP", b"JAN "), ("JA-jpan", b"JAN "), ("zh", b"ZHS "), ("zh-CN", b"ZHS "), ("zh-Hans-HK", b"ZHS "),
            ("zh-Hant", b"ZHT "), ("zh-tw", b"ZHT "), ("zh-HK", b"ZHH "), ("zh-Hant-MO", b"ZHH ")] {
            assert_eq!(system(language), Some(*name), "{language}");
            assert!(chinese_or_japanese(*name));
        }
        assert_eq!((system("ja-Latn"), system("zh-Latn-pinyin")), (None, None));
        assert!(!chinese_or_japanese(system("ko").unwrap()));
    }

    #[test]
    fn the_nearest_language_counts() {
        let parent = system("mr");
        assert_eq!(inherited(None, None, parent), parent);
        assert_eq!(inherited(None, Some("tr"), parent), Some(*b"TRK "));
        assert_eq!(inherited(Some("ro"), Some("tr"), parent), Some(*b"ROM "));
        // Neither an empty nor an unknown value falls back to the parent.
        assert_eq!((inherited(None, Some(""), parent), inherited(Some(""), Some("tr"), parent), inherited(None, Some("zz"), parent)), (None, None, None));
    }
}
