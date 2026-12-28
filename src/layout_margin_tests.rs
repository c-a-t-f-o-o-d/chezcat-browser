//! Vertical margins that meet become one margin.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/box.html#collapsing-margins
use super::*;

/// The top border edge and the height of every element with an id, below the
/// top of the page. The body has no margin; a line is 20 pixels high.
fn edges(css: &str, body: &str) -> Vec<(String, i32, i32)> {
    let doc = crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}{css}</style><body>{body}</body>"));
    let page = layout(&doc, 400);
    (0..doc.nodes.len()).filter_map(|node| {
        let rect = page.border_rects[node].as_ref()?;
        Some((doc.attr(node, "id")?.to_owned(), rect.y, rect.height))
    }).collect()
}

fn check(css: &str, body: &str, wanted: &[(&str, i32, i32)]) {
    let wanted: Vec<_> = wanted.iter().map(|&(id, y, height)| (id.to_owned(), y, height)).collect();
    assert_eq!(edges(css, body), wanted, "{css} {body}");
}

#[test]
fn margins_of_neighbours_meet() {
    for (first, second, gap) in [("10px", "30px", 30), ("30px", "10px", 30), ("20px", "20px", 20), ("30px", "-10px", 20), ("-10px", "30px", 20), ("-10px", "-15px", -15), ("0", "0", 0)] {
        check(&format!("#a{{margin-bottom:{first}}}#b{{margin-top:{second}}}"), "<div id=a>x</div><div id=b>y</div>", &[("a", 0, 20), ("b", 20 + gap, 20)]);
    }
}

