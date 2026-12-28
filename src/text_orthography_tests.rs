//! Scripts that need no order of their own: their ligatures, joiners, marks
//! and directions in fonts with and without rules for them.
use super::*;

type Rules = Vec<([u8; 4], Vec<u8>)>;

/// A font with the first letters as glyphs 2, 3, 4 and 6, marks as 5, and a
/// glyph 7 that rules can show.
fn font(text: &str, rules: Rules) -> (FontSpec, Vec<(char, u16)>) {
    let mut map: Vec<(char, u16)> = Vec::new();
    let mut letters = [2, 3, 4, 6].into_iter();
    for character in text.chars().filter(|&character| character != '\u{200c}') {
        if map.iter().any(|entry| entry.0 == character) { continue; }
        let glyph = if crate::bidi::mark(character) { 5 } else { letters.next().unwrap() };
        map.push((character, glyph));
    }
    let numbers: Vec<(u32, u32)> = map.iter().map(|&(character, glyph)| (character as u32, glyph.into())).collect();
    (font_of(&[("Old", fixture_font_with(&numbers, rules))]), map)
}

fn glyph(map: &[(char, u16)], character: char) -> u16 { map.iter().find(|entry| entry.0 == character).unwrap().1 }
fn rtl(text: &str) -> bool { crate::bidi::begins_right_to_left(&text.chars().collect::<Vec<_>>()) }

/// One glyph for a sequence.
fn whole(tag: &[u8; 4], feature: &[u8; 4], sequence: &[u16]) -> Rules {
    vec![(*b"GSUB", table(tag, &[(feature, &[0])], vec![lookup(4, 0, vec![ligatures(&[(sequence[0], &[(&sequence[1..], 7)])])])]))]
}

/// Glyphs in the order of the text, each with its first character and their
/// number.
fn parts(shape: &Shape) -> Vec<(u16, usize, usize)> {
    let mut all: Vec<_> = shape.glyphs.iter().map(|glyph| (glyph.id, glyph.first, glyph.count)).collect();
    all.sort_by_key(|part| part.1);
    all
}

#[test]
fn ligatures_of_old_scripts_come_from_the_font_and_stop_at_a_non_joiner() {
    for (tag, sequences) in [
        (b"avst", ["\u{10b31}\u{10b00}", "\u{10b31}\u{10b17}", "\u{10b31}\u{10b19}", "\u{10b00}\u{10b35}"].as_slice()),
        (b"prti", &["\u{10b42}\u{10b45}", "\u{10b47}\u{10b45}", "\u{10b49}\u{10b45}", "\u{10b4d}\u{10b45}", "\u{10b4f}\u{10b4b}", "\u{10b53}\u{10b45}", "\u{10b55}\u{10b45}", "\u{10b4d}\u{10b4d}", "\u{10b4d}\u{10b43}"]),
        (b"phli", &["\u{10b61}\u{10b62}"]), (b"hatr", &["\u{108e1}\u{108e2}"]), (b"nbat", &["\u{10881}\u{10883}"]), (b"palm", &["\u{10861}\u{10862}"]),
        (b"hung", &["\u{10c80}\u{10c81}"]), (b"merc", &["\u{109a6}\u{109a2}"]), (b"linb", &["\u{10000}\u{10001}"]), (b"olck", &["\u{1c5c}\u{1c7d}"]),
        (b"lisu", &["\u{a4f8}\u{a4fc}", "\u{a4f9}\u{a4fd}", "\u{a4fa}\u{a4fc}", "\u{a4fb}\u{a4fd}"]),
    ] {
        for text in sequences {
            let letters: Vec<char> = text.chars().collect();
            let (plain, map) = font(text, Vec::new());
            let ids: Vec<u16> = letters.iter().map(|&letter| glyph(&map, letter)).collect();
            let from_right = !matches!(tag, b"linb" | b"olck" | b"lisu");
            assert_eq!(rtl(text), from_right, "{text:?}");
            let shape = |font: &FontSpec, text: &str| font.clone().with_right_to_left(from_right).shape(text);
            let apart = vec![(ids[0], 0, 1), (ids[1], 1, 1)];
            for feature in [b"liga", b"calt", b"ccmp"] {
                let (ruled, _) = font(text, whole(tag, feature, &ids));
                let one = shape(&ruled, text);
                assert_eq!(parts(&one), [(7, 0, 2)], "{text:?}");
                // Each letter keeps a place of its own.
                let edges = [0, 1, 2].map(|at| one.along(at));
                assert!(edges[0] == 0 && edges[0] < edges[1] && edges[1] < edges[2], "{text:?} {edges:?}");
                let stopped = format!("{}\u{200c}{}", letters[0], letters[1]);
                assert_eq!(parts(&shape(&ruled, &stopped)), [(ids[0], 0, 1), (ids[1], 2, 1)], "{text:?}");
            }
            // Without rules, or with those of another script, nothing changes.
            assert_eq!(parts(&shape(&plain, text)), apart, "{text:?}");
            assert_eq!(parts(&shape(&font(text, whole(b"goth", b"liga", &ids)).0, text)), apart, "{text:?}");
            // The rules of one font do not reach the letters of another.
            let numbers: Vec<(u32, u32)> = map.iter().map(|&(letter, glyph)| (letter as u32, glyph.into())).collect();
            let two = font_of(&[("First", fixture_font_with(&numbers[..1], whole(tag, b"liga", &ids))), ("Second", fixture_font_with(&numbers, Vec::new()))]);
            if ids[0] != ids[1] { assert_eq!(parts(&shape(&two, text)), apart, "{text:?}"); }
        }
    }
}

