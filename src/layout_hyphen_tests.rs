//! Soft hyphens divide words and show only at the end of a line.
//! https://www.w3.org/TR/css-text-4/#hyphens-property
use super::line_break_tests::{lines, narrowest, page, MODES};
use super::*;

/// The lines as a reader sees them: with the hyphens that show, and without
/// the others and all spaces.
fn seen(body: &str, width: i32, style: &str) -> Vec<String> {
    let (_, layout) = page(body, &format!("width:{width}px;{style}"));
    let mut lines: Vec<(i32, Vec<(i32, String)>)> = Vec::new();
    for run in layout.runs.iter().filter(|run| !run.text.is_empty()) {
        let count = run.text.chars().count();
        let text = run.text.chars().enumerate().filter_map(|(at, character)| {
            if character != '\u{ad}' { return Some(character); }
            let shows = run.part(at, at + 1).1 > 0;
            assert!(!shows || at + 1 == count, "only the end of a line has a hyphen");
            shows.then_some('-')
        }).collect();
        match lines.iter_mut().find(|line| line.0 == run.y) {
            Some(line) => line.1.push((run.x, text)),
            None => lines.push((run.y, vec![(run.x, text)])),
        }
    }
    lines.sort_by_key(|line| line.0);
    lines.into_iter().map(|(_, mut runs)| { runs.sort_by_key(|run| run.0); runs.into_iter().map(|run| run.1).collect::<String>().replace(' ', "") }).collect()
}

#[test]
fn a_hyphen_shows_only_where_a_line_ends() {
    for mode in MODES {
        assert_eq!(seen("in&shy;ter&shy;na", 7 * 12, mode), ["interna"], "{mode}");
        assert_eq!(seen("in&shy;ter&shy;na", 6 * 12, mode), ["inter-", "na"], "{mode}");
        // The hyphen has to fit too.
        assert_eq!(seen("in&shy;ter&shy;na", 5 * 12, mode), ["in-", "terna"], "{mode}");
        assert_eq!(seen("ab in&shy;ter", 6 * 12, mode), ["abin-", "ter"], "{mode}");
        assert_eq!(seen("ab in&shy;ter", 5 * 12, mode), ["ab", "inter"], "{mode}");
        // Neither the end of a text nor a space divides a word.
        assert_eq!(seen("ab&shy; cd&shy;", 2 * 12, mode), ["ab", "cd"], "{mode}");
        assert_eq!(seen("ab &shy;cd", 3 * 12, mode), ["ab", "cd"], "{mode}");
        // The next letter can be narrower than a hyphen, but not here.
        assert_eq!(seen("abc&shy;d", 4 * 12, mode), ["abcd"], "{mode}");
        assert_eq!(seen("日月&shy;火", 2 * 12, mode).len(), 2, "{mode}");
    }
    assert_eq!(seen("ab&shy;<br>cd", 9 * 12, ""), ["ab", "cd"]);
    for whole in ["white-space:nowrap", "white-space:pre"] { assert_eq!(seen("in&shy;ter", 3 * 12, whole), ["inter"]); }
}

#[test]
fn the_value_decides_whether_words_are_divided() {
    for mode in MODES {
        assert_eq!(seen("in&shy;ter ab", 4 * 12, &format!("{mode};hyphens:none")), ["inter", "ab"], "{mode}");
        assert_eq!(seen("well-known", 6 * 12, &format!("{mode};hyphens:none")), ["well-", "known"], "{mode}");
        for value in ["manual", "auto"] { assert_eq!(seen("in&shy;ter", 4 * 12, &format!("{mode};hyphens:{value}")), ["in-", "ter"], "{mode}"); }
        // Where lines divide words between any letters, no hyphen shows.
        for value in ["word-break:break-all", "line-break:anywhere"] { assert_eq!(seen("ab&shy;cd", 2 * 12, &format!("{mode};{value}")), ["ab", "cd"], "{mode}"); }
        assert_eq!(seen("in&shy;ter", 4 * 12, &format!("{mode};word-break:auto-phrase")), ["inter"], "{mode}");
        // The value at the soft hyphen counts.
        assert_eq!(seen("in<b style='hyphens:none'>&shy;</b>ter", 4 * 12, mode), ["inter"], "{mode}");
        assert_eq!(seen("in<b style='hyphens:manual'>&shy;</b>ter", 4 * 12, &format!("{mode};hyphens:none")), ["in-", "ter"], "{mode}");
    }
}

