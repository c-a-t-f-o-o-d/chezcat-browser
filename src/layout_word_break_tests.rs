//! Lines of page text end where `word-break` and `line-break` ask for it.
use super::line_break_tests::{lines, narrowest, page, MODES};
use super::*;

/// The lines without the spaces at their edges.
fn trimmed(body: &str, letters: usize, style: &str) -> Vec<String> {
    lines(body, letters, style).iter().map(|line| line.trim().to_owned()).collect()
}

#[test]
fn break_all_fills_the_lines_with_letters() {
    for mode in MODES {
        let style = format!("{mode};word-break:break-all");
        assert_eq!(trimmed("abcdef", 4, &style), ["abcd", "ef"], "{mode}");
        assert_eq!(trimmed("éabcdef", 4, &style), ["éabc", "def"], "{mode}");
        let found: Vec<_> = trimmed("ab cdef", 4, &style).iter().map(|line| line.replace(' ', "")).collect();
        assert_eq!(found, ["abc", "def"], "{mode}");
        // Signs stay with their text.
let found: Vec<_> = trimmed("abcd, ef", 4, &style).iter().map(|line| line.replace(' ', "")).collect();
        assert_eq!(found, ["abc", "d,e", "f"], "{mode}");
    }
    assert_eq!(lines("abcdef", 4, "white-space:nowrap;word-break:break-all"), ["abcdef"]);
    assert_eq!(lines("abcdef", 4, "white-space:pre;word-break:break-all"), ["abcdef"]);
}

#[test]
fn keep_all_leaves_words_of_ideographs_whole() {
    for mode in MODES {
        let style = format!("{mode};word-break:keep-all");
        assert_eq!(trimmed("日月 火水", 3, &style), ["日月", "火水"], "{mode}");
        assert_eq!(trimmed("日月、火水", 3, &style), ["日月、", "火水"], "{mode}");
        assert_eq!(trimmed("한국 사람", 3, &style), ["한국", "사람"], "{mode}");
        // Another element is no place for a line to end.
        assert_eq!(trimmed("日 月<b>火</b>水", 3, &style), ["日", "月火水"], "{mode}");
        assert_eq!(trimmed("กขค", 2, &format!("{mode};word-break:manual")), ["กขค"], "{mode}");
        assert_eq!(trimmed("日月火", 2, &format!("{mode};word-break:auto-phrase")), ["日月", "火"], "{mode}");
    }
}

#[test]
fn break_word_divides_whatever_overflow_wrap_says() {
    for mode in MODES {
        for word in ["abcdefg", "éabcdef"] {
            let style = format!("{mode};word-break:break-word;overflow-wrap:normal");
            let (first, rest) = word.split_at(word.char_indices().nth(3).unwrap().0);
            assert_eq!(trimmed(word, 3, &style), [first, &rest[..3], &rest[3..]], "{mode}");
            assert_eq!(narrowest(word, &style).0, 12, "{mode}");
        }
        // A word that fits into a line of its own is not divided.
        assert_eq!(trimmed("ab cdé", 4, &format!("{mode};word-break:break-word")), ["ab", "cdé"], "{mode}");
    }
}

#[test]
fn anywhere_lets_lines_end_at_every_character() {
    for mode in MODES {
        let style = format!("{mode};line-break:anywhere");
        assert_eq!(trimmed("abcdef", 4, &style), ["abcd", "ef"], "{mode}");
        assert_eq!(trimmed("ab, cd.", 2, &style), ["ab", ",", "cd", "."], "{mode}");
        assert_eq!(lines("a\u{a0}b\u{2060}c", 1, &style).len(), 5, "{mode}");
        // Not inside of a character of the reader.
        assert_eq!(trimmed("e\u{301}e\u{301}", 1, &style), ["e\u{301}", "e\u{301}"], "{mode}");
        assert_eq!(trimmed("日月火", 2, &format!("{style};word-break:keep-all")), ["日月", "火"], "{mode}");
        // Next to a box too, whatever stands there.
        let (_, layout) = page("<span style='display:inline-block;width:24px;height:10px'></span>\u{202f}é", &format!("width:24px;{style}"));
        assert!(layout.runs.iter().rfind(|run| run.text.contains('é')).unwrap().y >= 20, "{mode}");
    }
    // The first of several spaces can go to the next line too.
    assert_eq!(lines("ab  cd", 2, "white-space:break-spaces;line-break:anywhere"), ["ab", "  ", "cd"]);
}