#[test]
fn a_joiner_asks_for_a_ligature() {
    // Old Turkic, doubled letters of Warang Citi, and Ethiopic.
    for (tag, text) in [(b"orkh", "\u{10c32}\u{200d}\u{10c03}"), (b"wara", "\u{118c2}\u{200d}\u{118c2}"), (b"ethi", "\u{1200}\u{200d}\u{1201}")] {
        let letters: Vec<char> = text.chars().collect();
        let (_, map) = font(text, Vec::new());
        let ids: Vec<u16> = letters.iter().map(|&letter| glyph(&map, letter)).collect();
        let ruled = font(text, whole(tag, b"liga", &ids)).0.with_right_to_left(rtl(text));
        assert_eq!(parts(&ruled.shape(text)), [(7, 0, 3)], "{text:?}");
        // Without the joiner the letters stay apart.
        let without: String = [letters[0], letters[2]].iter().collect();
        assert_eq!(parts(&ruled.shape(&without)), [(ids[0], 0, 1), (ids[2], 1, 1)], "{text:?}");
        // A font without the ligature shows both letters and no joiner.
        let plain = font(text, Vec::new()).0.with_right_to_left(rtl(text));
        let shown: Vec<_> = parts(&plain.shape(text)).into_iter().filter(|part| part.1 != 1).collect();
        assert_eq!(shown, [(ids[0], 0, 1), (ids[2], 2, 1)], "{text:?}");
        assert_eq!(plain.measure(text), plain.measure(&without), "{text:?}");
    }
}

