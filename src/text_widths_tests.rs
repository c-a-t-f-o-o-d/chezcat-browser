//! Kerning and spaces of letters and signs that are equally wide.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/featurelist
use super::*;
use crate::font::layout::tests::{build, cover, Item::{Part, N}, Lookup};

/// Brackets, a comma, a middle dot, an ideograph, and three kana.
const LETTERS: [(u32, u32); 9] = [(0x3000, 1), (0x300c, 2), (0x300d, 3), (0x3001, 4), (0x30fb, 6), (0x6f22, 7), (0x30a2, 2), (0x30ce, 3), (0x30ab, 7)];
/// Another place and width, or height, for some glyphs.
fn moved(glyphs: &[u16], values: [i16; 4]) -> Vec<u8> {
    build([N(1), Part(cover(glyphs)), N(15)].into_iter().chain(values.map(|value| N(value as u16))).collect())
}
/// A change of the first glyph before another one, of its width and height.
fn pair(first: u16, second: u16, value: i16) -> Vec<u8> {
    let set = build(vec![N(1), N(second), N(value as u16), N(value as u16)]);
    build(vec![N(1), Part(cover(&[first])), N(12), N(0), N(1), Part(set)])
}
fn with(features: &[(&Tag, Lookup)]) -> FontSpec { in_script(b"DFLT", features) }
fn in_script(script: &Tag, features: &[(&Tag, Lookup)]) -> FontSpec {
    let mut sorted: Vec<_> = features.iter().collect();
    sorted.sort_by_key(|feature| feature.0);
    let numbers: Vec<[u16; 1]> = (0..sorted.len() as u16).map(|at| [at]).collect();
    let names: Vec<(&Tag, &[u16])> = sorted.iter().zip(&numbers).map(|(feature, number)| (feature.0, &number[..])).collect();
    let lookups = sorted.iter().map(|feature| feature.1.clone()).collect();
    font_of(&[("Even", fixture_font_with(&LETTERS, vec![(*b"GPOS", table(script, &names, lookups))]))])
}
fn asking(font: &FontSpec, features: &[(&Tag, u32)]) -> FontSpec {
    let settings = crate::css::FontSettings { features: features.iter().map(|&(tag, value)| (*tag, value)).collect(), ..Default::default() };
    font.clone().with_settings(Some(Arc::new(settings)))
}
/// What the rules add to the width of each glyph, or to its height, in
/// thousandths, and how far they move it.
fn added(font: &FontSpec, text: &str, stance: Stance) -> Vec<[i32; 2]> {
    let characters: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for run in font.clone().with_stance(stance).runs(&characters, [false; 2]) {
        // Without rules, characters keep their widths.
        let (Some(word), face) = (run.word, run.face.unwrap()) else { out.extend((run.first..run.end).map(|_| [0; 2])); continue };
        let mut start = 0.0;
        for (at, glyph) in word.glyphs.iter().enumerate() {
            let round = |value: f32| (value * 1000.0).round() as i32;
            let own = face.font.advance_units(glyph.glyph) / face.font.units() as f32;
            let width = word.edges[at] - start;
            out.push(if stance == Stance::Upright { [round(glyph.down), round(glyph.y)] } else { [round(width - own), round(glyph.x - start)] });
            start = word.edges[at];
        }
    }
    out
}
fn sizes(font: &FontSpec, text: &str, stance: Stance) -> Vec<i32> { added(font, text, stance).iter().map(|part| part[0]).collect() }
const STANCES: [(Stance, [&Tag; 5]); 2] = [(Stance::Level, [b"kern", b"palt", b"apkn", b"chws", b"halt"]), (Stance::Upright, [b"vkrn", b"vpal", b"vapk", b"vchw", b"vhal"])];

