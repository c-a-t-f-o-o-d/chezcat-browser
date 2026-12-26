//! Lines of page text end where the rules allow it.
use super::*;

/// Each letter is 12 pixels wide.
pub(super) fn page(body: &str, style: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;font-size:16px;line-height:20px}}#box{{{style}}}</style><div id=box>{body}</div>"));
    let layout = build_viewport(&doc, 800, 600, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

/// The text of each line, with the spaces between its parts left out.
pub(super) fn lines(body: &str, letters: usize, style: &str) -> Vec<String> {
    let (_, layout) = page(body, &format!("width:{}px;{style}", letters * 12));
    let mut lines: Vec<(i32, Vec<(i32, String)>)> = Vec::new();
    for run in layout.runs.iter().filter(|run| !run.text.is_empty()) {
        match lines.iter_mut().find(|line| line.0 == run.y) {
            Some(line) => line.1.push((run.x, run.text.clone())),
            None => lines.push((run.y, vec![(run.x, run.text.clone())])),
        }
    }
    lines.sort_by_key(|line| line.0);
    lines.into_iter().map(|(_, mut runs)| { runs.sort_by_key(|run| run.0); runs.into_iter().map(|run| run.1).collect::<String>() }).collect()
}

/// The width of a box that shrinks as far as its text allows.
pub(super) fn narrowest(body: &str, style: &str) -> (i32, Layout) {
    let (doc, layout) = page(&format!("<div id=in style='{style}'>{body}</div>"), "display:flex;width:1px");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("in")).unwrap();
    (layout.border_rects[node].unwrap().width, layout)
}

pub(super) const MODES: [&str; 4] = ["", "white-space:pre-line", "white-space:pre-wrap", "white-space:break-spaces"];

#[test]
fn lines_end_at_hyphens_and_between_ideographs() {
    for style in MODES {
        assert_eq!(lines("well-known", 6, style), ["well-", "known"], "{style}");
        assert_eq!(lines("日月火水木", 2, style), ["日月", "火水", "木"], "{style}");
        // Neither a closing sign begins a line nor an opening one ends it.
        assert_eq!(lines("日月、火", 2, style), ["日", "月、", "火"], "{style}");
        assert_eq!(lines("日「月」火", 2, style), ["日", "「月」", "火"], "{style}");
        assert_eq!(lines("日月(火)水", 3, style), ["日月", "(火)", "水"], "{style}");
        assert_eq!(lines("กขคง", 2, style), ["กข", "คง"], "{style}");
    }
}

#[test]
fn a_word_goes_on_in_the_next_element() {
    for style in MODES {
        for body in ["ab cd<b>é</b>", "ab c<b>d</b>é", "ab <b>cd</b><i></i>é", "ab c<b>d<i>é</i></b>"] {
            let found = lines(body, 5, style).iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
            assert_eq!(found, ["ab", "cdé"], "{style} {body}");
        }
        // A sign that follows an element stays with it.
        let found = lines("ab <b>cd</b>, ef", 5, style).iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
        assert_eq!(found, ["ab", "cd,", "ef"], "{style}");
        // Room at the edges counts.
        let found = lines("ab <b style='padding-right:12px'>cd</b>.", 6, style).iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
        assert_eq!(found, ["ab", "cd."], "{style}");
        // Between elements the same places count as inside of one.
        assert_eq!(lines("日<b>月</b>火", 2, style), ["日月", "火"], "{style}");
        assert_eq!(lines("well-<b>known</b>", 6, style), ["well-", "known"], "{style}");
    }
}

#[test]
fn signs_after_spaces_stay_with_their_text() {
    assert_eq!(lines("a “ b", 3, ""), ["a", "“b"]);
    assert_eq!(lines("ab !", 3, ""), ["ab!"]);
    assert_eq!(lines("x ab !", 4, ""), ["x", "ab!"]);
}

#[test]
fn a_box_lets_lines_end_on_both_sides() {
    let boxed = "<span style='display:inline-block;width:24px;height:10px'></span>";
    for (body, line) in [(format!("{boxed}é"), 1), (format!("é{boxed}é"), 2), (format!("{boxed}\u{a0}é"), 1), (format!("{boxed}\u{202f}é"), 0)] {
        let (_, layout) = page(&body, "width:24px");
        let last = layout.runs.iter().rfind(|run| run.text.contains('é')).unwrap();
        assert_eq!(last.y / 20, line, "{body}");
    }
}

#[test]
fn a_long_word_is_divided_only_when_asked() {
    for style in MODES {
        assert_eq!(lines("éabcdef", 3, style), ["éabcdef"], "{style}");
        assert_eq!(lines("x éabcdef.", 3, style).last().unwrap(), "éabcdef.", "{style}");
        for policy in ["anywhere", "break-word"] {
            assert_eq!(lines("éabcdef", 3, &format!("{style};overflow-wrap:{policy}")), ["éab", "cde", "f"], "{style}");
        }
    }
    // Nowhere, if the element keeps its lines.
    assert_eq!(lines("日月-火", 1, "white-space:nowrap"), ["日月-火"]);
    assert_eq!(lines("日月-火", 1, "white-space:pre"), ["日月-火"]);
}

#[test]
fn separators_of_lines_end_them_everywhere() {
    for style in ["", "white-space:nowrap", "white-space:pre", "white-space:pre-wrap", "white-space:break-spaces"] {
        let found = lines("ab\u{2028}cd<b>\u{85}ef</b>", 20, style);
        assert_eq!(found.len(), 3, "{style} {found:?}");
        assert!(found[0].starts_with("ab") && found[1].starts_with("cd") && found[2].ends_with("ef"), "{style} {found:?}");
    }
}

#[test]
fn preserved_spaces_hang_or_go_on() {
    assert_eq!(lines("é.   ab", 3, "white-space:pre-wrap"), ["é.   ", "ab"]);
    assert_eq!(lines("é.   ab", 3, "white-space:break-spaces"), ["é. ", "  ", "ab"].map(str::to_owned).to_vec());
    assert_eq!(lines("é.\nab-\tcd", 20, "white-space:pre-wrap").len(), 2);
}

#[test]
fn the_narrowest_width_is_that_of_the_widest_part() {
    for style in MODES {
        for (body, letters) in [("well-known", 5), ("日月火", 1), ("日月、火", 2), ("ab, cde.", 4), ("def éabc", 4), ("f ab<b>cd</b>é", 5), ("ab-<b>cd</b>é-f", 4), ("日<b>月</b>火", 1),
            ("(<b>日</b>)月", 3), ("a. <b>bcd</b>.", 4)] {
            let (narrow, layout) = narrowest(body, style);
            assert_eq!(narrow, letters * 12, "{style} {body}");
            // Every part fits into this width.
            assert!(layout.runs.iter().all(|run| run.text.trim_end().is_empty() || run.x + run.advance_to(run.text.trim_end().chars().count()) <= narrow), "{style} {body}");
        }
        assert_eq!(narrowest("éab cdef.", &format!("{style};overflow-wrap:anywhere")).0, 12, "{style}");
    }
}

#[test]
fn long_text_takes_linear_time() {
    let start = std::time::Instant::now();
    for (part, count) in [("日", 60_000), ("( ", 20_000), ("ab, ", 20_000), ("é", 60_000), ("<b>é</b>", 4_000)] {
        for style in ["", "white-space:pre-wrap", "overflow-wrap:anywhere"] { page(&part.repeat(count), &format!("width:240px;{style}")); }
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