#[test]
fn marks_of_small_scripts_stand_where_the_font_wants_them() {
    for (tag, text) in [
        (b"samr", "\u{814}\u{81c}"), (b"samr", "\u{814}\u{82c}"), (b"samr", "\u{814}\u{81b}"), (b"aghb", "\u{10531}\u{304}"), (b"aghb", "\u{10531}\u{331}"),
        (b"aghb", "\u{10531}\u{35e}"), (b"copt", "\u{2c81}\u{305}"), (b"copt", "\u{2c81}\u{fe26}"), (b"copt", "\u{2c81}\u{2cef}"), (b"elba", "\u{10500}\u{301}"),
        (b"glag", "\u{2c30}\u{1e001}"), (b"glag", "\u{2c30}\u{483}"), (b"goth", "\u{10339}\u{308}"), (b"goth", "\u{10330}\u{304}"), (b"goth", "\u{10330}\u{331}"),
        (b"perm", "\u{10350}\u{10376}"), (b"perm", "\u{10350}\u{1037a}"), (b"perm", "\u{10350}\u{483}"), (b"bamu", "\u{a6a0}\u{a6f0}"), (b"bamu", "\u{a6a0}\u{a6f1}"),
        (b"bass", "\u{16ae6}\u{16af0}"), (b"bass", "\u{16ae6}\u{16af4}"), (b"osge", "\u{104b0}\u{301}"), (b"osge", "\u{104b0}\u{304}"), (b"osge", "\u{104b0}\u{358}"),
        (b"mend", "\u{1e8c7}\u{1e8d0}"), (b"mend", "\u{1e8c8}\u{1e8d1}"), (b"ethi", "\u{1200}\u{135f}"), (b"kana", "\u{30a2}\u{3099}"),
    ] {
        let from_right = matches!(tag, b"samr" | b"mend");
        assert_eq!(rtl(text), from_right, "{text:?}");
        let anchors = |place: [i16; 2]| vec![(*b"GPOS", table(tag, &[(b"mark", &[0])], vec![lookup(4, 0, vec![marks_on(&[(5, [350, 740])], &[(2, place)])])]))];
        let at = |rules: Rules| {
            let shape = font(text, rules).0.with_right_to_left(from_right).shape(text);
            assert_eq!(parts(&shape).iter().map(|part| part.0).collect::<Vec<_>>(), [2, 5], "{text:?}");
            // The mark is part of its letter for the reader.
            assert_eq!([shape.along(1), shape.along(2)], [shape.width(); 2], "{text:?}");
            let [letter, mark] = [2, 5].map(|id| shape.glyphs.iter().find(|glyph| glyph.id == id).unwrap());
            (shape.left(mark) - shape.left(letter), mark.y.round() as i32)
        };
        // The font has 1,000 units, and the text 100 pixels.
        for place in [[340, 700], [90, 900], [250, 200]] {
            assert_eq!(at(anchors(place)), ((i32::from(place[0]) - 350) / 10, (i32::from(place[1]) - 740) / 10), "{text:?}");
        }
        assert_eq!(at(Vec::new()).1, 0, "{text:?}");
    }
}

#[test]
fn text_of_old_scripts_runs_in_its_direction() {
    for text in ["\u{10858}\u{10859}\u{1085b}", "\u{10b31}\u{10b00}\u{10b17}", "\u{108e3}\u{108e1}\u{108e2}", "\u{10a88}\u{10a89}\u{10a9d}", "\u{1090a}\u{1091f}\u{1090b}", "\u{10800}\u{10801}\u{10802}",
        "\u{10c80}\u{10cc0}\u{10c81}", "\u{10920}\u{10921}\u{1093f}", "\u{10a60}\u{10a7d}\u{10a61}", "\u{10896}\u{10881}\u{10882}", "\u{10861}\u{1086e}\u{1086f}", "\u{814}\u{815}\u{81a}", "\u{1e800}\u{1e801}\u{1e802}", "\u{109a0}\u{109a6}\u{109a5}"] {
        let line = font(text, Vec::new()).0.line(text, None);
        let ends: Vec<i32> = (0..=3).map(|at| line.x(at)).collect();
        assert!(ends.windows(2).all(|pair| pair[1] < pair[0]), "{text:?} {ends:?}");
    }
    for text in ["\u{102a0}\u{102a1}\u{102a2}", "\u{10600}\u{10107}\u{10108}", "\u{10000}\u{10080}\u{10107}", "\u{14400}\u{14401}\u{14402}", "\u{10300}\u{10301}\u{10302}", "\u{10980}\u{10981}\u{1099f}",
        "\u{104b0}\u{104b1}\u{104b2}", "\u{16ae6}\u{16ad0}\u{16ad1}", "\u{17000}\u{18800}\u{16fe0}", "\u{a000}\u{a015}\u{a001}", "\u{a500}\u{a60b}\u{a60c}", "\u{1b170}\u{1b171}\u{16fe1}"] {
        let line = font(text, Vec::new()).0.line(text, None);
        let ends: Vec<i32> = (0..=3).map(|at| line.x(at)).collect();
        // The hieroglyphs of Meroe are the only ones from right to left here.
        let from_right = text.starts_with('\u{10980}');
        assert!(ends.windows(2).all(|pair| (pair[1] < pair[0]) == from_right && pair[0] != pair[1]), "{text:?} {ends:?}");
    }
}

