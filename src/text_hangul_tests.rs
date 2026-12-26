use super::*;

/// The characters of a text in the order of their glyphs, with a line between
/// syllables, and the feature of each letter behind it.
fn arranged(text: &str, ruled: bool, missing: &str, wide: bool) -> String {
    let text: Vec<char> = text.chars().collect();
    let glyph = |character: char| if missing.contains(character) { 0 } else { character as u16 };
    let mut run: Vec<Slot> = text.iter().enumerate().map(|(cluster, &character)| {
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster, slot.features) = (glyph(character), cluster, 1);
        slot
    }).collect();
    arrange(&mut run, &text, ruled, &glyph, &|_| if wide { 500.0 } else { 0.0 });
    assert!(run.is_sorted_by_key(|slot| slot.cluster));
    let mut out = String::new();
    for (at, slot) in run.iter().enumerate() {
        if at > 0 && slot.part.syllable != run[at - 1].part.syllable { out.push('|'); }
        out.push(char::from_u32(slot.glyph.into()).unwrap());
        out.push_str(match slot.features { 1 => "", 5 => "l", 9 => "v", 17 => "t", _ => "?" });
    }
    between(RUN, &mut run);
    assert!(run.iter().all(|slot| slot.part.syllable == 0));
    out
}
fn old(text: &str) -> String { arranged(text, true, "", false) }

#[test]
fn old_syllables_have_the_features_of_their_letters() {
    // Several letters of a kind belong together.
    assert_eq!(old("\u{1112}\u{119e}\u{11ab}"), "\u{1112}l\u{119e}v\u{11ab}t");
    assert_eq!(old("\u{1100}\u{1103}\u{1161}\u{1173}\u{11a8}\u{11ba}"), "\u{1100}l\u{1103}l\u{1161}v\u{1173}v\u{11a8}t\u{11ba}t");
    assert_eq!(old("\u{1112}\u{119e}\u{1102}\u{119e}"), "\u{1112}l\u{119e}v|\u{1102}l\u{119e}v");
    assert_eq!(old("\u{a960}\u{d7b0}\u{d7cb}"), "\u{a960}l\u{d7b0}v\u{d7cb}t");
}

#[test]
fn incomplete_syllables_have_fillers() {
    assert_eq!(old("\u{1100}"), "\u{1100}l\u{1160}v");
    assert_eq!(old("\u{1161}\u{11a8}"), "\u{115f}l\u{1161}v\u{11a8}t");
    assert_eq!(old("\u{11a8}"), "\u{115f}l\u{1160}v\u{11a8}t");
    // Those of the text count, and a font need not have them.
    assert_eq!(old("\u{115f}\u{1160}\u{11a8}"), "\u{115f}l\u{1160}v\u{11a8}t");
    assert_eq!(arranged("\u{1161}", true, "\u{115f}\u{1160}", false), "\u{1161}v");
}

#[test]
fn modern_syllables_stay_whole_without_old_letters() {
    assert_eq!(old("\u{d55c}\u{ae00}a"), "\u{d55c}|\u{ae00}|a");
    // A last consonant that no modern syllable has divides it again.
    assert_eq!(old("\u{ac00}\u{11f0}"), "\u{1100}l\u{1161}v\u{11f0}t");
    assert_eq!(old("\u{ac01}\u{11f0}"), "\u{1100}l\u{1161}v\u{11a8}t\u{11f0}t");
    for (ruled, missing) in [(false, ""), (true, "\u{1161}")] {
        assert_eq!(arranged("\u{ac00}\u{11f0}", ruled, missing, false), "\u{ac00}\u{11f0}");
    }
    // Without rules nothing is added.
    assert_eq!(arranged("\u{1112}\u{119e}\u{1161}", false, "", false), "\u{1112}\u{119e}\u{1161}");
}

#[test]
fn tone_marks_stand_in_front_if_they_take_room() {
    for (wide, wanted) in [(true, "\u{302e}\u{ac00}|\u{302f}\u{1112}l\u{119e}v|\u{302e}\u{25cc}"), (false, "\u{ac00}\u{302e}|\u{1112}l\u{119e}v\u{302f}|\u{25cc}\u{302e}")] {
        let text = "\u{ac00}\u{302e}\u{1112}\u{119e}\u{302f}";
        let lone = arranged("\u{302e}", true, "", wide);
        assert_eq!(format!("{}|{lone}", arranged(text, true, "", wide)), wanted);
    }
    assert_eq!(arranged("\u{302e}", true, "\u{25cc}", true), "\u{302e}");
    assert!(toned(&['\u{ac00}', '\u{302f}']) && !toned(&['\u{ac00}']));
    assert!(whole(&['\u{1112}', '\u{119e}']) && !whole(&['a']) && !whole(&[]));
}
