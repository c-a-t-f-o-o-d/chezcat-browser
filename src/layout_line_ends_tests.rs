use super::*;

const STYLE: &str = "<!doctype html><style>body{margin:0;font-size:16px;line-height:20px}.b{width:100px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}</style>";

fn page(markup: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("{STYLE}{markup}"));
    let page = build_viewport(&doc, 600, 400, 1.0, &HashMap::new(), &HashMap::new());
    (doc, page)
}

/// The letters and marks that are seen, by lines and from the left, with the
/// place of the first. One that is cut has `~` before it, and a mark is in
/// brackets.
fn seen(page: &Layout) -> String {
    let ends = page.seen_line_ends([0, 10_000], false);
    let mut found: Vec<(i32, i32, String)> = Vec::new();
    for (index, item) in page.items.iter().enumerate() {
        let PaintItem::Text(run) = *item else { continue };
        let (run, letters) = (&page.runs[run], page.runs[run].text.chars().collect::<Vec<_>>());
        let mut clip = page.paint_clip(index).unwrap_or(ClipRect { left: -FAR, top: -FAR, right: FAR, bottom: FAR });
        if let Some(end) = ends.clip(index) { clip = clip.intersect(end); }
        for (at, letter) in letters.iter().enumerate() {
            let (one, other) = (run.x + run.character_x(at), run.x + run.character_x(at + 1));
            let (left, right) = (one.min(other), one.max(other));
            if *letter == ' ' || right <= clip.left || left >= clip.right { continue; }
            found.push((run.y, left, format!("{}{letter}", if left < clip.left || right > clip.right { "~" } else { "" })));
        }
    }
    for mark in &ends.marks { found.push((mark.at[1], mark.at[0], format!("[{}]", mark.run.text))); }
    found.sort();
    found.chunk_by(|one, other| one.0 == other.0)
        .map(|line| format!("{} {}", line[0].1, line.iter().map(|part| part.2.as_str()).collect::<String>())).collect::<Vec<_>>().join(" / ")
}

#[test]
fn a_mark_stands_for_what_does_not_fit() {
    for (markup, wanted) in [
        ("<div class=b>abcdefgh", "0 abcdefgh"),
        ("<div class=b>abcdefghijkl", "0 abcdefg[\u{2026}]"),
        ("<div class=b style='text-overflow:clip'>abcdefghijkl", "0 abcdefgh~i"),
        // Only a block that clips its lines has marks.
        ("<div class=b style='overflow:visible'>abcdefghijkl", "0 abcdefghijkl"),
        ("<div class=b style='overflow:clip'>abcdefghijkl", "0 abcdefg[\u{2026}]"),
        ("<div class=b style='overflow:auto'>abcdefghijkl", "0 abcdefg[\u{2026}]"),
        ("<div class=b style='overflow-x:visible;overflow-y:clip'>abcdefghijkl", "0 abcdefghijkl"),
        // Each line has its own, and a line that fits has none.
        ("<div class=b>abcdefghijkl<br>abc<br>mnopqrstuvwx", "0 abcdefg[\u{2026}] / 0 abc / 0 mnopqrs[\u{2026}]"),
        ("<div class=b style='white-space:normal'>ab abcdefghijkl cd", "0 ab / 0 abcdefg[\u{2026}] / 0 cd"),
        // A string is a mark too, and can be longer.
        ("<div class=b style='text-overflow:\"--\"'>abcdefghijkl", "0 abcdef[--]"),
        ("<div class=b style='text-overflow:\"\"'>abcdefghijkl", "0 abcdefgh"),
        // The content box is the edge, and the letters end before the padding.
        ("<div class=b style='padding:0 20px;border:1px solid;width:60px'>abcdefghijkl", "21 abcd[\u{2026}]"),
        // The text of a button and of a cell.
        ("<table cellspacing=0><td class=b style='padding:0;text-indent:-24px;text-overflow:\"<\" clip'>abcdef", "0 [<]def"),
        ("<span class=b style='display:inline-block'>abcdefghijkl</span>", "0 abcdefg[\u{2026}]"),
        // Blocks that hold no lines themselves pass nothing on.
        ("<div class=b><p style='margin:0'>abcdefghijkl", "0 abcdefgh~i"),
        ("<div class=b><p style='margin:0;overflow:hidden;text-overflow:inherit'>abcdefghijkl", "0 abcdefg[\u{2026}]"),
        ("<div class=b><div>abcdefghijkl</div>mnopqrstuvwx", "0 abcdefgh~i / 0 mnopqrs[\u{2026}]"),
        ("<div class=b style='display:flex'>abcdefghijkl", "0 abcdefgh~i"),
        // Room that is left over after the letters needs no mark.
        ("<div class=b>abcdefgh <i></i>", "0 abcdefgh"),
    ] {
        assert_eq!(seen(&page(markup).1), wanted, "{markup}");
    }
}

