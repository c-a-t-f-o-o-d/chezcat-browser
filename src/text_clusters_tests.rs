use super::*;

fn letters(text: &str) -> Vec<Letter> {
    text.split_whitespace().map(|name| {
        let (class, mark) = match name {
            "B" => (Base, false), "GB" => (Placeholder, false), "IND" => (Single, false), "N" => (Number, false), "S" => (Symbol, false),
            "R" => (Repha, false), "CS" => (Stacker, false), "SUB" => (Subjoined, true), "H" => (Halant, true), "HN" => (NumberJoiner, true),
            "RK" => (Killer, true), "VS" => (Selector, true), "CMA" => (ModifierAbove, true), "CMB" => (ModifierBelow, true),
            "MF" => (MedialFront, true), "MA" => (MedialAbove, true), "MB" => (MedialBelow, true), "MP" => (MedialAfter, true),
            "VF" => (VowelFront, true), "VA" => (VowelAbove, true), "VB" => (VowelBelow, true), "VP" => (VowelAfter, true),
            "TF" => (ToneFront, true), "TA" => (ToneAbove, true), "TB" => (ToneBelow, true), "TP" => (ToneAfter, true),
            "FA" => (FinalAbove, true), "FB" => (FinalBelow, true), "FP" => (FinalAfter, true), "FM" => (FinalSign, true),
            "CGJ" => (GraphemeJoiner, true), "J" => (Joiner, false), "NJ" => (NonJoiner, false),
            "G" => (Hieroglyph, false), "HR" => (Mirror, true), "HM" => (Damage, true), "+" => (PartJoiner, false), "(" => (Open, false), ")" => (Close, false),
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
fn numbers_symbols_and_single_letters_have_small_clusters() {
    check(&[("N HN N VS HN", "N HN N VS HN"), ("N HN B", "N HN | B"), ("S VS CMA CMB VA", "S VS CMA CMB | o VA"), ("IND VS VA", "IND VS | o VA"), ("IND IND", "IND | IND"), ("VS B", "o VS | B")]);
}

#[test]
fn hieroglyphs_join_and_nest() {
    check(&[("( ( G VS HR HM ) ) + G + ( G )", "( ( G VS HR HM ) ) + G + ( G )"), ("G G", "G | G"), ("G +", "G +"), ("( B", "( | B"), (") G", ") | G"), ("G HM HR", "G HM | o HR")]);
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
    let names = "B GB IND N R CS SUB H HN RK VS CMA CMB MF MP VF VA TF TP FA FM CGJ J NJ S G HR HM + ( )".split(' ').collect::<Vec<_>>();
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

/// The fields of a data file, without its comments.
fn records(file: &str) -> impl Iterator<Item = (std::ops::RangeInclusive<u32>, &str)> {
    file.lines().filter_map(|line| line.split('#').next()?.split_once(';')).map(|(points, value)| {
        let point = |text: &str| u32::from_str_radix(text.trim(), 16).unwrap();
        let (first, last) = points.split_once("..").unwrap_or((points, points));
        (point(first)..=point(last), value.trim())
    })
}

#[test]
fn the_tables_are_those_of_the_data_files() {
    let folder = |name| match name {
        0 => include_str!("../tools/reference/shaping-data/IndicSyllabicCategory-Additional.txt"),
        _ => include_str!("../tools/reference/shaping-data/IndicPositionalCategory-Additional.txt"),
    };
    for (at, ranges, names) in [(0, CLUSTER_KINDS, CLUSTER_KIND_NAMES), (1, CLUSTER_SIDES, CLUSTER_SIDE_NAMES)] {
        let mut count = 0;
        for (points, value) in records(folder(at)) {
            for point in points {
                count += 1;
                assert_eq!(crate::text_indic::named(point, ranges, names), Some(value), "{point:x}");
            }
        }
        assert_eq!(ranges.iter().map(|range| range.1 - range.0 + 1).sum::<u32>(), count);
    }
    let listed = include_str!("../tools/reference/shaping-data/IndicShapingInvalidCluster.txt").lines().filter_map(|line| line.split('#').next()?.split_once(';'));
    let mut count = 0;
    for (points, _) in listed {
        let text: Vec<char> = points.split_whitespace().map(|point| char::from_u32(u32::from_str_radix(point, 16).unwrap()).unwrap()).collect();
        count += 1;
        let found = invalid(&text);
        // The start of some, or their end, is listed on its own.
        assert!(found == [text.len() - 1] || text.len() == 3 && (found == [1] || found == [1, 2]), "{points}");
        assert_eq!(invalid(&[&['x'], &text[..], &['x']].concat()), found.iter().map(|at| at + 1).collect::<Vec<_>>());
        assert!(invalid(&[&text[..1], &['\u{34f}'], &text[1..]].concat()).is_empty() || text.len() == 3, "{points}");
    }
    assert_eq!(count, INVALID_CLUSTERS.len());
    assert!(INVALID_CLUSTERS.is_sorted());
}

#[test]
fn every_sign_of_the_scripts_has_a_class() {
    let (mut open, mut single) = (Vec::new(), Vec::new());
    let mut scripts = std::collections::BTreeSet::new();
    for character in ('\u{700}'..='\u{1ffff}').filter(|&character| covers(crate::font_shaping::script(character))) {
        scripts.insert(crate::font_shaping::script(character).unwrap());
        let Letter { class, mark } = letter(character);
        if class == GraphemeJoiner { open.push(character as u32); }
        if class == Single && character.is_alphabetic() { single.push(character as u32); }
        // The data makes a sign that stands alone of one mark, and a letter of
        // the other one.
        assert!(!mark || !matches!(class, Base | Placeholder | Single) || matches!(character, '\u{f7f}' | '\u{16fe4}'), "{character:?}");
    }
    // Mongolian selectors choose a form. The others have no kind in the data:
    // signs of Tibetan astrology, one of Tai Tham, and the vowels of Tai Yo.
    let known = [0xf18, 0xf19, 0xf3e, 0xf3f, 0x180b, 0x180c, 0x180d, 0x180f, 0x1a5a, 0x1e6e3, 0x1e6e6, 0x1e6ee, 0x1e6ef, 0x1e6f5];
    assert_eq!(open, known);
    // Letters of these scripts can have signs.
    for script in [b"tibt", b"cakm", b"lana", b"mong", b"nkoo", b"adlm", b"rohg", b"plrd", b"hmnp", b"khar", b"limb", b"cham", b"zanb", b"tutg"] {
        assert!(scripts.contains(script), "{script:?}");
        let alone = single.iter().filter(|&&code| crate::font_shaping::script(char::from_u32(code).unwrap()) == Some(*script)).count();
        assert!(alone <= if script == b"plrd" { 14 } else { 3 }, "{script:?} {alone}");
    }
    assert_eq!(scripts.len(), 88);
}

/// The same for text whose characters have more than 16 bits. The glyphs have
/// their last 16.
fn arranged_as(text: &str, wanted: &str) {
    let short = |text: &str| text.chars().map(|character| char::from_u32(character as u32 & 0xffff).unwrap()).collect::<String>();
    assert_eq!(arranged(text), short(wanted), "{text}");
}

#[test]
fn scripts_with_data_of_their_own_have_their_clusters() {
    for (text, wanted) in [
        // Tibetan: letters below, the sign that makes a vowel long before the
        // vowel, and signs above, in one cluster.
        ("\u{f67}\u{f71}\u{f74}\u{f83}", "\u{f67}\u{f71}\u{f74}\u{f83}"), ("\u{f66}\u{f92}\u{fb2}\u{f74}\u{f56}", "\u{f66}\u{f92}\u{fb2}\u{f74}|\u{f56}"),
        ("\u{f7a}", "\u{25cc}\u{f7a}"),
        // Cham, Chakma and Tai Tham: a vowel in front.
        ("\u{aa06}\u{aa2f}", "\u{aa2f}\u{aa06}"), ("\u{11107}\u{1112c}", "\u{1112c}\u{11107}"), ("\u{1a20}\u{1a6e}", "\u{1a6e}\u{1a20}"),
        // Chakma: a letter below another one.
        ("\u{1111f}\u{11133}\u{11126}\u{1112c}", "\u{1111f}\u{11133}\u{1112c}\u{11126}"),
        // Miao, NKo, Adlam and Mongolian have letters without categories in Unicode.
        ("\u{16f00}\u{16f58}\u{16f90}", "\u{16f00}\u{16f58}\u{16f90}"), ("\u{7de}\u{7ca}\u{7f2}\u{7eb}", "\u{7de}|\u{7ca}\u{7f2}\u{7eb}"),
        ("\u{1e900}\u{1e944}", "\u{1e900}\u{1e944}"), ("\u{1820}\u{180b}\u{1820}", "\u{1820}\u{180b}|\u{1820}"),
        // Hieroglyphs that are joined, and in brackets.
        ("\u{132aa}\u{13430}\u{133cf}\u{1328b}", "\u{132aa}\u{13430}\u{133cf}|\u{1328b}"), ("[\u{131cb}\u{13440}]", "[\u{131cb}\u{13440}]"),
        // Balinese signs of music.
        ("\u{1b61}\u{1b6b}\u{1b61}", "\u{1b61}\u{1b6b}|\u{1b61}"),
    ] { arranged_as(text, wanted); }
}

#[test]
fn a_vowel_with_a_sign_that_looks_like_another_one_has_a_circle() {
    for (text, wanted) in [
        ("\u{d91}\u{dca}", "\u{d91}|\u{25cc}\u{dca}"), ("\u{d85}\u{dcf}\u{d9a}", "\u{d85}|\u{25cc}\u{dcf}|\u{d9a}"), ("\u{d9a}\u{dcf}", "\u{d9a}\u{dcf}"),
        // The second sign has two parts, and one of them goes in front.
        ("\u{d91}\u{dda}", "\u{d91}|\u{dd9}\u{25cc}\u{dca}"), ("\u{ddc}\u{dcf}", "\u{dd9}\u{25cc}\u{dcf}|\u{25cc}\u{dcf}"),
        ("\u{11481}\u{114b0}", "\u{11481}|\u{25cc}\u{114b0}"), ("\u{11600}\u{11639}", "\u{11600}|\u{25cc}\u{11639}"),
        // A joiner for graphemes between them says that this is meant.
        ("\u{d85}\u{34f}\u{dcf}", "\u{d85}\u{34f}\u{dcf}"),
    ] { arranged_as(text, wanted); }
}

#[test]
fn features_have_their_stages() {
    let names = |forms: &[Feature]| stages(forms, 1, 2).iter().map(|stage| stage.iter().map(|(tag, _)| std::str::from_utf8(tag).unwrap()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    let first = ["rvrn", "locl ccmp nukt akhn", "rphf", "pref", "rkrf abvf blwf half pstf vatu cjct"];
    let last = "abvs blws calt haln pres psts rclt rlig liga clig";
    assert_eq!(names(&[]), [&first[..], &[last]].concat());
    assert_eq!(names(&[(*b"isol", 4), (*b"fina", 8)]), [&first[..], &["isol", "fina", last]].concat());
}