/// The columns with ink of a text of one letter.
fn ink(font: &FontSpec, text: &str) -> Vec<u32> {
    let mut canvas = canvas();
    font.shape(text).draw(&mut canvas, 100, 10, 0);
    (0..canvas.width).map(|x| (0..canvas.height).map(|y| 255 - (canvas.pixels[y * canvas.width + x] & 255)).sum()).collect()
}

#[test]
fn letters_of_old_scripts_turn_with_the_direction() {
    let forms = |tag: &[u8; 4], feature: &[u8; 4]| vec![(*b"GSUB", table(tag, &[(feature, &[0])], vec![lookup(1, 0, vec![single(&[(6, 2)])])]))];
    for (tag, letter, turns, usual) in [
        (b"hluw", "\u{14400}", true, false), (b"ital", "\u{10300}", true, false), (b"egyp", "\u{13000}", true, false),
        (b"sarb", "\u{10a60}", true, true), (b"narb", "\u{10a80}", true, true), (b"lydi", "\u{1093f}", true, true),
        (b"lydi", "\u{10920}", false, true), (b"cari", "\u{102a0}", false, false), (b"lina", "\u{10600}", false, false),
    ] {
        let of = |rules| font_of(&[("Old", fixture_font_with(&[(letter.chars().next().unwrap() as u32, 6)], rules))]);
        let plain = of(Vec::new());
        let [own, other] = [usual, !usual].map(|rtl| ink(&plain.clone().with_right_to_left(rtl), letter));
        // The picture is mirrored within its advance.
        let width = plain.measure(letter) as usize;
        let mirror: Vec<u32> = (0..own.len()).map(|x| (200 + width).checked_sub(x + 1).and_then(|x| own.get(x)).copied().unwrap_or(0)).collect();
        assert!(own.iter().any(|ink| *ink > 0) && own != mirror);
        assert_eq!(other, if turns { mirror } else { own }, "{letter:?}");
        for [own, other] in [[b"ltrm", b"rtlm"], [b"ltra", b"rtla"]] {
            let [own, other] = if usual { [other, own] } else { [own, other] };
            let ids = |feature, rtl| {
                let font = of(forms(tag, feature)).with_right_to_left(rtl);
                (numbers(&font.shape(letter)), ink(&font, letter))
            };
            // A form of the font for the direction is drawn as it is.
            assert_eq!(ids(other, !usual), (vec![2], ink(&font("b", Vec::new()).0, "b")), "{letter:?}");
            assert_eq!((ids(other, usual).0, ids(own, !usual).0, ids(own, usual).0), (vec![6], vec![6], vec![2]), "{letter:?}");
        }
    }
    // The partner of a bracket is not turned again.
    let brackets = |feature| {
        let rules = vec![(*b"GSUB", table(b"DFLT", &[(feature, &[0])], vec![lookup(1, 0, vec![single(&[(2, 7), (3, 7), (4, 7)])])]))];
        numbers(&font("()\u{2232}", rules).0.with_right_to_left(true).shape("(\u{2232}"))
    };
    assert_eq!((brackets(b"rtlm"), brackets(b"rtla")), (vec![3, 7], vec![7, 7]));
}

