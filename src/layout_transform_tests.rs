//! Texts that show other letters, which are 12 pixels wide each.
use super::*;

fn page(style: &str, body: &str) -> Layout {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:16px/20px serif}}p{{margin:0}}{style}</style><body>{body}"));
    build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new())
}

fn shown(run: &TextRun) -> String { run.shaped.as_ref().map_or_else(|| run.text.clone(), |shape| shape.pictures()) }

/// Each text on the page with the letters that it shows, from the left.
fn texts(style: &str, body: &str) -> Vec<(String, String)> { page(style, body).runs.iter().filter(|run| !run.text.is_empty()).map(|run| (run.text.clone(), shown(run))).collect() }

fn pictures(style: &str, body: &str) -> Vec<String> { texts(style, body).into_iter().map(|text| text.1).collect() }

/// The texts of each line.
fn lines(style: &str, body: &str) -> Vec<String> {
    let mut lines: BTreeMap<i32, String> = BTreeMap::new();
    for run in &page(style, body).runs { lines.entry(run.y).or_default().push_str(&run.text); }
    lines.into_values().collect()
}

const UPPER: &str = "p{text-transform:uppercase}";

#[test]
fn a_text_keeps_its_letters_and_shows_others() {
    let layout = page(UPPER, "<p>stra\u{df}e \u{fb01}</p>");
    let run = &layout.runs[0];
    assert_eq!((run.text.as_str(), shown(run).as_str(), run.width()), ("stra\u{df}e", "STRASSE", 7 * 12));
    // The sharp s has the room of two letters, and the next one stands behind.
    assert_eq!([run.part(3, 4), run.part(4, 5), run.part(5, 6)], [(36, 12), (48, 24), (72, 12)]);
    assert_eq!([run.character_at(50), run.character_at(64), run.character_at(74)], [4, 5, 5]);
    let last = &layout.runs[1];
    assert_eq!((last.text.as_str(), last.width(), last.x), ("\u{fb01}", 24, 96));
    for (value, text) in [("none", "a\u{df}"), ("lowercase", "a\u{df}"), ("full-size-kana", "a\u{df}")] { assert_eq!(texts(&format!("p{{text-transform:{value}}}"), "<p>a\u{df}</p>"), [(text.to_string(), text.to_string())], "{value}"); }
}

#[test]
fn a_mark_that_goes_away_stays_in_the_text() {
    let layout = page(UPPER, "<p lang=lt>xi\u{307}\u{301}a</p>");
    let run = &layout.runs[0];
    assert_eq!((run.text.as_str(), shown(run).as_str()), ("xi\u{307}\u{301}a", "XI\u{301}A"));
    assert_eq!([run.character_x(1), run.character_x(2), run.character_x(3), run.character_x(4), run.character_x(5)], [12, 24, 24, 36, 48]);
    assert_eq!(pictures(UPPER, "<p lang=el>\u{3ac}\u{3b9} \u{3ae}</p>"), ["\u{391}\u{3aa}", "\u{389}"]);
    assert_eq!(pictures(UPPER, "<p>\u{3ac}</p><p lang=tr>i</p><p lang=en>i</p><p>i</p>"), ["\u{386}", "\u{130}", "I", "I"]);
}

#[test]
fn lines_are_as_long_as_the_letters_that_show() {
    for (width, all) in [(95, vec!["a\u{df}a\u{df}", "ab"]), (96, vec!["a\u{df}a\u{df}ab"]), (60, vec!["a\u{df}a\u{df}", "ab"])] {
        assert_eq!(lines(&format!("{UPPER}p{{width:{width}px}}"), "<p>a\u{df}a\u{df} ab</p>"), if width == 96 { vec!["a\u{df}a\u{df}", "ab"] } else { all }, "{width}");
    }
    assert_eq!(lines(&format!("{UPPER}p{{width:108px}}"), "<p>a\u{df}a\u{df} ab</p>"), ["a\u{df}a\u{df}ab"]);
    assert_eq!(lines("p{width:100px}", "<p>a\u{df}a\u{df} ab</p>"), ["a\u{df}a\u{df}ab"]);
    // Wide letters stand in lines like ideographs.
    assert_eq!(lines("p{width:40px;text-transform:full-width}", "<p>abcdefg</p>"), ["abc", "def", "g"]);
    assert_eq!(lines("p{width:40px}", "<p>abcdefg</p>"), ["abcdefg"]);
}

#[test]
fn no_line_divides_what_stands_for_one_letter() {
    for style in ["overflow-wrap:anywhere", "overflow-wrap:break-word", "word-break:break-all", "line-break:anywhere", "overflow-wrap:anywhere;white-space:pre-wrap"] {
        for (width, all) in [(12, ["a", "\u{df}", "b"]), (24, ["a", "\u{df}", "b"])] {
            assert_eq!(lines(&format!("{UPPER}p{{width:{width}px;{style}}}"), "<p>a\u{df}b</p>"), all, "{style} {width}");
        }
        assert_eq!(lines(&format!("{UPPER}p{{width:36px;{style}}}"), "<p>a\u{df}b</p>"), ["a\u{df}", "b"], "{style}");
    }
    // The narrowest width has room for both, and no less.
    for (style, width) in [("overflow-wrap:anywhere", 24), ("word-break:break-all", 24), ("overflow-wrap:anywhere;white-space:pre-wrap", 24), ("", 48)] {
        let mut doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:16px/20px serif}}#a{{text-transform:uppercase;width:min-content;{style}}}</style><body><div id=a>a\u{df}b</div>"));
        doc.scripting_enabled = true;
        let layout = build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new());
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        assert_eq!(layout.border_rects[node].unwrap().width, width, "{style}");
    }
}

