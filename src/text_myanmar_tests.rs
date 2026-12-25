use super::*;

/// The characters of a text in the order of their glyphs, with a line between
/// clusters, for a font that has every character.
fn arranged(text: &str) -> String {
    let text: Vec<char> = text.chars().collect();
    let mut run: Vec<Slot> = text.iter().enumerate().map(|(cluster, &character)| {
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster) = (character as u16, cluster);
        slot
    }).collect();
    arrange(&mut run, &text, &|character| character as u16);
    assert!(run.is_sorted_by_key(|slot| slot.cluster) && run.len() >= text.len());
    run.chunk_by(|a, b| a.part.syllable == b.part.syllable).map(|cluster| cluster.iter().map(|slot| format!("{:x}", slot.glyph)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" | ")
}

fn check(cases: &[(&str, &str)]) {
    for (text, wanted) in cases {
        let text: String = text.split(' ').map(|code| char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap()).collect();
        assert_eq!(arranged(&text), *wanted, "{text:?}");
    }
}

#[test]
fn signs_change_their_places_before_the_font_forms_anything() {
    check(&[
        // The example of the published rules.
        ("1004 103a 1039 1000 1039 1000 103b 103c 103d 1031 1031 102d 102f 1036 102c 1036", "1031 1031 103c 1000 1004 103a 1039 1039 1000 103b 103d 102d 1036 102f 102c 1036"),
        ("1000 1031", "1031 1000"), ("1000 103c 1031", "1031 103c 1000"), ("1000 102f 1030 1036", "1000 1036 102f 1030"), ("1000 1036 1037", "1000 1036 1037"),
        ("101b 103a 1039 1000 fe00 102d", "1000 fe00 101b 103a 1039 102d"),
    ]);
}

#[test]
fn clusters_end_where_the_grammar_does() {
    check(&[
        ("1019 103c 1014 103a 1019 102c", "103c 1019 | 1014 103a | 1019 102c"),
        ("1000 1039 1041", "1000 1039 | 1041"), ("1000 1039 1021 1039", "1000 1039 1021 1039"),
        ("1000 103d 103a 103e", "1000 103d 103a | 25cc 103e"), ("1000 103d 103e 103a", "1000 103d 103e 103a"),
        ("1000 102b 103e 103a 102d 1036 1037 103a 102c", "1000 102b 103e 103a 102d 1036 1037 103a 102c"),
        ("1000 1063 1036 1037 103a 1064 103a 1036 1038 1038 200d 1000", "1000 1063 1036 1037 103a 1064 103a 1036 1038 1038 200d | 1000"),
        ("104a 104b 1040 20 1041 102d", "104a | 104b | 1040 | 20 | 1041 102d"),
    ]);
    let long: Vec<char> = "\u{1000}".chars().chain("\u{1038}".repeat(60).chars()).collect();
    assert_eq!((cluster(&long), cluster(&[])), ((MAX_CLUSTER, None), (0, None)));
}

#[test]
fn signs_without_a_letter_stand_on_a_circle() {
    check(&[
        ("1031", "1031 25cc"), ("25cc 1031", "1031 25cc"), ("102d 102d", "25cc 102d | 25cc 102d"), ("1000 102f 102d", "1000 102f | 25cc 102d"),
        ("1004 103a 1039", "25cc 1004 103a 1039"), ("1004 103a 1039 1031", "25cc 1004 103a 1039 | 1031 25cc"), ("200d 1000", "200d | 1000"),
    ]);
}

#[test]
fn every_text_ends_with_all_of_its_characters() {
    let all: Vec<char> = "ကင်္ျြွှေိုာံ့ၣး၁၀၊\u{200d}\u{fe00}a".chars().collect();
    let mut seed = 5usize;
    for _ in 0..20_000 {
        let text: String = (0..10).map(|_| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); all[(seed >> 33) % all.len()] }).collect();
        let (mut before, mut after): (Vec<char>, Vec<char>) = (text.chars().collect(), Vec::new());
        after.extend(arranged(&text).split([' ', '|']).filter(|code| !code.is_empty() && *code != "25cc").map(|code| char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap()));
        before.sort_unstable();
        after.sort_unstable();
        assert_eq!(before, after, "{text:?}");
    }
}
