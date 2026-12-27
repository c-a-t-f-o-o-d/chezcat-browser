use super::*;
use crate::layout::{build_viewport, Layout};
use std::collections::HashMap;

/// Texts with a sign for each place between two characters: `+` for room.
const TEXTS: [&str; 19] = [
    "Ω+μ+έ+γ+α", "П+р+и+в+е+т", "漢+字+か+な+。+Ａ", "한+국+어", "Ա+բ+գ",
    // Marks belong to their letter, also those that take a place of their own.
    "A|\u{301}+B", "ก|ำ+ล|ั+ง", "\u{5e9}|\u{5b8}+\u{5dc}", "\u{1112}|\u{1161}|\u{11ab}+\u{1100}|\u{1173}",
    // Consonants that are written as one.
    "क|्|ष|ि+त", "ខ|្|ម|ែ+រ", "\u{dc1}|\u{dca}|\u{200d}|\u{dbb}|\u{dd3}+\u{dbd}", "க|்+க|ை", "ಕ|್|ಷ+ತ", "\u{1000}|\u{1039}|\u{1000}+\u{1010}",
    // Nobody sees what stands between these letters.
    "A|\u{200b}+B|\u{ad}|\u{2060}+漢",
    "\u{1f469}|\u{200d}|\u{1f467}+\u{1f1e9}|\u{1f1ea}+\u{1f1eb}|\u{1f1f7}",
    // No gap in a word of a script that joins its letters, also between two
    // that do not join there. Other characters beside it have one.
    "ا|ل|ع|ر|ب|ي|ّ|ة+ +1+2+ +د|ا|ر+.+A", "ᠮ|ᠣ|ᠩ|ᠭ|ᠣ|ᠯ+!",
];

fn read(text: &str) -> (Vec<char>, Vec<bool>) {
    let marked: Vec<char> = text.chars().collect();
    (marked.iter().copied().step_by(2).collect(), std::iter::once(false).chain(marked[1..].iter().step_by(2).map(|&sign| sign == '+')).collect())
}

#[test]
fn room_stands_between_whole_characters() {
    for text in TEXTS {
        let (characters, rooms) = read(text);
        let mut letters = Letters::default();
        assert_eq!(characters.iter().map(|&character| letters.room(character)).collect::<Vec<_>>(), rooms, "{text}");
        // The ends of two parts say the same as the whole text.
        for (at, &room) in rooms.iter().enumerate().skip(1).filter(|at| !unseen(characters[at.0])) {
            let edge = |side: Option<Side>| side.map(|side| Edge { side, room: 6 });
            let between = Edge::between(edge(last(characters[..at].iter().copied())), edge(first(characters[at..].iter().copied())));
            if room { assert_eq!(between, 6, "{text} at {at}"); }
            if first(characters[at..].iter().copied()).is_none() || first(characters[at..].iter().copied()) == Some(Side::Joining) && !room { assert_eq!(between, 0, "{text} at {at}"); }
        }
    }
    let mut letters = Letters::default();
    assert_eq!("A\tB\nC".chars().map(|character| letters.room(character)).collect::<Vec<_>>(), [false; 5]);
    // The first character has nothing before it, whatever it is.
    for character in ['\u{301}', '\u{200d}', '\u{94d}', '\u{17d2}', ' '] { assert!(!Letters::default().room(character)); }
    assert_eq!((last("".chars()), last("\u{301}".chars()), last("ع\u{64e}\u{200d}".chars()), first("\u{200b}字".chars())), (None, Some(Side::Other), Some(Side::Joining), Some(Side::Other)));
}

fn page(content: &str, rules: &str) -> Layout {
    let doc = crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#host{{width:1000px;line-height:24px;{rules}}}</style><div id=host>{content}</div>"));
    build_viewport(&doc, 1280, 360, 1.0, &HashMap::new(), &HashMap::new())
}

fn points(layout: &Layout) -> Vec<(char, i32, i32)> {
    layout.runs.iter().flat_map(|run| run.text.chars().enumerate().map(move |(at, character)| (character, run.x + run.character_x(at), run.y))).collect()
}