/// Halves of the brackets, and of a comma that leaves its second half empty or
/// stands in the middle.
fn halves(tag: &Tag, upright: bool, middle: bool) -> (&Tag, Lookup) {
    let value = |place: i16| if upright { [0, -place, 0, -30] } else { [place, 0, -30, 0] };
    (tag, lookup(1, 0, vec![moved(&[2], value(-300)), moved(&[3], value(0)), moved(&[4], value(if middle { -150 } else { 0 }))]))
}

#[test]
fn signs_next_to_each_other_share_their_empty_halves() {
    for (stance, [_, _, _, _, half]) in STANCES {
        let upright = stance == Stance::Upright;
        for (middle, text, expected) in [
            (false, "漢「漢」漢", vec![0; 5]), (false, "「「", vec![0, -30]), (false, "」」", vec![-30, 0]), (false, "」「", vec![0, -30]), (false, "・「", vec![0, -30]),
            (false, "」・", vec![-30, 0]), (false, "」、", vec![-30, 0]), (false, "、」", vec![-30, 0]), (false, "、「", vec![0, -30]), (false, "「漢」", vec![0; 3]), (false, "」　「", vec![-30, 0, -30]),
            (true, "」、", vec![-30, 0]), (true, "、」", vec![0, 0]), (true, "、「", vec![0, -30]), (false, "漢」、「漢", vec![0, -30, 0, -30, 0]),
        ] {
            let font = with(&[halves(half, upright, middle)]);
            assert_eq!(sizes(&font, text, stance), expected, "{text} {stance:?} {middle}");
            // A sign that opens goes to the start of what is left of it.
            for (part, (character, size)) in added(&font, text, stance).iter().zip(text.chars().zip(&expected)) {
                assert_eq!(part[1], if character != '「' || *size == 0 { 0 } else if upright { 300 } else { -300 }, "{text} {stance:?}");
            }
            // A font without the feature keeps its widths.
            assert_eq!(sizes(&with(&[]), text, stance), vec![0; expected.len()], "{text}");
        }
    }
}

#[test]
fn rules_for_neighbors_come_before_halves_and_only_one_applies() {
    for (stance, [kern, _, _, contextual, half]) in STANCES {
        let upright = stance == Stance::Upright;
        let close = |tag, value| (tag, lookup(2, 0, vec![pair(3, 2, value)]));
        let text = "」「漢";
        let both = with(&[halves(half, upright, false), close(contextual, -40), close(kern, -5)]);
        let halved = with(&[halves(half, upright, false), close(kern, -5)]);
        // Kerning would take away the same space again.
        assert_eq!(sizes(&both, text, stance), [-40, 0, 0], "{stance:?}");
        assert_eq!(sizes(&halved, text, stance), [0, -30, 0], "{stance:?}");
        // Without signs that change, kerning stays.
        let plain = with(&[halves(half, upright, false), (kern, lookup(2, 0, vec![pair(2, 7, -5)]))]);
        assert_eq!(sizes(&plain, "「漢", stance), [-5, 0], "{stance:?}");
        // The page has the first word.
        for (features, wide) in [([(contextual, 0)], [-5, 0, 0]), ([(kern, 1)], [-5, 0, 0]), ([(kern, 0)], [-40, 0, 0]), ([(contextual, 1)], [-40, 0, 0]), ([(half, 0)], [-40, 0, 0])] {
            assert_eq!(sizes(&asking(&both, &features), text, stance), wide, "{features:?}");
        }
        assert_eq!(sizes(&asking(&halved, &[(half, 0)]), text, stance), [-5, 0, 0], "{stance:?}");
    }
    // Halves for all signs are the only change then.
    let font = with(&[halves(b"halt", false, false), (b"chws", lookup(2, 0, vec![pair(3, 2, -40)])), (b"kern", lookup(2, 0, vec![pair(3, 2, -5)]))]);
    assert_eq!(sizes(&asking(&font, &[(b"halt", 1)]), "漢」「漢", Stance::Level), [0, -30, -30, 0]);
}