#[test]
fn colored_signs_turn_too() {
    // The sign is a green picture of glyph 6.
    let words = |values: &[u16]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<u8>>();
    let colors = vec![(*b"CPAL", [words(&[0, 1, 1, 1, 0, 14, 0]), vec![0, 255, 0, 255]].concat()), (*b"COLR", words(&[0, 1, 0, 14, 0, 20, 1, 4, 0, 1, 6, 0]))];
    let font = font_of(&[("Colors", fixture_font_with(&[(0x10300, 4)], colors))]);
    let green = |rtl: bool| {
        let mut canvas = canvas();
        let shape = font.clone().with_right_to_left(rtl).shape("\u{10300}");
        shape.draw(&mut canvas, 100, 10, 0);
        let rows: Vec<Vec<u32>> = canvas.pixels.chunks(canvas.width).map(|row| row[100..100 + shape.width() as usize].to_vec()).collect();
        assert!(rows.iter().flatten().any(|pixel| *pixel == 0x00ff00));
        rows
    };
    let mirrored: Vec<Vec<u32>> = green(false).into_iter().map(|row| row.into_iter().rev().collect()).collect();
    assert!(green(true) == mirrored && green(true) != green(false));
}

#[test]
fn letters_against_their_direction_keep_the_rules_of_their_font() {
    let text = "\u{10a60}\u{10a61}";
    let shape = |rtl| parts(&font(text, whole(b"sarb", b"liga", &[2, 3])).0.with_right_to_left(rtl).shape(text));
    assert_eq!((shape(true), shape(false)), (vec![(7, 0, 2)], vec![(7, 0, 2)]));
}

#[test]
fn letters_with_a_tail_stand_closer_and_both_keep_their_place() {
    // Beth of Pahlavi, and sadhe and nun of Parthian.
    for (tag, text) in [(b"phli", "\u{10b61}\u{10b62}"), (b"prti", "\u{10b51}\u{10b42}"), (b"prti", "\u{10b4d}\u{10b42}")] {
        let rules = vec![(*b"GPOS", table(tag, &[(b"kern", &[0])], vec![lookup(2, 0, vec![pairs(2, &[(3, -200)])])]))];
        let [near, far] = [rules, Vec::new()].map(|rules| font(text, rules).0.with_right_to_left(true).shape(text));
        assert_eq!((parts(&near), near.width()), (vec![(2, 0, 1), (3, 1, 1)], far.width() - 20), "{text:?}");
        assert!(near.along(0) < near.along(1) && near.along(1) < near.along(2), "{text:?}");
    }
}

#[test]
fn a_sign_takes_its_fill_and_its_rotation() {
    let text = "\u{1d800}\u{1da9b}\u{1daa1}";
    let map = [(0x1d800, 1), (0x1da9b, 2), (0x1daa1, 3)];
    let shape = |rules| parts(&font_of(&[("Signs", fixture_font_with(&map, rules))]).shape(text));
    assert_eq!(shape(whole(b"sgnw", b"ccmp", &[1, 2, 3])), [(7, 0, 3)]);
    assert_eq!(shape(Vec::new()).iter().map(|part| part.0).collect::<Vec<_>>(), [1, 2, 3]);
    let text: Vec<char> = "\u{1d800}\u{1da9b}\u{1daa1}\u{1d800}".chars().collect();
    assert_eq!(crate::text_graphemes::starts(&text).collect::<Vec<_>>(), [0, 3]);
}

#[test]
fn both_spellings_of_a_voiced_syllable_are_drawn() {
    for (plain, voiced) in [('\u{304b}', '\u{304c}'), ('\u{30ab}', '\u{30ac}'), ('\u{309d}', '\u{309e}')] {
        let parts_of: String = [plain, '\u{3099}'].iter().collect();
        // The font has only the whole syllable, or only its parts.
        let whole = font_of(&[("Whole", fixture_font_with(&[(voiced as u32, 3)], Vec::new()))]);
        let apart = font_of(&[("Parts", fixture_font_with(&[(plain as u32, 1), (0x3099, 5)], Vec::new()))]);
        assert_eq!((ids(&whole.shape(&parts_of)), ids(&apart.shape(&voiced.to_string()))), (vec![3], vec![1, 5]), "{voiced}");
        let shape = whole.shape(&parts_of);
        assert_eq!((shape.len(), shape.along(1), shape.width()), (2, shape.width(), whole.measure(&voiced.to_string())), "{voiced}");
    }
    // The digraph and the signs that repeat or lengthen are signs of their own.
    let signs = "\u{309f}\u{309d}\u{30fc}\u{30fd}";
    assert_eq!(parts(&font(signs, Vec::new()).0.shape(signs)), [(2, 0, 1), (3, 1, 1), (4, 2, 1), (6, 3, 1)]);
}

