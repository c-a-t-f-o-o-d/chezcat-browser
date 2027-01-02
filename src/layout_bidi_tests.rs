//! Lines with text in both directions, in a font with one width.
use super::*;
use crate::font::tests::fixture_font_with;
use crate::fonts::Book;

/// Letters take 6 pixels each, and so do spaces with their word spacing.
fn page(style: &str, body: &str, width: i32) -> (Document, Layout) {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain(0x61..=0x7a).chain(0x30..=0x39).chain([0x21, 0x28, 0x29, 0x2c, 0x2e]).filter(|code| *code != 0x6f).map(|code| (code, 4)).collect();
    let mut fonts = Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<style>body{{margin:0;font:10px/20px One;word-spacing:3px}}{style}</style><body>{body}</body>"));
    let layout = build_viewport_with_fonts(&doc, width, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts);
    (doc, layout)
}

/// The text of each line as it stands from left to right.
fn seen(layout: &Layout) -> Vec<String> {
    let mut lines: BTreeMap<i32, Vec<(i32, char)>> = BTreeMap::new();
    for run in &layout.runs {
        for (at, character) in run.text.chars().enumerate() {
            let (x, width) = run.part(at, at + 1);
            assert_eq!(width, 6, "{:?}", run.text);
            // Brackets are painted turned around in text from the right.
            let character = if run.character_x(0) > 0 { crate::bidi::mirrored(character) } else { character };
            lines.entry(run.y).or_default().push((x, character));
        }
    }
    lines.into_values().map(|mut line| {
        line.sort();
        let mut text = String::new();
        let mut end = line[0].0;
        for (x, character) in line {
            assert!(x >= end && (x - end) % 6 == 0, "{x} after {end}");
            text.extend(std::iter::repeat_n(' ', ((x - end) / 6) as usize));
            text.push(character);
            end = x + 6;
        }
        text
    }).collect()
}
fn left(layout: &Layout) -> Vec<i32> {
    let mut lines: BTreeMap<i32, i32> = BTreeMap::new();
    for run in &layout.runs { let x = lines.entry(run.y).or_insert(i32::MAX); *x = run.x.min(*x); }
    lines.into_values().collect()
}
fn line(body: &str) -> String { seen(&page("", body, 600).1).join("|") }

#[test]
fn a_line_has_the_order_of_its_levels() {
    assert_eq!(line("ab אבג cd"), "ab גבא cd");
    assert_eq!(line("ab אב גד ef"), "ab דג בא ef");
    // Numbers keep their order and go with the text before them.
    assert_eq!(line("אב 12 34 גד"), "דג 34 12 בא");
    assert_eq!(line("ab אב 12. cd"), "ab 12 בא. cd");
    // Words without a space between them, and brackets.
    assert_eq!(line("abאב(גד)ef"), "ab(דג)באef");
    assert_eq!(line("<p dir=rtl>ab אב, cd!</p>"), "!cd ,בא ab");
    assert_eq!(line("<p dir=rtl>(ab) אב</p>"), "בא (ab)");
}

#[test]
fn one_paragraph_reaches_over_inline_elements() {
    assert_eq!(line("ab <b>אב</b> <i>גד <u>הו</u></i> cd"), "ab וה דג בא cd");
    assert_eq!(line("ab<b>אב</b>גד"), "abדגבא");
    // A line break and a block end the paragraph. A comment does not.
    assert_eq!(line("אב 1<br>2 גד"), "1 בא|2 דג");
    assert_eq!(line("אב<!-- x --> 1<div>2 גד</div>3"), "1 בא|2 דג|3");
}