#[test]
fn a_word_goes_on_through_elements_and_past_what_is_out_of_the_flow() {
    let style = "p{text-transform:capitalize}";
    assert_eq!(pictures(style, "<p>he<b>llo w</b>orld</p>"), ["He", "llo", "W", "orld"]);
    assert_eq!(pictures(style, "<p>he<span style='float:left'>an b</span>llo</p>").concat(), "HeAnBllo");
    assert_eq!(pictures(style, "<p>he<span style='position:absolute'>an</span>llo</p>").concat().matches(char::is_uppercase).count(), 2);
    // A box of its own, a picture and the end of a line stand between words.
    assert_eq!(pictures(style, "<p>a<span style='display:inline-block'>b</span>c<br>d</p>").concat(), "ABCD");
    assert_eq!(pictures("", "<p>he<b style='text-transform:uppercase'>l\u{df}</b>o</p>"), ["he", "LSS", "o"]);
    assert_eq!(texts("", "<p>he<b style='text-transform:uppercase'>l\u{df}</b>o</p>")[1].0, "l\u{df}");
}

#[test]
fn white_space_collapses_before_the_letters_change() {
    let style = "p{text-transform:full-width}";
    assert_eq!(texts(style, "<p>  a \n b </p>"), [("a".to_string(), "\u{ff41}".to_string()), ("b".to_string(), "\u{ff42}".to_string())]);
    for space in ["pre", "pre-wrap", "break-spaces"] {
        let all = texts(&format!("{style}p{{white-space:{space}}}"), "<p>a  b</p>");
        assert_eq!((all.iter().map(|text| text.0.as_str()).collect::<String>(), all.iter().map(|text| text.1.as_str()).collect::<String>()), ("a  b".to_string(), "\u{ff41}\u{3000}\u{3000}\u{ff42}".to_string()), "{space}");
    }
    assert_eq!(pictures("p{text-transform:full-width full-size-kana uppercase}", "<p>x\u{ff67}\u{3085}</p>").concat(), "\u{ff38}\u{30a2}\u{3086}");
}

#[test]
fn letters_in_one_room_keep_their_own_texts() {
    let style = "body{writing-mode:vertical-rl}p{text-transform:uppercase full-width;text-combine-upright:digits 2}";
    let all = texts(style, "<p>2010\u{5e74}2\u{6708}23\u{65e5}</p>");
    assert_eq!(all.iter().map(|text| text.0.as_str()).collect::<String>(), "2010\u{5e74}2\u{6708}23\u{65e5}");
    assert_eq!(all.iter().map(|text| text.1.as_str()).collect::<String>(), "\u{ff12}\u{ff10}\u{ff11}\u{ff10}\u{5e74}\u{ff12}\u{6708}23\u{65e5}");
    // Two digits at the border of an element stand apart, and so does a long number.
    for body in ["<p>1<b>2</b>\u{df}\u{df}</p>".to_string(), format!("<p>{}\u{df}</p>", "1".repeat(150))] {
        let all = texts("body{writing-mode:vertical-rl}p{text-transform:uppercase;text-combine-upright:digits 2}", &body);
        let shown = all.iter().map(|text| text.1.as_str()).collect::<String>();
        assert!(all.last().unwrap().0.ends_with('\u{df}') && shown.ends_with("SS") && shown.starts_with('1'), "{all:?}");
    }
    // The first text holds the letters of both. Each of them has its count.
    let layout = page("body{writing-mode:vertical-rl}p{text-transform:uppercase;text-combine-upright:all}", "<p>a<!---->\u{df}</p>");
    let all: Vec<&str> = layout.runs.iter().map(|run| run.text.as_str()).filter(|text| !text.is_empty()).collect();
    assert_eq!((all, layout.lent.iter().map(|lent| lent.2).collect::<Vec<_>>()), (vec!["a\u{df}"], vec![1]));
}

#[test]
fn stretched_lines_keep_the_places_of_their_letters() {
    let layout = page(&format!("{UPPER}p{{width:100px;text-align:justify-all;text-justify:inter-character}}"), "<p>a\u{df}b</p>");
    let run = &layout.runs[0];
    assert_eq!((run.text.as_str(), run.width()), ("a\u{df}b", 100));
    let places: Vec<i32> = (0..=3).map(|at| run.character_x(at)).collect();
    assert!(places.windows(2).all(|pair| pair[0] < pair[1]) && places[2] - places[1] > places[1] - places[0], "{places:?}");
}

#[test]
fn many_short_and_long_texts_change_in_one_pass() {
    let body = (0..2_000).map(|at| format!("<p>stra\u{df}e <b>{at}</b>a</p>")).collect::<String>();
    let all = texts("p{text-transform:capitalize}", &body);
    assert!(all.iter().filter(|text| text.0 == "stra\u{df}e").all(|text| text.1 == "Stra\u{df}e") && all.iter().filter(|text| text.0 == "a").all(|text| text.1 == "a"));
    assert_eq!(all.len(), 6_000);
    let long = "stra\u{df}e ".repeat(20_000);
    let all = texts(UPPER, &format!("<p>{long}</p>"));
    assert!(all.len() > 1_000 && all.iter().all(|text| text.1 == "STRASSE"));
}