#[test]
fn pages_give_chinese_characters_the_form_of_their_language() {
    for (own, languages) in [(b"JAN ", ["ja", "ja-JP"]), (b"KOR ", ["ko", "ko-KR"]), (b"ZHS ", ["zh-Hans", "zh-CN"]), (b"ZHT ", ["zh-Hant", "zh-TW"])] {
        let rules = vec![(*b"GSUB", table_in(b"hani", own, &[(b"locl", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))];
        let mut book = Book::empty();
        book.add("Han".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&[(0x9aa8, 4)], rules)).unwrap())).unwrap();
        let widths = |language: &str| {
            let doc = crate::html::parse(&format!("<style>body{{margin:0;font:100px/120px Han}}</style><body><div lang={language}>\u{9aa8}</div>"));
            let layout = crate::layout::build_viewport_with_fonts(&doc, 1000, 800, 1.0, &Default::default(), &Default::default(), None, &book);
            layout.runs.iter().map(|run| (run.text.clone(), run.width())).collect::<Vec<_>>()
        };
        for language in ["ja", "ja-JP", "ko", "ko-KR", "zh-Hans", "zh-CN", "zh-Hant", "zh-TW", "en"] {
            assert_eq!(widths(language), [("\u{9aa8}".into(), if languages.contains(&language) { 70 } else { 60 })], "{own:?} {language}");
        }
    }
}

#[test]
fn upright_text_takes_the_vertical_form_of_a_sign() {
    // The letter i of Bopomofo and the three dots between words of Meroe.
    for (tag, sign) in [(b"bopo", "\u{3127}"), (b"DFLT", "\u{205d}")] {
        let rules = vec![(*b"GSUB", table(tag, &[(b"vert", &[0])], vec![lookup(1, 0, vec![single(&[(2, 7)])])]))];
        let ruled = font(sign, rules).0;
        assert_eq!((numbers(&ruled.shape(sign)), forms(&ruled, sign, Stance::Upright)), (vec![2], vec![7]), "{sign:?}");
        assert_eq!((ruled.standing(&sign.chars().collect::<Vec<_>>()), font(sign, Vec::new()).0.standing(&sign.chars().collect::<Vec<_>>())), (vec![true], vec![false]), "{sign:?}");
    }
}

#[test]
fn lines_over_several_letters_are_one_line() {
    // Each line begins where the one of the letter before it ends.
    let text = "\u{2c81}\u{305}\u{2c83}\u{305}\u{2c81}\u{305}";
    let shape = font_of(&[("Coptic", fixture_font_with(&[(0x2c81, 1), (0x2c83, 2), (0x305, 5)], Vec::new()))]).shape(text);
    let lines: Vec<i32> = shape.glyphs.iter().filter(|glyph| glyph.id == 5).map(|glyph| shape.left(glyph)).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!([lines[1] - lines[0], lines[2] - lines[1]], [shape.along(4) - shape.along(2), shape.along(6) - shape.along(4)]);
}