#[test]
fn words_over_several_elements_are_divided() {
    for mode in MODES {
        for body in ["in&shy;<b>ter</b>", "in<b>&shy;ter</b>", "<b>in&shy;</b>ter", "<i><b>in&shy;</b></i><i></i>ter", "in&shy;<b>t</b>er"] {
            assert_eq!(seen(body, 4 * 12, mode), ["in-", "ter"], "{mode} {body}");
            assert_eq!(seen(body, 5 * 12, mode), ["inter"], "{mode} {body}");
        }
        // There is room for the letters, but not for the hyphen.
        assert_eq!(seen("ab in&shy;<b>ter</b>", 5 * 12, mode), ["ab", "inter"], "{mode}");
        assert_eq!(seen("ab in&shy;<b>t&shy;er</b>", 6 * 12, mode), ["abin-", "ter"], "{mode}");
        assert_eq!(seen("abc&shy;<b>d</b>", 4 * 12, mode), ["abcd"], "{mode}");
        // A box can begin the next line.
        let picture = "<span style='display:inline-block;width:36px;height:9px'></span>";
        assert_eq!(seen(&format!("in&shy;{picture}"), 4 * 12, mode), ["in-"], "{mode}");
        assert_eq!(seen(&format!("in&shy;{picture}"), 5 * 12, mode), ["in"], "{mode}");
    }
}

#[test]
fn long_parts_are_divided_with_room_for_the_hyphen() {
    for mode in MODES {
        let style = format!("{mode};overflow-wrap:anywhere");
        assert_eq!(seen("abcdef&shy;ghijkl", 6 * 12, &style), ["abcde", "f-", "ghijkl"], "{mode}");
        assert_eq!(seen("abcdef&shy;ghijkl", 7 * 12, &style), ["abcdef-", "ghijkl"], "{mode}");
        assert_eq!(seen("a&shy;b", 12, &style), ["a-", "b"], "{mode}");
    }
}

#[test]
fn the_narrowest_width_has_room_for_hyphens() {
    for mode in MODES {
        assert_eq!(narrowest("in&shy;ter&shy;national", mode).0, 8 * 12, "{mode}");
        assert_eq!(narrowest("nation&shy;al", mode).0, 7 * 12, "{mode}");
        assert_eq!(narrowest("nation&shy;<b>al</b>", mode).0, 7 * 12, "{mode}");
        assert_eq!(narrowest("nati<b>on&shy;</b>al", mode).0, 7 * 12, "{mode}");
        assert_eq!(narrowest("na<b>ti</b>on&shy;<b>al</b>", mode).0, 7 * 12, "{mode}");
        assert_eq!(narrowest("nation<b>&shy;al</b>", mode).0, 7 * 12, "{mode}");
        // The last word is not divided, and the first one not at all.
        assert_eq!(narrowest("nation&shy;", mode).0, 6 * 12, "{mode}");
        assert_eq!(narrowest("nation&shy;al", &format!("{mode};hyphens:none")).0, 8 * 12, "{mode}");
        assert_eq!(narrowest("abc&shy;de", &format!("{mode};overflow-wrap:anywhere")).0, 2 * 12, "{mode}");
        for (body, style) in [("in&shy;ter&shy;national", mode.to_owned()), ("na<b>ti</b>on&shy;<b>al</b>", mode.to_owned())] {
            let (width, layout) = narrowest(body, &style);
            assert!(layout.runs.iter().all(|run| run.x + run.width() <= width), "{mode} {body}");
        }
    }
}

#[test]
fn the_hyphen_is_no_part_of_the_text() {
    assert_eq!(lines("in&shy;ter", 4, ""), ["in\u{ad}", "ter"]);
    let (_, layout) = page("in&shy;ter", "width:48px");
    let run = &layout.runs[0];
    assert_eq!((run.width(), run.character_x(2), run.character_x(3)), (36, 24, 36));
    // The end of the line moves with it.
    let (_, right) = page("in&shy;ter", "width:48px;text-align:right");
    assert_eq!((right.runs[0].x, right.runs[1].x), (12, 12));
    // Borders reach around it, and empty elements stay behind it.
    let (doc, bordered) = page("<b id=b style='border:1px solid'>in&shy;</b>ter", "width:50px");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("b")).unwrap();
    assert!(bordered.items.iter().any(|item| matches!(item, PaintItem::HitBox { node: found, width: 38, .. } if *found == node)));
}

#[test]
fn spacing_counts_on_both_sides_of_a_soft_hyphen() {
    let width = |body: &str, style: &str| page(body, style).1.runs.iter().map(|run| run.width()).sum::<i32>();
    assert_eq!(width("in&shy;ter", "letter-spacing:2px"), width("inter", "letter-spacing:2px"));
    assert_eq!(width("in&shy;ter", "white-space:pre-wrap;letter-spacing:2px"), width("inter", "letter-spacing:2px"));
    let (_, layout) = page("in&shy;ter", "width:50px;letter-spacing:2px");
    assert_eq!(layout.runs[0].width(), 3 * 12 + 2 * 2);
}

#[test]
fn long_texts_with_many_soft_hyphens_are_laid_out_quickly() {
    let text = "in&shy;ter&shy;na&shy;tio&shy;nal ".repeat(4_000);
    for mode in MODES {
        let start = std::time::Instant::now();
        assert!(seen(&text, 300, mode).len() > 100, "{mode}");
        assert!(start.elapsed().as_secs() < 20, "{mode}");
    }
}