#[test]
fn letters_of_equal_width_are_not_kerned() {
    for (stance, [kern, proportional, companion, ..]) in STANCES {
        let text = "アノカノ";
        let kerned = || (kern, lookup(2, 0, vec![pair(2, 3, -5), pair(7, 3, -6)]));
        let narrow = |glyphs: &[u16]| (proportional, lookup(1, 0, vec![moved(glyphs, if stance == Stance::Upright { [0, 0, 0, -20] } else { [0, 0, -20, 0] })]));
        let own = || (companion, lookup(2, 0, vec![pair(2, 3, -7)]));
        for (font, asked, expected) in [
            // Without other widths, kerning is as usual.
            (with(&[kerned()]), None, [-5, 0, -6, 0]),
            // One covered glyph is enough to leave a pair alone.
            (with(&[kerned(), narrow(&[2])]), None, [0, 0, -6, 0]),
            (with(&[kerned(), narrow(&[3])]), None, [0; 4]),
            (with(&[kerned(), narrow(&[2])]), Some((proportional, 1)), [-25, 0, -6, 0]),
            (with(&[kerned(), narrow(&[2])]), Some((proportional, 0)), [0, 0, -6, 0]),
            // The page can ask for it.
            (with(&[kerned(), narrow(&[2])]), Some((kern, 1)), [-5, 0, -6, 0]),
            (with(&[kerned(), narrow(&[2])]), Some((kern, 0)), [0; 4]),
            // A font with kerning of its own for the other widths means the
            // usual one for all glyphs.
            (with(&[kerned(), narrow(&[2]), own()]), None, [-5, 0, -6, 0]),
            (with(&[kerned(), narrow(&[2]), own()]), Some((proportional, 1)), [-32, 0, -6, 0]),
            (with(&[kerned(), narrow(&[2]), own()]), Some((proportional, 0)), [-5, 0, -6, 0]),
            (with(&[kerned(), narrow(&[2]), own()]), Some((companion, 1)), [-5, 0, -6, 0]),
            // It needs the other widths in the font too.
            (with(&[kerned(), own()]), Some((proportional, 1)), [-5, 0, -6, 0]),
        ] {
            let font = asked.map_or(font.clone(), |asked| asking(&font, &[asked]));
            assert_eq!(sizes(&font, text, stance), expected, "{asked:?} {stance:?}");
        }
        let font = with(&[kerned(), narrow(&[2]), own()]);
        assert_eq!(sizes(&asking(&font, &[(proportional, 1), (companion, 0)]), text, stance), [-25, 0, -6, 0]);
        assert_eq!(sizes(&asking(&font, &[(proportional, 1), (kern, 0)]), text, stance), [-27, 0, 0, 0]);
    }
}

#[test]
fn fixed_widths_have_no_kerning_unless_the_page_asks() {
    let font = with(&[(b"kern", lookup(2, 0, vec![pair(2, 3, -5)]))]);
    for tag in [b"fwid", b"hwid", b"qwid", b"twid", b"tnum", b"halt", b"chws"] {
        assert_eq!(sizes(&asking(&font, &[(tag, 1)]), "アノ", Stance::Level), [0, 0]);
        assert_eq!(sizes(&asking(&font, &[(tag, 1), (b"kern", 1)]), "アノ", Stance::Level), [-5, 0]);
        assert_eq!(sizes(&asking(&font, &[(tag, 0)]), "アノ", Stance::Level), [-5, 0]);
        // Latin letters keep theirs.
        assert_eq!(sizes(&asking(&font, &[(tag, 1)]), "AV", Stance::Level), [-5, 0]);
    }
    for tag in [b"pwid", b"pkna"] { assert_eq!(sizes(&asking(&font, &[(tag, 1)]), "アノ", Stance::Level), [-5, 0]); }
    // Features for one stance do nothing in the other.
    let other = with(&[(b"vkrn", lookup(2, 0, vec![pair(2, 3, -5)])), (b"vpal", lookup(1, 0, vec![moved(&[2], [0, 0, -9, -9])]))]);
    assert_eq!(sizes(&asking(&other, &[(b"vkrn", 1), (b"vpal", 1)]), "アノ", Stance::Level), [0, 0]);
}