#[test]
fn small_scripts_break_where_their_letters_allow() {
    let places = |text: &str| {
        let text: Vec<char> = text.chars().collect();
        crate::text_breaks::breaks(&text, &[(0, Default::default())]).iter().enumerate().filter(|(_, own)| own.soft()).map(|(at, _)| at).collect::<Vec<_>>()
    };
    let none: [usize; 0] = [];
    for whole in ["\u{a500}\u{a60b}\u{a60c}", "\u{10531}\u{35e}\u{10532}", "\u{a4d0}\u{a4f8}\u{a4fc}", "\u{a6a0}\u{a6f0}", "\u{1d800}\u{1da9b}\u{1daa1}", "\u{a000}\u{a015}", "\u{17000}\u{16fe0}", "\u{1b170}\u{16fe1}", "\u{1e8c7}\u{1e8d0}"] {
        assert_eq!(places(whole), none, "{whole:?}");
    }
    assert_ne!(places("\u{a000}\u{a015}\u{a001}"), none);
    assert_ne!(places("\u{a500}\u{a60d}\u{a501}"), none);
}

/// Scripts whose signs stand one after another from left to right: the tag
/// that their fonts use, signs of several kinds, and two of their letters.
const PLAIN: [(&[u8; 4], &str, &str); 14] = [
    // Ugaritic: two letters, the sign that looks like two others, and the divider of words.
    (b"ugar", "\u{10380}\u{10381}\u{10398}\u{1039f}", "\u{10380}\u{10381}"),
    // Old Persian: two syllables, the divider of words and a number.
    (b"xpeo", "\u{103a0}\u{103a1}\u{103d0}\u{103d1}", "\u{103a0}\u{103a1}"),
    // Cuneiform: two signs, a number and a mark of punctuation.
    (b"xsux", "\u{12000}\u{12001}\u{12400}\u{12470}", "\u{12000}\u{12001}"),
    // Lycian: letters around the divider of two dots.
    (b"lyci", "\u{10280}\u{205a}\u{10281}\u{1029c}", "\u{10280}\u{10281}"),
    // Mro: two letters, a digit and a danda.
    (b"mroo", "\u{16a40}\u{16a41}\u{16a60}\u{16a6e}", "\u{16a40}\u{16a41}"),
    // Pau Cin Hau: a consonant, a vowel, a final consonant and a tone.
    (b"pauc", "\u{11ac0}\u{11ad5}\u{11adc}\u{11ae5}", "\u{11ac0}\u{11ad5}"),
    // Shavian: the dot of a name, and two letters beside the one sign for both.
    (b"shaw", "\u{b7}\u{1046d}\u{1046e}\u{10478}", "\u{1046d}\u{1046e}"),
    // Sora Sompeng: two letters that are read as one sound, and two digits.
    (b"sora", "\u{110dd}\u{110d4}\u{110f0}\u{110f1}", "\u{110dd}\u{110d4}"),
    // New Tai Lue: a vowel on the left, its consonant, a vowel on the right and a tone, as they are stored.
    (b"talu", "\u{19b5}\u{1982}\u{19b0}\u{19c8}", "\u{1982}\u{1983}"),
    // Braille: the cell without dots between two others, and the cell with all dots.
    (b"brai", "\u{2801}\u{2800}\u{2803}\u{28ff}", "\u{2801}\u{2803}"),
    // Canadian syllabics: a syllable, the same one turned, a final and the full stop.
    (b"cans", "\u{1401}\u{1403}\u{1449}\u{166e}", "\u{1401}\u{1403}"),
    // Cherokee: the capital and the small letter of two syllables.
    (b"cher", "\u{13a0}\u{ab70}\u{13a1}\u{ab71}", "\u{13a0}\u{13a1}"),
    // Deseret: a capital and its small letter, and a historical letter in both sizes.
    (b"dsrt", "\u{10400}\u{10428}\u{10426}\u{1044e}", "\u{10400}\u{10401}"),
    // Osmanya: the two letters that also stand for long vowels, a long vowel of its own and a digit.
    (b"osma", "\u{10493}\u{1049b}\u{10495}\u{104a0}", "\u{10493}\u{10495}"),
];