#[test]
fn elements_choose_how_their_text_takes_part() {
    // Without isolation the number goes to the other side of the name.
    assert_eq!(line("<span>אב</span> 1 cd"), "1 בא cd");
    assert_eq!(line("<bdi>אב</bdi> 1 cd"), "בא 1 cd");
    assert_eq!(line("<span dir=rtl>אב</span> 1 cd"), "בא 1 cd");
    assert_eq!(line("<span dir=rtl>ab !</span> cd"), "! ab cd");
    assert_eq!(line("<span dir=auto>אב !</span> cd"), "! בא cd");
    assert_eq!(line("<bdo dir=rtl>abc 12</bdo> d"), "21 cba d");
    assert_eq!(line("<bdo dir=ltr>אבג</bdo> d"), "אבג d");
    let styled = |style: &str, body: &str| seen(&page(style, body, 600).1).join("|");
    assert_eq!(styled("b{unicode-bidi:isolate}", "<b>אב</b> 1 cd"), "בא 1 cd");
    assert_eq!(styled("b{unicode-bidi:embed;direction:rtl}", "<b>ab !</b> 1 cd"), "1 ! ab cd");
    assert_eq!(styled("b{unicode-bidi:bidi-override;direction:rtl}", "<b>ab</b> cd"), "ba cd");
    assert_eq!(styled("bdi{unicode-bidi:normal}", "<bdi>אב</bdi> 1 cd"), "1 בא cd");
    // Each paragraph finds its own direction.
    assert_eq!(styled("p{unicode-bidi:plaintext;white-space:pre}", "<p>ab !\nאב !</p>"), "ab !|! בא");
    // A line break in an element that turns its text around ends nothing else.
    assert_eq!(line("<bdo dir=rtl>ab<br>cd</bdo>"), "ba|dc");
}

#[test]
fn lines_break_in_the_order_of_the_text() {
    // The narrowest box around a text is as wide as its longest word.
    for (body, width) in [("abאב גד", 24), ("<pre style=margin:0>abאב\nגד</pre>", 24)] {
        let (doc, layout) = page("div{width:0}span{display:inline-block}", &format!("<div><span id=box>{body}</span></div>"), 600);
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("box")).unwrap();
        assert_eq!(layout.border_rects[node].map(|rect| rect.width), Some(width), "{body}");
    }
    // Eight letters fit. The first words stay on the first line.
    let (_, layout) = page("", "<p dir=rtl>אב גד הו זח</p>", 50);
    assert_eq!((seen(&layout), left(&layout)), (vec!["וה דג בא".into(), "חז".into()], vec![2, 38]));
    let (_, layout) = page("", "<p>ab אב גד ef</p>", 50);
    assert_eq!(seen(&layout), ["ab דג בא", "ef"]);
    // Parts of one word stay together.
    let (_, layout) = page("", "<p>abcd efאב</p>", 50);
    assert_eq!(seen(&layout), ["abcd", "efבא"]);
}

#[test]
fn alignment_follows_the_direction() {
    let places = |style: &str, body: &str| left(&page(&format!("p{{margin:0}}{style}"), body, 100).1);
    assert_eq!(places("", "<p dir=rtl>אב</p><p>ab</p><p dir=rtl align=left>אב</p>"), [88, 0, 0]);
    assert_eq!(places("p{text-align:end}", "<p dir=rtl>אב</p><p>ab</p>"), [0, 88]);
    assert_eq!(places("div{text-align:start}", "<div dir=rtl><p>ab</p><p dir=ltr>ab</p></div>"), [88, 0]);
    assert_eq!(places("div{text-align:right}", "<div><p dir=rtl>ab</p><p>ab</p></div>"), [88, 88]);
    // Indentation begins on the right, and text that is too long goes left.
    assert_eq!(places("p{text-indent:10px}", "<p dir=rtl>אב</p>"), [78]);
    assert_eq!(places("p{white-space:nowrap}", "<p dir=rtl>אבגדהוזחטיכלמנסעפצ</p>"), [-8]);
}

#[test]
fn preserved_spaces_hang_at_the_end_of_the_line() {
    let (_, layout) = page("p{margin:0;white-space:pre-wrap}", "<p dir=rtl>אב  גד </p>", 100);
    assert_eq!(layout.runs[0].part(0, 1), (94, 6));
    let (_, layout) = page("p{margin:0;white-space:pre-wrap;text-align:left}", "<p dir=rtl>אב </p>", 100);
    assert_eq!((left(&layout), layout.runs[0].part(0, 1)), (vec![-6], (6, 6)));
    let (_, layout) = page("p{margin:0;white-space:pre}", "<p>ab אב  גד cd</p>", 600);
    assert_eq!(seen(&layout), ["ab דג  בא cd"]);
}