#[test]
fn letters_go_together_and_the_first_one_stays() {
    for (markup, wanted) in [
        // The first letter is cut and not left out.
        ("<div class=b style='width:10px'>abc", "0 ~a[\u{2026}]"),
        ("<div class=b style='width:20px'>abc", "0 a[\u{2026}]"),
        ("<div class=b style='width:20px;text-overflow:\"-----\"'>abc", "0 a[-----]"),
        ("<div class=b style='width:20px' dir=rtl>abc", "-4 [\u{2026}]c"),
        // Signs over a letter go with it.
        ("<div class=b>abcdefe\u{301}hijkl", "0 abcdef[\u{2026}]"),
        // Elements of a line do not divide it.
        ("<div class=b>abcd<b>ef</b><i>ghijkl", "0 abcdefg[\u{2026}]"),
    ] {
        assert_eq!(seen(&page(markup).1), wanted, "{markup}");
    }
}

#[test]
fn boxes_of_a_line_are_left_out_as_one() {
    let boxed = |width: i32| format!("<div class=b>ab<span style='display:inline-block;width:{width}px;background:red'>cd</span><span style='display:inline-block;width:24px;background:lime'>ef</span>ghijk");
    for (width, wanted) in [(24, "0 abcdefg[\u{2026}]"), (48, "0 abcd[\u{2026}]"), (64, "0 abcd[\u{2026}]"), (70, "0 ab[\u{2026}]")] {
        let markup = boxed(width);
        let (_, page) = page(&markup);
        assert_eq!(seen(&page), wanted, "{width}");
        // The colors behind the letters go with them.
        let ends = page.seen_line_ends([0, 400], false);
        let colors: Vec<bool> = page.items.iter().enumerate().filter(|(_, item)| matches!(item, PaintItem::Rect { color: 0xff0000 | 0x00ff00, .. }))
            .map(|(index, item)| { let PaintItem::Rect { x, width, .. } = *item else { unreachable!() }; ends.clip(index).is_none_or(|clip| clip.right >= x + width) }).collect();
        assert_eq!(colors, [width != 70, width == 24], "{width}");
    }
    // A mark at the end of an inline block is its own.
    let (_, page) = page("<div class=b style='width:200px'>ab<span class=b style='display:inline-block'>cdefghijklmn</span>opqrstuvw");
    assert_eq!(seen(&page), "24 cdefghi[\u{2026}] / 0 abopqrs[\u{2026}]");
}

#[test]
fn the_end_follows_the_direction_of_the_block() {
    for (markup, wanted) in [
        ("<div class=b dir=rtl>abcdefghijkl", "4 [\u{2026}]fghijkl"),
        ("<div class=b dir=rtl>abc", "64 abc"),
        ("<div class=b dir=rtl style='text-overflow:clip'>abcdefghijkl", "-8 ~defghijkl"),
        // Two values are for the left and the right side.
        ("<div class=b dir=rtl style='text-overflow:clip ellipsis'>abcdefghijkl", "-8 ~defghijkl"),
        ("<div class=b dir=rtl style='text-overflow:\"<\" \">\"'>abcdefghijkl", "4 [<]fghijkl"),
        ("<div class=b style='text-overflow:\"<\" \">\"'>abcdefghijkl", "0 abcdefg[>]"),
        ("<div class=b style='text-indent:-24px;text-overflow:\"<\" \">\"'>abcdefghijkl", "0 [<]defghi[>]"),
        ("<div class=b style='text-indent:-24px'>abcdefghijkl", "0 cdefghi[\u{2026}]"),
        ("<div class=b style='text-indent:-24px;text-overflow:clip ellipsis'>abcdef", "0 cdef"),
    ] {
        assert_eq!(seen(&page(markup).1), wanted, "{markup}");
    }
}