/// The place of each character without a font: 12 pixels for each of them, but
/// none for those that nobody sees where the text knows them.
fn steps(points: &[(char, i32, i32)]) -> Vec<i32> { points.windows(2).map(|pair| pair[1].1 - pair[0].1).collect() }

#[test]
fn pages_space_the_characters_of_every_script() {
    // Texts from right to left have their own test.
    for text in TEXTS.iter().filter(|text| !text.chars().any(|character| crate::bidi::needed(&[character]))) {
        let (characters, rooms) = read(text);
        let text: String = characters.iter().collect();
        for mode in ["normal", "nowrap", "pre-line", "pre", "pre-wrap", "break-spaces"] {
            let plain = steps(&points(&page(&text, &format!("white-space:{mode}"))));
            for spacing in [-3, 6] {
                let rules = format!("white-space:{mode};letter-spacing:{spacing}px");
                let wanted: Vec<i32> = plain.iter().zip(&rooms[1..]).map(|(step, &room)| step + if room { spacing } else { 0 }).collect();
                let whole = points(&page(&text, &rules));
                assert_eq!(whole.iter().map(|point| point.0).collect::<String>(), text, "{mode}");
                assert_eq!(steps(&whole), wanted, "{text} {mode} {spacing}");
                // The border of an element between two characters changes nothing.
                for at in (1..characters.len()).filter(|&at| rooms[at]) {
                    let [before, after]: [String; 2] = [&characters[..at], &characters[at..]].map(|part| part.iter().collect());
                    let parts = points(&page(&format!("{before}<span>{after}</span>"), &rules));
                    assert_eq!(steps(&parts), wanted, "{before} {after} {mode} {spacing}");
                }
            }
        }
    }
}

#[test]
fn boxes_are_as_wide_as_their_spaced_text() {
    for text in TEXTS {
        let (characters, rooms) = read(text);
        let text: String = characters.iter().collect();
        for mode in ["normal", "nowrap", "pre-line", "pre", "pre-wrap", "break-spaces"] {
            let width = |spacing: i32| {
                let doc = crate::html::parse(&format!("<div><span id=box style='display:inline-block;white-space:{mode};letter-spacing:{spacing}px'>{text}</span></div>"));
                let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("box")).unwrap();
                let layout = build_viewport(&doc, 1280, 360, 1.0, &HashMap::new(), &HashMap::new());
                assert!(layout.runs.iter().all(|run| run.y == layout.runs[0].y), "{text} {mode} {spacing} has one line");
                layout.border_rects[node].unwrap().width
            };
            assert_eq!(width(6) - width(0), 6 * rooms.iter().filter(|&&room| room).count() as i32, "{text} {mode}");
        }
    }
}

#[test]
fn lines_end_where_spaced_text_does_not_fit() {
    // Five characters take 60 pixels, and four places between them 32.
    for (width, first) in [(92, 5), (91, 4), (72, 4), (71, 3)] {
        for mode in ["normal", "pre-line", "pre-wrap", "break-spaces"] {
            let points = points(&page("漢字漢字漢字漢", &format!("width:{width}px;white-space:{mode};letter-spacing:8px")));
            let line: Vec<i32> = points.iter().filter(|point| point.2 == points[0].2).map(|point| point.1).collect();
            assert_eq!(line, (0..first).map(|at| 20 * at).collect::<Vec<_>>(), "{width} {mode}");
            // The next line starts at its edge.
            assert_eq!(points[first as usize].1, 0);
        }
    }
}

#[test]
fn words_from_right_to_left_keep_their_letters_together() {
    let places = |text: &str, spacing: i32| {
        let mut places: Vec<i32> = points(&page(text, &format!("letter-spacing:{spacing}px"))).iter().map(|point| point.1).collect();
        places.sort_unstable();
        steps(&places.into_iter().map(|x| (' ', x, 0)).collect::<Vec<_>>())
    };
    assert_eq!(places("العربية", 8), places("العربية", 0));
    assert_eq!(places("<b>الع</b>ربية", 8), places("العربية", 0));
    assert_eq!(places("אבג", 8), [20, 20]);
    assert_eq!(places("א<b>בג</b>", 8), [20, 20]);
}
