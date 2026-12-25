use super::*;

fn letters(text: &str) -> Vec<Letter> {
    text.split_whitespace().map(|name| {
        let (class, mark) = match name {
            "B" => (Base, false), "GB" => (Placeholder, false), "IND" => (Single, false), "N" => (Number, false),
            "R" => (Repha, false), "CS" => (Stacker, false), "SUB" => (Subjoined, true), "H" => (Halant, true), "HN" => (NumberJoiner, true),
            "RK" => (Killer, true), "VS" => (Selector, true), "CMA" => (ModifierAbove, true), "CMB" => (ModifierBelow, true),
            "MF" => (MedialFront, true), "MA" => (MedialAbove, true), "MB" => (MedialBelow, true), "MP" => (MedialAfter, true),
            "VF" => (VowelFront, true), "VA" => (VowelAbove, true), "VB" => (VowelBelow, true), "VP" => (VowelAfter, true),
            "TF" => (ToneFront, true), "TA" => (ToneAbove, true), "TB" => (ToneBelow, true), "TP" => (ToneAfter, true),
            "FA" => (FinalAbove, true), "FB" => (FinalBelow, true), "FP" => (FinalAfter, true), "FM" => (FinalSign, true),
            "CGJ" => (GraphemeJoiner, true), "J" => (Joiner, false), "NJ" => (NonJoiner, false),
            _ => panic!("{name}"),
        };
        Letter { class, mark }
    }).collect()
}

/// The text with a line between its clusters and a circle where one lacks
/// its letter.
fn split(text: &str) -> String {
    let names: Vec<_> = text.split_whitespace().collect();
    let all = letters(text);
    let (mut at, mut out) = (0, Vec::new());
    while at < all.len() {
        let (length, circle) = cluster(&all[at..]);
        assert!(length > 0 && at + length <= all.len());
        out.push(format!("{}{}", if circle { "o " } else { "" }, names[at..at + length].join(" ")));
        at += length;
    }
    out.join(" | ")
}

fn check(cases: &[(&str, &str)]) {
    for (text, wanted) in cases { assert_eq!(split(text), *wanted, "{text}"); }
}

#[test]
fn a_cluster_has_its_signs_in_one_order() {
    check(&[
        ("R B VS CMA CMB H B VS CMA SUB CMB MF MA MB MP VF VA VB VP TF TA TB TP FA FB FP FM", "R B VS CMA CMB H B VS CMA SUB CMB MF MA MB MP VF VA VB VP TF TA TB TP FA FB FP FM"),
        ("CS GB VP", "CS GB VP"),
        ("B B VA", "B | B VA"),
        // Vowels, tones and finals repeat, but medials and the last sign do not.
        ("B VF VF VA VA TP TP FA FA", "B VF VF VA VA TP TP FA FA"),
        ("B MF MF", "B MF | o MF"),
        ("B FM FM", "B FM | o FM"),
        ("B VP VA", "B VP | o VA"),
        ("B CMB CMA", "B CMB | o CMA"),
        ("B VA H B", "B VA | o H | B"),
    ]);
}

#[test]
fn a_halant_without_a_letter_behind_it_ends_the_cluster() {
    check(&[("B H", "B H"), ("B H VA", "B H | o VA"), ("B H B H B", "B H B H B"), ("B RK B", "B RK | B"), ("B H GB", "B H | GB"), ("B SUB H", "B SUB H")]);
}

#[test]
fn numbers_and_single_letters_have_small_clusters() {
    check(&[("N HN N VS HN", "N HN N VS HN"), ("N HN B", "N HN | B"), ("IND VS VA", "IND VS | o VA"), ("IND IND", "IND | IND"), ("VS B", "o VS | B")]);
}

#[test]
fn joiners_stay_inside_and_can_end_a_cluster() {
    check(&[
        ("B CGJ VA", "B CGJ VA"), ("B H J B", "B H J B"), ("B H NJ B", "B H NJ | B"), ("B NJ VA", "B NJ VA"),
        ("B J J B", "B J | J | B"), ("B VA NJ", "B VA NJ"), ("B H J", "B H J"),
    ]);
}

#[test]
fn signs_without_a_letter_stand_alone() {
    check(&[("VA VP B", "o VA | o VP | B"), ("GB VA VP", "GB VA VP"), ("R VA", "R | o VA"), ("H B", "o H | B")]);
    let long = letters(&("B ".to_string() + &"VA ".repeat(80)));
    assert_eq!(cluster(&long), (31, false));
    assert_eq!(cluster(&[]), (0, false));
}

#[test]
fn signs_go_in_front_but_not_past_a_halant() {
    let order = |text: &str| {
        let mut run: Vec<_> = text.chars().collect();
        super::order(&mut run, |glyph| match glyph { 'h' => Role::Halant, 'r' => Role::Reph, 'p' => Role::Front, 'v' => Role::VowelFront, 't' => Role::ToneFront, 'j' => Role::Unseen, _ => Role::Other }, |glyph| "am".contains(*glyph));
        run.into_iter().collect::<String>()
    };
    for (before, after) in [("Kv", "vK"), ("rK", "Kr"), ("rKv", "vKr"), ("Kpvt", "tvpK"), ("Kvv", "vvK"), ("Kpp", "pKp"), ("KhKv", "KhvK"), ("KhKpvt", "KhtvpK"),
        ("rhK", "rhK"), ("KhjKv", "KhjvK"), ("jKv", "vjK"), ("rjK", "jKr"), ("rKhKv", "KrhvK"), ("Kav", "vKa"), ("K", "K"), ("r", "r"), ("", "")] {
        assert_eq!(order(before), after, "{before}");
    }
}