#[test]
fn trailing_form_feed_stands_at_the_left_edge_of_a_right_to_left_line() {
    let (_, layout) = page("p{margin:0;white-space:pre}", "<p dir=rtl>ab\u{c}cd</p>", 600);
    let place = |letter| layout.runs.iter().find_map(|run| {
        let at = run.text.chars().position(|c| c == letter)?;
        let (x, width) = run.part(at, at + 1);
        Some((run.y, x, width))
    }).unwrap();
    let (y, x, width) = place('\u{c}');
    let (ay, ax, _) = place('a');
    let (by, bx, _) = place('b');
    assert_eq!((ay, by), (y, y));
    assert!(width > 0 && x + width <= ax && ax < bx, "form feed at {x} with width {width}, a at {ax}, b at {bx}");
    assert!(place('c').0 > y);
}

#[test]
fn edges_of_inline_elements_stay_with_their_text() {
    let style = "b{padding:0 12px 0 6px;background:#0000ff}";
    let boxes = |body: &str| {
        let (_, layout) = page(style, body, 600);
        let mut boxes: Vec<(i32, i32)> = layout.items.iter().filter_map(|item| match item {
            PaintItem::Rect { x, width, color: 0x0000ff, .. } => Some((*x, *width)),
            _ => None,
        }).collect();
        boxes.sort();
        (boxes, seen(&layout))
    };
    assert_eq!(boxes("ab<b>cd</b>ef"), (vec![(12, 30)], vec!["ab cd  ef".into()]));
    // The element begins on its right side: 12 pixels there, 6 on the left.
    assert_eq!(boxes("<p dir=rtl style='text-align:left'>אב<b>גד</b>הו</p>"), (vec![(12, 30)], vec!["וה דג  בא".into()]));
    // Text of both directions divides the element. Its two edges stay outside.
    assert_eq!(boxes("ab <b>cd אב</b> גד"), (vec![(18, 18), (60, 24)], vec!["ab  cd דג בא".into()]));
}

#[test]
fn markers_stand_beside_the_side_where_their_item_begins() {
    let at = |body: &str| {
        let (_, layout) = page("li{word-spacing:0}", body, 200);
        layout.runs.iter().map(|run| (run.text.clone(), run.x, run.x + run.width())).collect::<Vec<_>>()
    };
    let runs = at("<ol><li>ab</ol>");
    // A space of three pixels keeps them apart.
    assert_eq!(runs, [("1.".into(), 17, 29), ("ab".into(), 32, 44)]);
    // The number keeps its order, and the point stands on its left side.
    let runs = at("<ol dir=rtl start=12><li>אב</ol>");
    assert_eq!(runs, [("12".into(), 177, 189), (".".into(), 171, 177), ("אב".into(), 156, 168)]);
    // The direction of the item counts, and not that of the text before it.
    let runs = at("<p dir=rtl>אב</p><ol><li>ab</ol>");
    assert_eq!(runs[1..], [("1.".into(), 17, 29), ("ab".into(), 32, 44)]);
}

#[test]
fn lists_and_descriptions_have_their_room_at_the_start() {
    let of = |style: &str, body: &str| page(style, body, 200).1.runs.last().map(|run| (run.x, run.x + run.width())).unwrap();
    assert_eq!(of("", "<ul dir=rtl><li>אב</ul>").1, 168);
    assert_eq!(of("", "<dl><dd>ab</dl>").0, 40);
    assert_eq!(of("", "<dl dir=rtl><dd>אב</dl>").1, 160);
    // What an author says about a side stays on that side.
    assert_eq!(of("ul{padding-right:0;padding-left:50px}", "<ul dir=rtl><li>אב</ul>").1, 200);
    assert_eq!(of("ul{padding-inline-start:20px}", "<ul dir=rtl><li>אב</ul>").1, 180);
}

#[test]
fn lines_that_find_their_direction_are_aligned_by_it() {
    let of = |style: &str| left(&page(&format!("p{{margin:0;white-space:pre;unicode-bidi:plaintext;{style}}}"), "<p>ab\nאב\n12</p>", 120).1);
    assert_eq!(of(""), [0, 108, 0]);
    assert_eq!(of("direction:rtl"), [0, 108, 0]);
    assert_eq!(of("text-align:end"), [108, 0, 108]);
    assert_eq!(of("text-align:left"), [0, 0, 0]);
    assert_eq!(of("text-align:center"), [54, 54, 54]);
}