#[test]
fn the_first_and_the_last_child_share_the_margin_of_their_parent() {
    check("#p{margin:10px 0}#c{margin:25px 0}", "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 25, 20), ("c", 25, 20), ("n", 70, 20)]);
    // A border or padding keeps them apart, each on its own side.
    check("#p{padding-top:1px}#c{margin:25px 0}", "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 0, 46), ("c", 26, 20), ("n", 71, 20)]);
    check("#p{border-bottom:2px solid}#c{margin:25px 0}", "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 25, 47), ("c", 25, 20), ("n", 72, 20)]);
    // A line in front keeps the top apart, and white space alone is no line.
    check("#c{margin-top:25px}", "<div id=p>x<div id=c>x</div></div>", &[("p", 0, 65), ("c", 45, 20)]);
    check("#c{margin-top:25px}", "<div id=p> <!-- --> <div id=c>x</div></div>", &[("p", 25, 20), ("c", 25, 20)]);
}

#[test]
fn a_height_keeps_the_bottom_margin_inside() {
    check("#p{height:50px}#c{margin-bottom:40px}", "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 0, 50), ("c", 0, 20), ("n", 50, 20)]);
    check("#p{min-height:50px}#c{margin-bottom:40px}", "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 0, 60), ("c", 0, 20), ("n", 60, 20)]);
}

#[test]
fn margins_go_through_an_empty_box() {
    check("#e{margin:10px 0 30px}#b{margin-top:20px}", "<div id=a>x</div><div id=e></div><div id=b>y</div>", &[("a", 0, 20), ("e", 30, 0), ("b", 50, 20)]);
    check("#e{margin:10px 0 30px;height:0}#e2{margin:-5px 0}", "<div id=a>x</div><div id=e><div id=e2></div></div><div id=b>y</div>", &[("a", 0, 20), ("e", 25, 0), ("e2", 25, 0), ("b", 45, 20)]);
    // Each of these gives the box an inside that separates its two margins.
    for own in ["border-top:0 solid;padding-top:1px", "min-height:1px", "height:1px", "border-bottom:1px solid"] {
        check(&format!("#e{{margin:10px 0 30px;{own}}}"), "<div id=a>x</div><div id=e></div><div id=b>y</div>", &[("a", 0, 20), ("e", 30, 1), ("b", 61, 20)]);
    }
    // At the start of a parent its place is the one of the parent.
    check("#e{margin:10px 0}#c{margin-top:25px}", "<div id=p><div id=e></div><div id=c>x</div></div>", &[("p", 25, 20), ("e", 25, 0), ("c", 25, 20)]);
}

#[test]
fn a_box_with_its_own_flow_keeps_the_margins_of_its_children() {
    for own in ["overflow:hidden", "overflow:auto", "display:flex;flex-direction:column", "display:grid"] {
        check(&format!("#p{{margin:10px 0;{own}}}#c{{margin:25px 0}}"), "<div id=p><div id=c>x</div></div><div id=n>y</div>", &[("p", 10, 70), ("c", 35, 20), ("n", 90, 20)]);
    }
    // Its own margins still meet those of its neighbours.
    check("#p{margin:10px 0 30px;overflow:hidden}#n{margin-top:20px}", "<div id=p>x</div><div id=n>y</div>", &[("p", 10, 20), ("n", 60, 20)]);
    // Boxes in a row do not share margins, and neither do absolute ones.
    check("span{display:inline-block;margin:10px 0}", "<div id=p><span id=s>x</span></div><div id=n>y</div>", &[("p", 0, 40), ("s", 10, 20), ("n", 40, 20)]);
}

#[test]
fn the_root_keeps_its_margins() {
    let doc = crate::html::parse("<!doctype html><style>html{margin:10px 0}body{margin:20px 0}p{margin:30px 0}</style><body><p id=t>x</p></body>");
    let page = layout(&doc, 400);
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    assert_eq!(page.border_rects[node].as_ref().unwrap().y, 40);
}

#[test]
fn an_absolute_box_stands_where_it_would_be_and_changes_nothing() {
    check("#a{position:absolute}#b{margin-top:30px}div{margin-bottom:10px}", "<div>x</div><i id=a>o</i><div id=b>y</div>", &[("a", 30, 20), ("b", 50, 20)]);
}

/// https://html.spec.whatwg.org/multipage/rendering.html#margin-collapsing-quirks
#[test]
fn pages_in_quirks_mode_begin_without_a_default_margin() {
    let edges = |source: &str| {
        let doc = crate::html::parse(source);
        let page = layout(&doc, 400);
        (0..doc.nodes.len()).filter_map(|node| Some((doc.attr(node, "id")?.to_owned(), page.border_rects[node].as_ref()?.y))).collect::<Vec<_>>()
    };
    let at = |list: &[(&str, i32)]| list.iter().map(|&(id, y)| (id.to_owned(), y)).collect::<Vec<_>>();
    // The body keeps its own 8 pixels. The second paragraph keeps its margin.
    let body = "<body> <!-- --> <p id=a>x</p><p id=b>y</p></body>";
    assert_eq!(edges(body), at(&[("a", 8), ("b", 44)]));
    assert_eq!(edges(&format!("<!doctype html>{body}")), at(&[("a", 16), ("b", 52)]));
    // Text or an element in front of it, and another parent, change nothing.
    assert_eq!(edges("<body>t<p id=a>x</p>"), at(&[("a", 44)]));
    assert_eq!(edges("<body><i></i><p id=a>x</p>"), at(&[("a", 16)]));
    assert_eq!(edges("<body><div><p id=a>x</p></div>"), at(&[("a", 16)]));
    // The rule belongs to the browser, so the page can set a margin.
    assert_eq!(edges("<style>p{margin:30px 0}</style><body><p id=a>x</p>"), at(&[("a", 30)]));
    // Equal paragraphs with equal rules do not share the result.
    assert_eq!(edges("<body><p id=a class=c>x</p><p id=b class=c>x</p><p id=c class=c>x</p>"), at(&[("a", 8), ("b", 44), ("c", 80)]));
}

#[test]
fn cells_in_quirks_mode_have_no_default_margins_at_their_edges() {
    let height = |source: &str| {
        let doc = crate::html::parse(source);
        let page = layout(&doc, 400);
        (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).and_then(|node| page.border_rects[node].as_ref().map(|rect| rect.height)).unwrap()
    };
    let cell = |inner: &str| format!("<table cellspacing=0 cellpadding=0><tr><td id=t>{inner}</table>");
    assert_eq!(height(&cell("<p>x</p>")), 20);
    assert_eq!(height(&cell("<p>x</p><p>y</p>")), 56);
    // Only a paragraph loses the margin at the end.
    assert_eq!(height(&cell("<ul><li>x</ul>")), 36);
    // An empty one at the end loses the upper margin, and a paragraph both.
    assert_eq!(height(&cell("x<ul></ul>")), 36);
    assert_eq!(height(&cell("x<p></p>")), 20);
    assert_eq!(height(&format!("<!doctype html>{}", cell("<p>x</p>"))), 52);
}

/// A block for the comparison with the definitions of the standard.
#[derive(Clone, Default)]
struct Block { parent: usize, children: Vec<usize>, margin: [i32; 2], padding: [i32; 2], height: Option<i32>, least: i32, line: bool, hidden: bool }

/// The places by the definitions: which margins adjoin is asked for each pair,
/// and all that adjoin, also through others, are one group with one size.
struct Definition<'a> { blocks: &'a [Block], group: Vec<usize>, base: HashMap<usize, i32>, cursor: i32, found: Vec<[i32; 2]> }

impl Definition<'_> {
    fn through(blocks: &[Block], at: usize) -> bool {
        let block = &blocks[at];
        block.padding == [0, 0] && block.height.unwrap_or(0) == 0 && block.least == 0 && !block.line && !block.hidden
            && block.children.iter().all(|&child| Self::through(blocks, child))
    }

    /// The top and the height of each block. Margin `2 * n` is the upper one
    /// of block `n`, and the next number is its lower one.
    fn places(blocks: &[Block]) -> Vec<[i32; 2]> {
        let mut group: Vec<usize> = (0..blocks.len() * 2).collect();
        let mut join = |a: usize, b: usize| { let (from, to) = (group[a], group[b]); for entry in &mut group { if *entry == from { *entry = to; } } };
        for (at, block) in blocks.iter().enumerate() {
            if let (Some(&first), Some(&last)) = (block.children.first(), block.children.last()) {
                if block.padding[0] == 0 && !block.hidden { join(2 * at, 2 * first); }
                if block.padding[1] == 0 && !block.hidden && block.height.is_none() && block.least == 0 { join(2 * at + 1, 2 * last + 1); }
            }
            for pair in block.children.windows(2) { join(2 * pair[0] + 1, 2 * pair[1]); }
            if Self::through(blocks, at) { join(2 * at, 2 * at + 1); }
        }
        let mut all = Definition { blocks, group, base: HashMap::new(), cursor: 0, found: vec![[0; 2]; blocks.len()] };
        all.walk(0);
        all.found
    }

    fn margin(&mut self, margin: usize) {
        let group = self.group[margin];
        let base = *self.base.entry(group).or_insert(self.cursor);
        let sizes = (0..self.group.len()).filter(|&other| self.group[other] == group).map(|other| self.blocks[other / 2].margin[other % 2]);
        self.cursor = base + sizes.clone().max().unwrap().max(0) + sizes.min().unwrap().min(0);
    }

    fn walk(&mut self, at: usize) {
        let block = &self.blocks[at];
        self.margin(2 * at);
        if Self::through(self.blocks, at) {
            for &child in &block.children { self.walk(child); }
            self.margin(2 * at + 1);
            // It stands where it would with a border below, or at the top of
            // its parent when it shares the upper margin of that one.
            let parent = block.parent;
            self.found[at] = if at != parent && self.group[2 * at] == self.group[2 * parent] { [i32::MIN, 0] } else {
                let mut other = self.blocks.to_vec();
                other[at].padding[1] = 1;
                [Self::places(&other)[at][0], 0]
            };
            return;
        }
        let top = self.cursor;
        self.cursor += block.padding[0];
        let inside = self.cursor;
        for &child in &block.children { self.walk(child); }
        if block.line { self.cursor += 20; }
        // A lower margin that adjoins that of the last child is outside.
        let group = self.group[2 * at + 1];
        if block.children.last().is_some_and(|&last| self.group[2 * last + 1] == group) { self.cursor = self.base[&group]; }
        self.cursor = inside + block.height.unwrap_or(self.cursor - inside).max(block.least).max(0) + block.padding[1];
        self.found[at] = [top, self.cursor - top];
        // No height is negative, so content above the box does not move its
        // lower edge, where this margin begins.
        self.base.insert(group, self.cursor);
        self.margin(2 * at + 1);
    }
}

#[test]
fn margins_of_any_blocks_agree_with_the_definitions() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |below: u64| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; (state >> 20) % below };
    let (mut empty, mut deep) = (0, 0);
    for round in 0..3000 {
        let mut blocks = vec![Block { padding: [1, 1], ..Block::default() }];
        for at in 1..2 + next(9) as usize {
            let parent = if next(3) == 0 { 0 } else { next(at as u64) as usize };
            blocks[parent].children.push(at);
            let mut side = || [0, 0, 7, 10, 25, -5, -12][next(7) as usize];
            let margin = [side(), side()];
            let mut some = |one_of: u64, value: i32| if next(one_of) == 0 { value } else { 0 };
            blocks.push(Block { parent, margin, padding: [some(6, 3), some(6, 4)], least: some(9, 30), height: None, line: false, hidden: false, children: Vec::new() });
            blocks[at].height = [Some(0), Some(15), None, None, None, None, None, None][next(8) as usize];
            blocks[at].hidden = next(9) == 0;
        }
        for block in &mut blocks[1..] { block.line = block.children.is_empty() && next(2) == 0; }
        fn write(blocks: &[Block], at: usize, out: &mut String) {
            let Block { margin: [above, below], padding: [top, bottom], height, least, line, hidden, children, .. } = &blocks[at];
            let height = height.map_or("auto".into(), |height| format!("{height}px"));
            out.push_str(&format!("<div id=b{at} style='margin:{above}px 0 {below}px;padding:{top}px 0 {bottom}px;height:{height};min-height:{least}px;overflow:{}'>{}",
                if *hidden { "hidden" } else { "visible" }, if *line { "x" } else { "" }));
            for &child in children { write(blocks, child, out); }
            out.push_str("</div>");
        }
        let mut body = String::new();
        write(&blocks, 0, &mut body);
        let mut wanted = Definition::places(&blocks);
        for at in 1..blocks.len() {
            if wanted[at][0] == i32::MIN { wanted[at][0] = wanted[blocks[at].parent][0]; deep += 1; }
            empty += usize::from(Definition::through(&blocks, at));
        }
        let mut found = vec![[0; 2]; blocks.len()];
        for (id, y, height) in edges("", &body) { found[id[1..].parse::<usize>().unwrap()] = [y, height]; }
        assert_eq!(found, wanted, "round {round}: {body}");
    }
    assert!(empty > 1000 && deep > 300, "{empty} {deep}");
}

/// A control that is a block takes its own height and none of a line of text.
#[test]
fn a_block_control_leaves_no_room_for_a_line() {
    for control in ["<button id=a>x</button>", "<input id=a>", "<textarea id=a></textarea>", "<select id=a><option>x</select>"] {
        check("#a{display:block;box-sizing:border-box;height:40px;margin:0 0 7px}#n{font-size:30px}", &format!("{control}<div id=n></div>"), &[("a", 0, 40), ("n", 47, 0)]);
    }
}