#[test]
fn signs_between_letters_of_all_scripts_are_fitted() {
    // The font knows the signs only with kana.
    for script in [b"kana", b"hani", b"DFLT"] {
        let font = in_script(script, &[halves(b"halt", false, false), (b"kern", lookup(2, 0, vec![pair(2, 3, -5)]))]);
        for text in ["」「", "「A」「V」、「", "A」「V"] {
            let expected: Vec<i32> = { let all: Vec<char> = text.chars().collect(); (0..all.len()).map(|at| match all[at] {
                '「' if at > 0 && matches!(all[at - 1], '」' | '、') => -30, '」' if matches!(all.get(at + 1), Some('、')) => -30, _ => 0 }).collect() };
            assert_eq!(sizes(&font, text, Stance::Level), expected, "{text} {script:?}");
        }
    }
}

#[test]
fn a_sign_at_the_end_of_a_line_has_its_full_width() {
    let font = with(&[(b"chws", lookup(2, 0, vec![pair(3, 2, -300)])), (b"palt", lookup(1, 0, vec![moved(&[7], [0, 0, -100, 0])]))]);
    let ends = |font: &FontSpec, text: &str| {
        let text: Vec<char> = text.chars().collect();
        let word = font.runs(&text, [false; 2])[0].word.clone().unwrap();
        word.free.iter().map(|&end| (end * 1000.0).round() as i32).collect::<Vec<_>>()
    };
    assert_eq!(ends(&font, "」「"), [680, 1060]);
    // A width that the page asks for stays there.
    assert_eq!(ends(&asking(&font, &[(b"palt", 1)]), "漢漢"), [600, 1200]);
}

#[test]
fn long_text_is_not_divided_between_two_signs() {
    let font = with(&[(b"chws", lookup(2, 0, vec![pair(3, 2, -300)]))]);
    for before in 28..36 {
        let text = "漢".repeat(before) + "」「漢";
        assert_eq!(font.measure(&text), (before as i32 + 1) * 70 + 68 + 38, "{before}");
        assert_eq!(font.shape(&text).x(before + 1), before as i32 * 70 + 38, "{before}");
    }
}

#[test]
fn the_older_kerning_table_follows_the_same_rules() {
    // It has the first two glyphs, 80 closer.
    let narrow = || (b"palt", lookup(1, 0, vec![moved(&[3], [0, 0, -20, 0])]));
    for (font, text, expected) in [
        (with(&[halves(b"halt", false, false)]), "「」", vec![-80, 0]), (with(&[halves(b"halt", false, false)]), "「」、", vec![0, -30, 0]),
        (with(&[(b"chws", lookup(2, 0, vec![pair(3, 2, -40)]))]), "「」「", vec![0, -40, 0]),
        (with(&[narrow()]), "アノ", vec![0, 0]), (asking(&with(&[narrow()]), &[(b"palt", 1)]), "アノ", vec![-80, -20]), (asking(&with(&[narrow()]), &[(b"kern", 1)]), "アノ", vec![-80, 0]),
        (asking(&with(&[narrow()]), &[(b"kern", 0), (b"palt", 1)]), "アノ", vec![0, -20]), (with(&[(b"palt", lookup(1, 0, vec![moved(&[7], [0, 0, -20, 0])]))]), "アノ", vec![-80, 0]),
    ] {
        let plain: f32 = text.chars().map(|character| with(&[]).measure(&character.to_string())).sum::<i32>() as f32;
        assert_eq!(font.measure(text) as f32 - plain, expected.iter().sum::<i32>() as f32 / 10.0, "{text}");
    }
    // Text below each other does not use it.
    assert_eq!(sizes(&with(&[(b"vpal", lookup(1, 0, vec![moved(&[7], [0, 0, 0, -20])]))]), "アノ", Stance::Upright), [0, 0]);
}