#[test]
fn letters_to_the_left_are_left_out_where_they_are_seen() {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain((0x61..=0x7a).filter(|code| *code != 0x6f)).chain(0x30..=0x39).chain([0x2026]).map(|code| (code, 4)).collect();
    let mut fonts = crate::fonts::Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    // Each letter is 6 pixels wide. The line reads 123 and then the letters
    // from the last to the first.
    for (direction, mark, wanted) in [("ltr", "ellipsis", "0 123\u{5d2}[\u{2026}]"), ("rtl", "ellipsis", "0 [\u{2026}]3\u{5d2}\u{5d1}\u{5d0}"),
        // A string is a text of its own and has its own direction.
        ("ltr", "'\u{5d3}1'", "0 123[1][\u{5d3}]"), ("rtl", "'a\u{5d3}'", "0 [a][\u{5d3}]\u{5d2}\u{5d1}\u{5d0}")] {
        let doc = crate::html::parse(&format!("{STYLE}<div class=b dir={direction} style=\"font:10px/20px One;width:30px;text-overflow:{mark}\">\u{5d0}\u{5d1}\u{5d2}123"));
        let page = build_viewport_with_fonts(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts);
        assert_eq!(seen(&page), wanted, "{direction} {mark}");
    }
}

#[test]
fn marks_follow_the_scrolling() {
    let (doc, mut page) = page("<div id=b class=b style='overflow:auto'>abcdefghijkl</div><div style='height:900px'>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("b")).unwrap();
    for (offset, wanted) in [(0, "0 abcdefg[\u{2026}]"), (12, "0 bcdefgh[\u{2026}]"), (20, "4 cdefghi[\u{2026}]"), (43, "5 efghij[\u{2026}]"), (44, "-8 ~defghijkl"), (0, "0 abcdefg[\u{2026}]")] {
        page.set_nested_scroll_x(&doc, node, offset);
        // A letter at the other side is cut by the box.
        let seen = seen(&page);
        let seen = if offset == 44 { seen } else { seen.replace("-8 ~b", "4 ").replace("-7 ~d", "5 ") };
        assert_eq!(seen, wanted, "{offset}");
    }
    page.set_nested_scroll_x(&doc, node, 0);
    // The places of the letters and the areas to scroll are those of a box
    // without marks.
    let (plain_doc, plain) = self::page("<div id=b class=b style='overflow:auto;text-overflow:clip'>abcdefghijkl</div><div style='height:900px'>");
    assert_eq!(plain_doc.nodes.len(), doc.nodes.len());
    assert_eq!(page.runs.iter().map(|run| (run.x, run.y, run.width(), run.text.clone())).collect::<Vec<_>>(), plain.runs.iter().map(|run| (run.x, run.y, run.width(), run.text.clone())).collect::<Vec<_>>());
    assert_eq!((page.height, page.scroll_widths[node]), (plain.height, plain.scroll_widths[node]));
}

#[test]
fn marks_lie_along_vertical_lines() {
    for (mode, rtl, at) in [("vertical-rl", false, [0, 84]), ("vertical-lr", false, [0, 84]), ("vertical-rl", true, [0, 4]), ("sideways-lr", false, [0, 4])] {
        let (_, page) = page(&format!("<div class=b style='writing-mode:{mode};width:20px;height:100px;direction:{}'>abcdefghijkl", if rtl { "rtl" } else { "ltr" }));
        let ends = page.seen_line_ends([0, 400], false);
        assert_eq!(ends.marks.len(), 1, "{mode}");
        let (mark, run) = (&ends.marks[0], &page.runs[0]);
        assert_eq!((mark.at[1], mark.run.quarters), (at[1], run.quarters), "{mode}");
        assert_eq!(mark.at[0], run.x, "{mode}");
        let item = page.items.iter().position(|item| matches!(item, PaintItem::Text(_))).unwrap();
        let clip = ends.clip(item).unwrap();
        if at[1] == 84 { assert_eq!(clip.bottom, 84); } else { assert_eq!(clip.top, 16); }
    }
}

#[test]
fn a_fade_reaches_from_the_edge() {
    for (value, direction, wanted) in [
        ("fade", "ltr", [84, 100, 1]), ("fade(30px)", "ltr", [70, 100, 1]), ("fade(50%)", "ltr", [50, 100, 1]), ("fade(200%)", "ltr", [0, 100, 1]),
        ("fade(calc(10% + 1em))", "rtl", [0, 26, -1]), ("fade", "rtl", [0, 16, -1]),
    ] {
        let (_, page) = page(&format!("<div class=b dir={direction} style='text-overflow:{value}'>abcdefghijkl"));
        let ends = page.seen_line_ends([0, 400], false);
        let item = page.items.iter().position(|item| matches!(item, PaintItem::Text(_))).unwrap();
        let [fade] = ends.fades(item) else { panic!("{value}") };
        assert_eq!([fade.area.left, fade.area.right, fade.toward[0]], wanted, "{value} {direction}");
        assert!(ends.marks.is_empty() && fade.area.top <= 0 && fade.area.bottom >= 20);
        // Nearly all is left on the inner side, and nearly nothing at the edge.
        let (inner, edge) = if wanted[2] == 1 { (wanted[0], wanted[1] - 1) } else { (wanted[1] - 1, wanted[0]) };
        assert!(fade.left(inner, 5) > 0.95 && fade.left(edge, 5) < 0.05, "{value}");
    }
    for (value, text) in [("fade(0)", "abcdefghijkl"), ("fade(-5px)", "abcdefghijkl"), ("fade", "abc")] {
        let (_, page) = page(&format!("<div class=b style='text-overflow:{value}'>{text}"));
        let ends = page.seen_line_ends([0, 400], false);
        assert!((0..page.items.len()).all(|item| ends.fades(item).is_empty() && ends.clip(item).is_none()), "{value} {text}");
    }
}

#[test]
fn marks_move_with_their_block() {
    let lines = |markup: &str| { let (_, page) = page(markup); let ends = page.seen_line_ends([0, 400], false); ends.marks.iter().map(|mark| mark.at).collect::<Vec<_>>() };
    let [base] = lines("<div class=b>abcdefghijkl")[..] else { panic!() };
    for style in ["position:relative;left:30px;top:50px", "position:absolute;left:30px;top:50px", "position:fixed;left:30px;top:50px", "transform:translate(30px,50px)", "translate:30px 50px", "margin:50px 30px"] {
        assert_eq!(lines(&format!("<div class=b style='{style}'>abcdefghijkl")), [[base[0] + 30, base[1] + 50]], "{style}");
    }
    // A part of the line that is moved away leaves the mark where it is.
    assert_eq!(lines("<div class=b><span style='position:relative;top:5px'>abcdefg</span>hijkl"), [base]);
    // Hidden elements keep their room, and the block keeps its mark.
    assert_eq!(lines("<div class=b>abc<span style='visibility:hidden'>defghijkl</span>"), [base]);
    assert!(lines("<div class=b style='visibility:hidden'>abcdefghijkl").is_empty());
}

#[test]
fn a_mark_looks_like_the_text_of_its_block() {
    let (_, page) = page("<div class=b style='color:#123456;text-decoration:underline'>ab<span style='color:red;font-size:20px'>cdefghijkl");
    let ends = page.seen_line_ends([0, 400], true);
    let mark = &ends.marks[0];
    assert_eq!((mark.run.color, mark.run.scale), (0x123456, page.runs[0].scale));
    assert!(mark.run.lines.as_ref().is_some_and(|lines| (lines[0].from, lines[0].to) == (0, 12)));
    assert_eq!(mark.at[1], page.runs[0].y);
    // It knows what it stands for.
    let hidden: String = mark.hides.iter().map(|&(run, [from, to])| page.runs[run].text.chars().skip(from).take(to - from).collect::<String>()).collect();
    assert!("cdefghijkl".ends_with(&hidden) && hidden.len() >= 4, "{hidden}");
    assert!(page.seen_line_ends([0, 400], false).marks[0].hides.is_empty());
    // Lines far away cost nothing.
    assert!(page.seen_line_ends([300, 400], false).marks.is_empty());
}

#[test]
fn room_is_found_for_two_marks() {
    let units: Vec<[i32; 2]> = (0..10).map(|at| [at * 10, at * 10 + 10]).collect();
    let cut = |sides, rtl, widths| { let cut = super::cut(&units, sides, rtl, widths, [false; 2]); (cut.left, cut.marks) };
    assert_eq!(cut([0, 100], false, [Some(10), Some(10)]), ([None; 2], [None; 2]));
    assert_eq!(cut([25, 75], false, [Some(10), Some(10)]), ([Some(40), Some(60)], [Some(30), Some(60)]));
    assert_eq!(cut([25, 75], false, [None, Some(10)]), ([None, Some(60)], [None, Some(60)]));
    assert_eq!(cut([25, 75], true, [Some(60), None]), ([Some(70), None], [Some(10), None]));
    assert_eq!(cut([200, 300], false, [Some(10), Some(10)]), ([Some(200), None], [Some(190), None]));
}