/// Each sign has the glyph of its own character, and they stand in the order
/// of the text from left to right.
fn stands_as_written(text: &str) {
    let signs: Vec<char> = text.chars().collect();
    let (plain, map) = font(text, Vec::new());
    assert!(!rtl(text), "{text:?}");
    let expected: Vec<_> = signs.iter().enumerate().map(|(at, &sign)| (glyph(&map, sign), at, 1)).collect();
    let drawn: Vec<_> = plain.shape(text).glyphs.iter().map(|glyph| (glyph.id, glyph.first, glyph.count)).collect();
    assert_eq!(drawn, expected, "{text:?}");
    let line = plain.line(text, None);
    let ends: Vec<i32> = (0..=signs.len()).map(|at| line.x(at)).collect();
    assert!(ends.windows(2).all(|pair| pair[0] < pair[1]), "{text:?} {ends:?}");
}

#[test]
fn signs_of_scripts_without_an_order_of_their_own_stand_as_written() {
    for (_, text, _) in PLAIN { stands_as_written(text); }
    // New Tai Lue stores four vowels before the consonant that they are read after.
    for vowel in ['\u{19b5}', '\u{19b6}', '\u{19b7}', '\u{19ba}'] { stands_as_written(&format!("{vowel}\u{1980}\u{19c8}")); }
    // The blocks of these scripts, four signs at a time.
    for block in [
        0x10380..=0x1039d, 0x103a0..=0x103c3, 0x103c8..=0x103d5, 0x12000..=0x12399, 0x12400..=0x1246e, 0x10280..=0x1029c, 0x16a40..=0x16a5e, 0x16a60..=0x16a69,
        0x11ac0..=0x11af8, 0x10450..=0x1047f, 0x110d0..=0x110e8, 0x110f0..=0x110f9, 0x1980..=0x19ab, 0x19b0..=0x19c9, 0x19d0..=0x19da, 0x2800..=0x28ff,
        0x1401..=0x167f, 0x13a0..=0x13f5, 0x13f8..=0x13fd, 0xab70..=0xabbf, 0x10400..=0x1044f, 0x10480..=0x1049d, 0x104a0..=0x104a9,
    ] {
        let signs: Vec<char> = block.filter_map(char::from_u32).collect();
        for four in signs.chunks(4) { stands_as_written(&four.iter().collect::<String>()); }
    }
}

#[test]
fn rules_of_a_font_reach_these_scripts_under_their_own_tag_alone() {
    for (tag, _, text) in PLAIN {
        let letters: Vec<char> = text.chars().collect();
        let (plain, map) = font(text, Vec::new());
        let ids: Vec<u16> = letters.iter().map(|&letter| glyph(&map, letter)).collect();
        let apart = vec![(ids[0], 0, 1), (ids[1], 1, 1)];
        for feature in [b"liga", b"calt", b"ccmp"] {
            let (ruled, _) = font(text, whole(tag, feature, &ids));
            let one = ruled.shape(text);
            assert_eq!(parts(&one), [(7, 0, 2)], "{text:?}");
            // Each letter keeps a place of its own.
            let edges = [0, 1, 2].map(|at| one.along(at));
            assert!(edges[0] == 0 && edges[0] < edges[1] && edges[1] < edges[2], "{text:?} {edges:?}");
            let stopped = format!("{}\u{200c}{}", letters[0], letters[1]);
            assert_eq!(parts(&ruled.shape(&stopped)), [(ids[0], 0, 1), (ids[1], 2, 1)], "{text:?}");
        }
        // Without rules, or with those of another script, nothing changes.
        assert_eq!(parts(&plain.shape(text)), apart, "{text:?}");
        assert_eq!(parts(&font(text, whole(b"goth", b"liga", &ids)).0.shape(text)), apart, "{text:?}");
        // The rules of one font do not reach the letters of another.
        let numbers: Vec<(u32, u32)> = map.iter().map(|&(letter, glyph)| (letter as u32, glyph.into())).collect();
        let two = font_of(&[("First", fixture_font_with(&numbers[..1], whole(tag, b"liga", &ids))), ("Second", fixture_font_with(&numbers, Vec::new()))]);
        assert_eq!(parts(&two.shape(text)), apart, "{text:?}");
    }
}