/// The glyphs of the letters on each line in reading order. Beh is 6 on its
/// own, 2 at the begin of a word, 3 inside and 7 at the end. Alef is 4 on its
/// own and 1 at the end.
fn joined_forms(style: &str, body: &str, width: i32) -> (Vec<Vec<u16>>, Layout) {
    use crate::font::layout::tests::{lookup, single, table};
    let forms = table(b"arab", &[(b"fina", &[2]), (b"init", &[0]), (b"medi", &[1])], vec![
        lookup(1, 0, vec![single(&[(6, 2)])]), lookup(1, 0, vec![single(&[(6, 3)])]), lookup(1, 0, vec![single(&[(4, 1), (6, 7)])]),
    ]);
    let file = fixture_font_with(&[(0x628, 6), (0x627, 4), (0x64e, 5)], vec![(*b"GSUB", forms)]);
    let mut fonts = Book::empty();
    fonts.add("Join".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&file).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<style>body{{margin:0;font:10px/20px Join}}{style}</style><body>{body}</body>"));
    let layout = build_viewport_with_fonts(&doc, width, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts);
    let mut lines: BTreeMap<i32, Vec<u16>> = BTreeMap::new();
    for run in &layout.runs {
        let Some(shape) = &run.shaped else { continue };
        lines.entry(run.y).or_default().extend(shape.glyph_ids().filter(|id| [1, 2, 3, 4, 6, 7].contains(id)));
    }
    (lines.into_values().collect(), layout)
}

#[test]
fn letters_join_over_the_borders_of_elements() {
    let one = |style: &str, body: &str| {
        let (lines, _) = joined_forms(style, body, 600);
        assert_eq!(lines.len(), 1, "{body}");
        lines.concat()
    };
    for body in ["ببب", "ب<b>ب</b>ب", "<a href=x>بب</a>ب", "ب<i><b>ب</b></i>ب", "ب<b></b>ب<!-- -->ب", "ب<span style='position:absolute'></span>بب", "ب<b>بَ</b>ب"] {
        assert_eq!(one("b{color:red}", body), [2, 3, 7], "{body}");
        assert_eq!(one("b{color:red}body{white-space:pre-wrap}", body), [2, 3, 7], "{body}");
        assert_eq!(one("b{color:red}body{white-space:pre}", body), [2, 3, 7], "{body}");
    }
    assert_eq!(one("", "با<b>ب</b> <b>ب</b>ب"), [2, 1, 6, 2, 7]);
    assert_eq!(one("", "ب<b> ب</b>"), [6, 6]);
    // Not over a gap, an isolated element, a box or a line break.
    for style in ["margin-left:1px", "padding-left:1px", "border-left:1px solid", "margin-left:-1px"] {
        assert_eq!(one(&format!("b{{{style}}}"), "ب<b>ب</b>ب"), [6, 2, 7], "{style}");
    }
    for style in ["margin-right:1px", "padding-right:1px"] { assert_eq!(one(&format!("b{{{style}}}"), "ب<b>ب</b>ب"), [2, 7, 6], "{style}"); }
    assert_eq!(one("b{border-left:2px none;padding:3px 0;margin:4px 0}", "ب<b>ب</b>ب"), [2, 3, 7]);
    assert_eq!(one("", "ب<bdi>ب</bdi>ب"), [6, 6, 6]);
    assert_eq!(one("b{display:inline-block}", "ب<b>ب</b>ب"), [6, 6, 6]);
    assert_eq!(joined_forms("", "ب<br>ب", 600).0, [[6], [6]]);
    assert_eq!(joined_forms("b{display:block}", "ب<b>ب</b>ب", 600).0, [[6], [6], [6]]);
}

#[test]
fn lines_that_divide_a_word_keep_its_forms() {
    let whole = joined_forms("", &"ب".repeat(6), 600).1;
    let step = whole.runs[0].part(1, 2).1;
    for style in ["body{overflow-wrap:anywhere}", "body{overflow-wrap:anywhere;white-space:pre-wrap}"] {
        let (lines, layout) = joined_forms(style, &"ب".repeat(6), 2 * step + 1);
        assert_eq!(lines, [[2, 3], [3, 3], [3, 7]], "{style}");
        assert!(layout.runs.iter().all(|run| run.width() <= 2 * step + 1), "{style}");
    }
    // Ends of lines and tabs are not letters.
    assert_eq!(joined_forms("body{white-space:pre-wrap}", "بب\n\nب\tبب\r\nب<b>ب</b>", 600).0.concat(), [2, 7, 6, 2, 7, 2, 7]);
}