#[test]
fn every_text_ends() {
    let names = "B GB IND N R CS SUB H HN RK VS CMA CMB MF MP VF VA TF TP FA FM CGJ J NJ".split(' ').collect::<Vec<_>>();
    let mut seed = 7usize;
    for _ in 0..20_000 {
        let text = (0..9).map(|_| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); names[(seed >> 33) % names.len()] }).collect::<Vec<_>>().join(" ");
        split(&text);
    }
}

/// The characters of a text in the order of their glyphs, with a line between
/// clusters, for a font that has every character and no rules.
fn arranged(text: &str) -> String {
    let text: Vec<char> = text.chars().collect();
    let glyph = |character: char| character as u16;
    let mut run: Vec<Slot> = text.iter().enumerate().map(|(cluster, &character)| {
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster, slot.mark) = (glyph(character), cluster, crate::bidi::mark(character));
        slot
    }).collect();
    arrange(&mut run, &text, &glyph);
    assert!(run.is_sorted_by_key(|slot| slot.cluster));
    let ends: Vec<u32> = run.iter().map(|slot| slot.part.syllable).collect();
    for stage in 0..=ORDERED { between(stage, &mut run, &halants(&text, &glyph)); }
    let mut out = String::new();
    for (at, slot) in run.iter().enumerate() {
        if at > 0 && ends[at] != ends[at - 1] { out.push('|'); }
        out.push(char::from_u32(slot.glyph.into()).unwrap());
    }
    out
}

#[test]
fn split_vowels_are_one_cluster_with_their_letter() {
    let mut count = 0;
    for &(vowel, _, _) in SPLIT_VOWELS {
        let vowel = char::from_u32(vowel).unwrap();
        if vowel > '\u{ffff}' || !covers(crate::font_shaping::script(vowel)) { continue; }
        count += 1;
        let out = arranged(&format!("\u{25cc}{vowel}"));
        assert!(!out.contains('|') && out.matches('\u{25cc}').count() == 1 && !out.contains(vowel), "{vowel:?} {out:?}");
    }
    assert!(count >= 8, "{count}");
    // The parts come apart until none is left, in the text or in the font.
    assert_eq!(arranged("\u{d9a}\u{ddd}"), "\u{dd9}\u{d9a}\u{dcf}\u{dca}");
    assert_eq!(arranged("\u{d9a}\u{dd9}\u{dcf}\u{dca}"), "\u{dd9}\u{d9a}\u{dcf}\u{dca}");
    assert_eq!(arranged("\u{d9a}\u{dda}\u{d9a}"), "\u{dd9}\u{d9a}\u{dca}|\u{d9a}");
}

#[test]
fn words_have_their_clusters_and_order() {
    for (text, wanted) in [
        // Sinhala: ka with e, a halant that shows, and one with its joiner.
        ("\u{d9a}\u{dd9}", "\u{dd9}\u{d9a}"), ("\u{d9a}\u{dca}\u{d9a}\u{dd9}", "\u{d9a}\u{dca}\u{dd9}\u{d9a}"),
        ("\u{d9a}\u{dca}\u{200d}\u{dba}\u{dd9}", "\u{d9a}\u{dca}\u{200d}\u{dd9}\u{dba}"),
        // Javanese: the sign taling, and a consonant below.
        ("\u{a98f}\u{a9ba}\u{a9b4}", "\u{a9ba}\u{a98f}\u{a9b4}"), ("\u{a98f}\u{a9bf}\u{a9bc}", "\u{a98f}\u{a9bf}\u{a9bc}"), ("\u{a98f}\u{a9be}\u{a9b8}", "\u{a98f}\u{a9be}\u{a9b8}"),
        // Balinese: the vowel o has two parts, and a musical sign has no class.
        ("\u{1b13}\u{1b40}", "\u{1b3e}\u{1b13}\u{1b35}"), ("\u{1b13}\u{1b6b}", "\u{1b13}\u{1b6b}"),
        // A sign without a letter has a circle, and a circle can be the letter.
        ("\u{dd9}", "\u{dd9}\u{25cc}"), ("\u{25cc}\u{dd9}", "\u{dd9}\u{25cc}"), ("\u{dcf}\u{dcf}", "\u{25cc}\u{dcf}|\u{25cc}\u{dcf}"),
        ("(\u{d9a}\u{301})", "(|\u{d9a}\u{301}|)"),
    ] { assert_eq!(arranged(text), wanted, "{text:?}"); }
}

#[test]
fn every_sign_of_the_scripts_has_a_class() {
    let mut open = Vec::new();
    let mut scripts = std::collections::BTreeSet::new();
    for character in ('\u{900}'..='\u{1ffff}').filter(|&character| covers(crate::font_shaping::script(character))) {
        scripts.insert(crate::font_shaping::script(character).unwrap());
        if letter(character).class == GraphemeJoiner { open.push(character as u32); }
        assert!(!letter(character).mark || !matches!(letter(character).class, Base | Placeholder | Single), "{character:?}");
    }
    // The musical signs of Balinese have none in Unicode.
    assert_eq!(open, (0x1b6b..=0x1b73).collect::<Vec<_>>());
    assert!(scripts.len() >= 38, "{scripts:?}");
}

#[test]
fn features_have_their_stages() {
    let names = |forms: &[Feature]| stages(forms, 1, 2).iter().map(|stage| stage.iter().map(|(tag, _)| std::str::from_utf8(tag).unwrap()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    let first = ["rvrn", "locl ccmp nukt akhn", "rphf", "pref", "rkrf abvf blwf half pstf vatu cjct"];
    let last = "abvs blws calt haln pres psts rclt rlig liga clig";
    assert_eq!(names(&[]), [&first[..], &[last]].concat());
    assert_eq!(names(&[(*b"isol", 4), (*b"fina", 8)]), [&first[..], &["isol", "fina", last]].concat());
}