#[test]
fn strictness_follows_the_language() {
    for (value, language, body, expected) in [
        ("auto", "ja", "日〜月", &["日", "〜", "月"][..]), ("normal", "zh-Hant", "日〜月", &["日", "〜", "月"]), ("strict", "ja", "日〜月", &["日〜", "月"]),
        ("normal", "ko", "日〜月", &["日〜", "月"]), ("normal", "ja-Latn", "日〜月", &["日〜", "月"]),
        ("loose", "ja", "日・月", &["日", "・", "月"]), ("normal", "ja", "日・月", &["日・", "月"]), ("loose", "ko", "日・月", &["日・", "月"]),
        ("loose", "ko", "きゃ", &["き", "ゃ"]), ("strict", "ja", "きゃ", &["きゃ"]), ("auto", "ja", "きゃ", &["きゃ"]),
    ] {
        for mode in MODES {
            assert_eq!(trimmed(&format!("<span lang='{language}'>{body}</span>"), 1, &format!("{mode};line-break:{value}")), expected, "{mode} {value} {language}");
        }
    }
}

#[test]
fn elements_of_one_line_can_differ() {
    for mode in MODES {
        assert_eq!(trimmed("<b style='word-break:break-all'>abc</b>def", 2, mode), ["ab", "c", "def"], "{mode}");
        assert_eq!(trimmed("日月<b style='word-break:keep-all'>火水木</b>", 2, mode), ["日月", "火水木"], "{mode}");
        // In `break-spaces` the space takes a line of its own.
        let found: Vec<_> = trimmed("<b style='line-break:anywhere'>a.b</b> a.b", 1, mode).into_iter().filter(|line| !line.is_empty()).collect();
        assert_eq!(found, ["a", ".", "b", "a.b"], "{mode}");
        // An element can take back what its parent asks for.
        assert_eq!(trimmed("<b style='word-break:normal'>abc</b> abc", 2, &format!("{mode};word-break:break-all")), ["abc", "ab", "c"], "{mode}");
    }
}

#[test]
fn the_narrowest_width_follows() {
    for mode in MODES {
        for (style, body, letters) in [("word-break:break-all", "abcdef", 1), ("word-break:break-all", "abc,", 2), ("word-break:keep-all", "日月", 2),
            ("line-break:anywhere", "ab.(c)", 1), ("line-break:loose", "きゃ", 1), ("line-break:strict", "きゃ", 2)] {
            assert_eq!(narrowest(body, &format!("{mode};{style}")).0, letters * 12, "{mode} {style}");
        }
    }
    // A space hangs or goes away, except in `break-spaces`, where a line can end only after it.
    for (mode, letters) in [("", 1), ("white-space:pre-wrap", 1), ("white-space:break-spaces", 2)] {
        assert_eq!(narrowest("abc def", &format!("{mode};word-break:break-all")).0, letters * 12, "{mode}");
    }
}

#[test]
fn dividing_long_text_takes_linear_time() {
    let start = std::time::Instant::now();
    for style in ["word-break:break-all", "line-break:anywhere", "white-space:pre-wrap;line-break:anywhere", "white-space:break-spaces;word-break:break-all"] {
        for (part, count) in [("a", 60_000), ("ab ", 20_000), ("日", 60_000), ("<b>a</b>", 4_000)] { page(&part.repeat(count), &format!("width:240px;{style}")); }
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