#[test]
fn the_width_of_joined_letters_is_that_of_their_line() {
    // The letter alone has another width than the letters that join.
    let width = |text: &str| joined_forms("", text, 600).1.runs[0].width();
    assert_ne!(width("ببب"), 3 * width("ب"));
    for (style, body) in [("", "ب<b>ب</b>ب"), ("white-space:pre-wrap", "ب<b>ب</b>ب"), ("white-space:pre", "با<b>ب</b>ب"), ("", "ببب")] {
        let (lines, layout) = joined_forms(&format!("p{{display:inline-block;margin:0;background:#0000ff;{style}}}"), &format!("<p>{body}</p>"), 600);
        assert_eq!(lines.len(), 1, "{style} {body}");
        let width: i32 = layout.runs.iter().map(|run| run.width()).sum();
        let room = layout.items.iter().find_map(|item| match item { PaintItem::Rect { width, color: 0x0000ff, .. } => Some(*width), _ => None }).unwrap();
        assert_eq!(room, width, "{style} {body}");
    }
}

#[test]
fn pictures_with_a_direction_are_strong() {
    // The places of a picture, and of the text before and after it.
    let of = |style: &str, before: &str, tag: &str, after: &str| {
        let (_, layout) = page(&format!("{style}.p{{width:6px;height:9px}}"), &format!("<p style='margin:0'>{before} {tag} {after}"), 600);
        let picture = layout.items.iter().find_map(|item| match item { PaintItem::Image { x, .. } => Some(*x), _ => None });
        (layout.runs.first().unwrap().x, picture, layout.runs.last().unwrap().x)
    };
    let img = "<img class=p>";
    // Between words from the right a neutral one follows them.
    for style in ["", "img{unicode-bidi:normal}", "img{unicode-bidi:isolate}", "img{unicode-bidi:isolate-override}", "img{unicode-bidi:plaintext}", "img{unicode-bidi:embed;direction:rtl}", "img{unicode-bidi:bidi-override;direction:rtl}"] {
        assert_eq!(of(style, "אב", img, "גד"), (30, Some(18), 0), "{style}");
    }
    for style in ["img{unicode-bidi:embed}", "img{unicode-bidi:bidi-override}"] {
        assert_eq!(of(style, "אב", img, "גד"), (0, Some(18), 30), "{style}");
        // Only what is replaced and in the line counts so.
        assert_eq!(of(&format!("{style}img{{display:inline-block}}"), "אב", img, "גד"), (30, Some(18), 0), "{style}");
    }
    // A number after a picture from the right goes to its left side.
    assert_eq!(of("", "ab", img, "12"), (0, Some(18), 30));
    assert_eq!(of("img{unicode-bidi:embed;direction:rtl}", "ab", img, "12"), (0, Some(36), 18));
}

#[test]
fn forced_ends_close_and_open_only_what_elements_say() {
    // Isolates and embeddings go on behind the end of a line.
    assert_eq!(line("<bdi dir=rtl>ab !<br>cd !</bdi> 1"), "! ab|! cd 1");
    assert_eq!(line("<bdo dir=rtl><bdi>ab<br>cd</bdi> ef</bdo>"), "ab|fe cd");
    // A control in the text ends with its paragraph.
    let (_, layout) = page("", "\u{202e}ab <i>cd</i><br>ef gh", 600);
    let x = |text: &str| layout.runs.iter().find(|run| run.text.contains(text)).unwrap().x;
    assert!(x("cd") < x("ab") && x("ef") < x("gh"));
    // An open isolate in the text of an element reaches over its end.
    let (_, layout) = page("p{white-space:pre;unicode-bidi:plaintext;margin:0}", "<p>אב ab\nab אב\n\n12 אב</p>", 600);
    assert_eq!(seen(&layout), ["ab בא", "ab בא", "בא 12"]);
}

#[test]
fn wrapped_mixed_direction_runs_keep_hit_positions_at_both_logical_edges() {
    let (_, layout) = page("", "<p>ab \u{5d0}\u{5d1} \u{5d2}\u{5d3} ef</p>", 50);
    assert_eq!(seen(&layout), ["ab \u{5d3}\u{5d2} \u{5d1}\u{5d0}", "ef"]);
    for run in &layout.runs {
        let end = run.text.chars().count();
        assert_eq!(run.character_at(run.character_x(0)), 0, "{:?}", run.text);
        assert_eq!(run.character_at(run.character_x(end)), end, "{:?}", run.text);
    }
}

/// Isolated parts keep their place between the texts around them.
/// https://www.unicode.org/reports/tr9/#X5a
#[test]
fn isolated_parts_stand_between_their_neighbors() {
    assert_eq!(line("<p dir=rtl><bdi>ab</bdi>cd<bdi>ef</bdi></p>"), "efcdab");
    assert_eq!(line("<p dir=rtl><bdi>ab</bdi> cd <bdi>ef</bdi></p>"), "ef cd ab");
    assert_eq!(line("אב<bdi>גד</bdi>12"), "12דגבא");
    assert_eq!(line("<p dir=rtl>ab<bdi></bdi>cd</p>"), "abcd");
    // Random parts, compared with the algorithm over the text and its marks.
    let mut state = 11u32;
    let mut next = |most: u32| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) % most };
    let mut differ = 0;
    for round in 0..3_000 {
        let rtl = round % 2 == 1;
        let (mut body, mut plain, mut open) = (String::new(), String::new(), Vec::new());
        for _ in 0..3 + next(9) {
            match next(6) {
                0 | 1 if open.len() < 4 => {
                    let (tag, mark) = [("<bdi dir=rtl>", '\u{2067}'), ("<bdi dir=ltr>", '\u{2066}'), ("<bdi>", '\u{2068}')][next(3) as usize];
                    body.push_str(tag);
                    plain.push(mark);
                    open.push(());
                }
                2 if open.pop().is_some() => { body.push_str("</bdi>"); plain.push('\u{2069}'); }
                _ => {
                    let text = ["ab", "אב", "12", "c,", "ג", " "][next(6) as usize];
                    if text == " " && plain.chars().rev().find(|character| !matches!(character, '\u{2066}'..='\u{2069}')).is_none_or(|character| character == ' ') { continue; }
                    body.push_str(text);
                    plain.push_str(text);
                }
            }
        }
        body.push('z');
        plain.push('z');
        for _ in open { body.push_str("</bdi>"); plain.push('\u{2069}'); }
        let characters: Vec<char> = plain.chars().collect();
        let levels = crate::bidi::levels(&characters, Some(rtl));
        let show = |marks: bool| {
            let kept: Vec<usize> = (0..characters.len()).filter(|&at| marks || !matches!(characters[at], '\u{2066}'..='\u{2069}')).collect();
            crate::bidi::order(&kept.iter().map(|&at| levels[at]).collect::<Vec<_>>()).into_iter().map(|at| characters[kept[at]]).filter(|character| !matches!(character, '\u{2066}'..='\u{2069}')).collect::<String>()
        };
        differ += usize::from(show(true) != show(false));
        assert_eq!(line(&format!("<p dir={}>{body}</p>", if rtl { "rtl" } else { "ltr" })), show(true).trim(), "{rtl} {body}");
    }
    assert!(differ > 200, "{differ}");
}

#[test]
fn stretched_room_between_isolated_parts_is_in_neither() {
    // Three letters of 12 pixels on a line of 60.
    let page = |style: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px}}bdi{{direction:ltr}}</style><div style='text-align-last:justify;{style}'><bdi>一</bdi><bdi>二</bdi><bdi>三</bdi></div>"));
        layout(&doc, 60).runs.iter().map(|run| (run.text.clone(), run.x)).collect::<Vec<_>>()
    };
    let wanted = |places: [(&str, i32); 3]| places.map(|(text, x)| (text.to_string(), x)).to_vec();
    assert_eq!(page(""), wanted([("一", 0), ("二", 24), ("三", 48)]));
    assert_eq!(page("direction:rtl"), wanted([("一", 48), ("二", 24), ("三", 0)]));
}
