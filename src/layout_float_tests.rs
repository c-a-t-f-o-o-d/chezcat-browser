//! Floats, the lines beside them, clearance and widths. Every letter is 12
//! pixels wide and every line 20 pixels high.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#floats
use super::*;

fn page(css: &str, body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}{css}</style><body>{body}</body>"));
    let page = layout(&doc, 400);
    (doc, page)
}

/// The boxes of the elements with an id, and then the texts with the places of
/// their lines. A letter begins one pixel below the top of its line.
fn show(css: &str, body: &str) -> String {
    let (doc, page) = page(css, body);
    let boxes = (0..doc.nodes.len()).filter_map(|node| {
        let rect = page.border_rects[node].as_ref()?;
        Some(format!("{}:{},{} {}x{}", doc.attr(node, "id")?, rect.x, rect.y, rect.width, rect.height))
    });
    let texts = page.runs.iter().map(|run| format!("{}@{},{}", run.text, run.x, run.y - 1));
    boxes.chain(texts).collect::<Vec<_>>().join(" ")
}

fn check(css: &str, body: &str, wanted: &str) { assert_eq!(show(css, body), wanted, "{css} {body}"); }

/// Boxes of 100 by 50 pixels.
const BOXES: &str = "i{float:left;width:100px;height:50px}.r{float:right}";

#[test]
fn lines_stand_beside_a_float_and_go_on_below_it() {
    check("i{float:left;width:340px;height:30px}", "<i id=f></i>aaa bbb ccc ddd eee", "f:0,0 340x30 aaa@340,0 bbb@340,20 ccc@0,40 ddd@48,40 eee@96,40");
    check("i{float:right;width:340px;height:20px}", "<i id=f></i>aaa bbb ccc", "f:60,0 340x20 aaa@0,0 bbb@0,20 ccc@48,20");
    // Both sides at once, with lines that are aligned between them.
    check(&format!("{BOXES}p{{margin:0;text-align:center}}"), "<p><i id=f></i><i class=r id=g></i>aa</p>", "f:0,0 100x50 g:300,0 100x50 aa@188,0");
    check(&format!("{BOXES}p{{margin:0;text-align:right}}"), "<p><i class=r id=g></i>aa</p>", "g:300,0 100x50 aa@276,0");
}

#[test]
fn a_float_joins_the_line_that_has_begun_if_it_fits() {
    check(BOXES, "aa <i id=f></i>bb", "f:0,0 100x50 aa@100,0 bb@136,0");
    check(BOXES, "aa <i class=r id=f></i>bb", "f:300,0 100x50 aa@0,0 bb@36,0");
    // Otherwise it waits for the next one, and so do all after it.
    check("i{float:left;width:390px;height:20px}b{float:left;width:9px;height:20px}", "aa <i id=f></i><b id=g></b>bb", "f:0,20 390x20 g:390,20 9x20 aa@0,0 bb@36,0");
    check("i{float:left;width:390px;height:20px}", "aa <i id=f></i>bb<br>cc", "f:0,20 390x20 aa@0,0 bb@36,0 cc@0,40");
}

/// Rules 2, 3, 5, 7 and 8 of section 9.5.1.
#[test]
fn floats_stand_side_by_side_until_the_line_is_full() {
    let many = |count: usize| (0..count).map(|at| format!("<i id=f{at}></i>")).collect::<String>();
    check(BOXES, &many(5), "f0:0,0 100x50 f1:100,0 100x50 f2:200,0 100x50 f3:300,0 100x50 f4:0,50 100x50");
    check(&format!("{BOXES}#f0{{height:80px}}"), &many(5), "f0:0,0 100x80 f1:100,0 100x50 f2:200,0 100x50 f3:300,0 100x50 f4:100,50 100x50");
    check(BOXES, "<i class=r id=a></i><i class=r id=b></i>", "a:300,0 100x50 b:200,0 100x50");
    // None begins above one before it.
    check(&format!("{BOXES}.w{{width:350px}}"), "<i id=a></i><i id=b class=w></i><i id=c class=r></i>", "a:0,0 100x50 b:0,50 350x50 c:300,100 100x50");
    // One that is wider than its container has a line of its own.
    check(&format!("{BOXES}.w{{width:500px}}"), "<i id=a></i><i id=b class=w></i><i id=c></i>", "a:0,0 100x50 b:0,50 500x50 c:0,100 100x50");
}

#[test]
fn a_line_without_room_moves_down() {
    check("i{float:left;width:380px;height:30px}", "<i></i>aaaa bb", "aaaa@0,30 bb@60,30");
    check("i{float:left;width:380px;height:30px}", "<i></i><img id=p style='width:60px;height:40px'>", "p:0,30 60x40");
    check("i{float:left;width:380px;height:30px}b{display:inline-block;width:60px;height:40px}", "<i></i><b id=p></b>", "p:0,30 60x40");
    check("i{float:left;width:380px;height:30px}p{margin:0;white-space:pre}", "<p id=p><i></i>aa a\nb</p>", "p:0,0 400x70 aa a@0,30 b@0,50");
    // The float next to it ends first, and that is enough.
    check("i{float:left;width:200px;height:30px}.r{float:right;height:60px;width:180px}", "<i></i><i class=r></i>aaaa", "aaaa@0,30");
}

#[test]
fn blocks_stand_under_a_float_and_their_lines_beside_it() {
    check(BOXES, "<i id=f></i><div id=a>aa</div><div id=b style='padding-left:40px'>bb</div>", "f:0,0 100x50 a:0,0 400x20 b:0,20 400x20 aa@100,0 bb@100,20");
    // The float is not in the height of its block, and reaches the next one.
    check(BOXES, "<div id=a><i id=f></i>aa</div><div id=b>bb</div>", "a:0,0 400x20 f:0,0 100x50 b:0,20 400x20 aa@100,0 bb@100,20");
}

#[test]
fn a_box_with_its_own_flow_holds_its_floats_and_avoids_others() {
    for own in ["overflow:hidden", "display:flow-root;overflow:auto", "display:grid", "display:flex"] {
        check(&format!("{BOXES}#b{{{own}}}"), "<i id=f></i><div id=b>bb</div>", "f:0,0 100x50 b:100,0 300x20 bb@100,0");
    }
    check(&format!("{BOXES}#b{{overflow:hidden}}"), "<div id=b><i id=f></i>aa</div>cc", "b:0,0 400x50 f:0,0 100x50 aa@100,0 cc@0,50");
    check(&format!("{BOXES}#b{{overflow:hidden;width:350px}}"), "<i id=f></i><div id=b>bb</div>", "f:0,0 100x50 b:0,50 350x20 bb@0,50");
    check(&format!("{BOXES}#b{{overflow:hidden;margin:0 20px 0 130px}}"), "<i id=f></i><div id=b>bb</div>", "f:0,0 100x50 b:130,0 250x20 bb@130,0");
    check(&format!("{BOXES}#b{{overflow:hidden;width:100px;margin:0 auto}}"), "<i id=f></i><div id=b>bb</div>", "f:0,0 100x50 b:200,0 100x20 bb@200,0");
    // The page holds the floats of the body.
    let (_, page) = page(BOXES, "<i style='height:900px'></i>x");
    // The page adds 16 pixels below its content.
    assert_eq!(page.height, 900);
}

/// https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#flow-control
#[test]
fn clear_puts_a_block_below_the_floats_of_its_sides() {
    let css = format!("{BOXES}.r{{height:80px}}");
    for (value, y) in [("left", 50), ("right", 80), ("both", 80), ("none", 0), ("inline-start", 50)] {
        check(&format!("{css}#b{{clear:{value}}}"), "<i></i><i class=r></i><div id=b></div>", &format!("b:0,{y} 400x0"));
    }
    // A margin does not add to the clearance, unless it reaches further down.
    check(&format!("{BOXES}#b{{clear:left;margin-top:20px}}"), "<i></i><div id=b>b</div>", "b:0,50 400x20 b@0,50");
    check(&format!("{BOXES}#d{{padding-top:1px}}#b{{clear:left;margin-top:20px}}"), "<div id=d><i></i><div id=b>b</div></div>", "d:0,0 400x71 b:0,51 400x20 b@0,51");
    check(&format!("{BOXES}#d{{padding-top:1px}}#b{{clear:left;margin-top:70px}}"), "<div id=d><i></i><div id=b>b</div></div>", "d:0,0 400x91 b:0,71 400x20 b@0,71");
    check(&format!("{BOXES}#b{{clear:left}}p{{margin:20px 0 0}}"), "<i></i><div id=b><p id=p>b</p></div>", "b:0,50 400x20 p:0,50 400x20 b@0,50");
    // An empty one at the end lets its parent reach down to it.
    check(&format!("{BOXES}#b{{clear:both}}"), "<div id=p><i></i><div id=b></div></div><div id=n>n</div>", "p:0,0 400x50 b:0,50 400x0 n:0,50 400x20 n@0,50");
    check(&format!("{BOXES}#b{{clear:both;margin-bottom:15px}}"), "<div id=p><i></i><div id=b></div></div><div id=n>n</div>", "p:0,0 400x65 b:0,50 400x0 n:0,65 400x20 n@0,65");
    check(&format!("{BOXES}#b{{clear:both;margin:30px 0 10px}}#n{{margin-top:35px}}"), "a<i></i><div id=b></div><div id=n>n</div>", "b:0,50 400x0 n:0,55 400x20 a@100,0 n@0,55");
    // Clear on a float, and on a line break.
    check(&format!("{BOXES}#b{{clear:left}}"), "<i id=a></i><i id=b></i><i id=c></i>", "a:0,0 100x50 b:0,50 100x50 c:100,50 100x50");
    check(BOXES, "<i></i>aa<br clear=all>bb", "aa@100,0 bb@0,50");
    check(BOXES, "<i></i>aa<br>bb", "aa@100,0 bb@100,20");
}

/// A short float, and a wider one below it.
const STAIRS: &str = "i{float:left;width:100px;height:20px}i+i{clear:left;width:200px;height:60px}img{width:50px;height:40px}";

/// A line is as short as all floats beside its whole height leave it.
#[test]
fn something_tall_in_a_line_avoids_floats_that_begin_lower() {
    check(STAIRS, "<i></i><i></i>aa", "aa@100,0");
    check(STAIRS, "<i></i><i></i><img id=p>", "p:200,0 50x40");
    check(STAIRS, "<i></i><i></i>aa <img id=p>", "p:236,0 50x40 aa@200,25");
    check(&format!("{STAIRS}b{{display:inline-block;width:50px;height:40px}}"), "<i></i><i></i>aa <b id=p></b>", "p:236,0 50x40 aa@200,25");
    check(&format!("{STAIRS}u{{font-size:40px;line-height:40px}}"), "<i></i><i></i><u>a</u>", "a@200,-4");
    // What does not fit goes down, and the line that stays keeps its room.
    check(&format!("{STAIRS}img{{width:250px}}"), "<i></i><i></i><img id=p>", "p:0,80 250x40");
    for tall in ["<img id=p style='width:190px'>", "<b id=p style='display:inline-block;width:190px;height:40px'></b>"] {
        check(STAIRS, &format!("<i></i><i></i>aaa {tall}"), "p:200,20 190x40 aaa@100,0");
        check(&format!("{STAIRS}p{{margin:0;text-align:right}}"), &format!("<p><i></i><i></i>aaa {tall}</p>"), "p:210,20 190x40 aaa@364,0");
    }
}

/// A box with a flow of its own stands beside all floats that its height
/// reaches, also when the height comes from its content.
#[test]
fn a_tall_box_with_its_own_flow_avoids_floats_that_begin_lower() {
    let css = |more: &str| format!("{STAIRS}#b{{overflow:hidden;{more}}}");
    check(&css(""), "<i></i><i></i><div id=b>aa</div><p id=n style='margin:0'>n</p>", "b:100,0 300x20 n:0,20 400x20 aa@100,0 n@200,20");
    check(&css("height:40px"), "<i></i><i></i><div id=b>aa</div>", "b:200,0 200x40 aa@200,0");
    check(&css(""), "<i></i><i></i><div id=b>aaaaaaaaaa bbbbbbbbbb cccc</div><p id=n style='margin:0'>n</p>",
        "b:200,0 200x40 n:0,40 400x20 aaaaaaaaaa@200,0 bbbbbbbbbb@200,20 cccc@332,20 n@200,40");
    check(&css("width:250px;height:40px"), "<i></i><i></i><div id=b>aa</div>", "b:0,80 250x40 aa@0,80");
    check(&css("width:250px"), "<i></i><i></i><div id=b>aa</div>", "b:100,0 250x20 aa@100,0");
    // Margins stay, floats inside count, and a table takes its caption along.
    check(&css("height:40px;margin:10px 0 5px 220px"), "<i></i><i></i><div id=b>aa</div><p id=n style='margin:0'>n</p>", "b:220,10 180x40 n:0,55 400x20 aa@220,10 n@200,55");
    check(&format!("{}s{{float:left;width:30px;height:40px}}", css("")), "<i></i><i></i><div id=b><s id=s></s>aa</div>", "b:200,0 200x40 s:200,0 30x40 aa@230,0");
    check(&format!("{STAIRS}table,td,caption{{border-spacing:0;padding:0}}"), "<i></i><i></i><table id=b><caption>c<td>aa</table>", "b:200,20 24x20 c@200,0 aa@200,20");
    // Boxes in boxes find their room together.
    check(&css(""), "<i></i><i></i><div id=b><div style='overflow:hidden'><div style='overflow:hidden;height:30px' id=c>x</div></div></div>", "b:200,0 200x30 c:200,0 200x30 x@200,0");
}

/// Repeated layout has a budget for the page, and says so when it ends.
#[test]
fn many_boxes_beside_stairs_end_at_the_budget() {
    let part = "<section><i></i><i></i><div class=b><u>x</u></div></section>";
    let count = |parts: usize| {
        let (doc, page) = page(&format!("{STAIRS}section{{overflow:hidden}}.b{{overflow:hidden;height:40px}}"), &part.repeat(parts));
        let last = (0..doc.nodes.len()).rev().find(|&node| doc.attr(node, "class") == Some("b")).unwrap();
        (page.reached_limit.get().map(|reached| reached.limit), page.border_rects[last].as_ref().unwrap().x)
    };
    assert_eq!(count(500), (None, 200));
    let (limit, x) = count(16_000);
    assert!(limit.is_none() && x == 200 || matches!(limit, Some(LayoutLimit::FlexRepeat)) && x == 100, "{limit:?} {x}");
}

/// The empty box that many pages put behind the floats of a row.
#[test]
fn a_generated_block_at_the_end_clears_the_floats() {
    let row = "<div id=p class=row><i></i></div><div id=n>n</div>";
    for rule in [".row::after{content:'';display:block;clear:both}", ".row:before,.row:after{content:' ';display:table}.row:after{clear:both}",
        ".row:after{content:'.';display:block;height:0;visibility:hidden;clear:left}", "@layer a{.row::after{clear:both!important}}.row::after{content:'';display:block;clear:none}"] {
        check(&format!("{BOXES}{rule}"), row, "p:0,0 400x50 n:0,50 400x20 n@0,50");
    }
    for rule in [".row::after{display:block;clear:both}", ".row::after{content:'';clear:both}", ".row::after{content:none;display:block;clear:both}",
        ".row::after{content:'';display:block;clear:right}", ".other::after{content:'';display:block;clear:both}"] {
        check(&format!("{BOXES}{rule}"), row, "p:0,0 400x0 n:0,0 400x20 n@100,0");
    }
    // Rows with the same rules share their style.
    check(&format!("{BOXES}.row::after{{content:'';display:block;clear:both}}"), "<div class=row><i></i></div><div><i></i></div><div class=row id=c><i></i></div>", "c:0,50 400x50");
}

/// The second example of section 9.5.2: clearance can be negative.
#[test]
fn margins_before_a_cleared_block_do_not_add_up() {
    check("#a{margin-bottom:40px}i{float:left;width:10px;height:20px}#b{clear:left;margin-top:30px}", "<p id=a style='margin-top:0'>x</p><i id=f></i><div id=b>y</div>",
        "a:0,0 400x20 f:0,60 10x20 b:0,80 400x20 x@0,0 y@0,80");
}

#[test]
fn a_float_at_the_start_moves_with_the_margins_of_its_block() {
    check(&format!("{BOXES}p{{margin:30px 0}}"), "<div id=d><i id=f></i><p id=p>x</p></div>", "d:0,30 400x20 f:0,30 100x50 p:0,30 400x20 x@100,30");
    check(&format!("{BOXES}p{{margin:30px 0}}"), "<p id=p>x</p><i id=f></i><div id=d>y</div>", "p:0,30 400x20 f:0,80 100x50 d:0,80 400x20 x@0,30 y@100,80");
}

#[test]
fn the_width_of_a_float_comes_from_its_content() {
    check("i{float:left}", "<i id=f>aaa bb</i>", "f:0,0 72x20 aaa@0,0 bb@48,0");
    check("i{float:left;padding:0 5px;border:1px solid;margin:2px 3px}", "<i id=f>aaa</i>b", "f:3,2 48x22 aaa@9,3 b@54,0");
    check("i{float:left;width:50%}", "<i id=f>aaa</i>", "f:0,0 200x20 aaa@0,0");
    // A long text takes the whole line, and no more.
    check("i{float:left}", "<i id=f>aaaaaaaaaa aaaaaaaaaa aaaaaaaaaa aaa</i>", "f:0,0 400x40 aaaaaaaaaa@0,0 aaaaaaaaaa@132,0 aaaaaaaaaa@264,0 aaa@0,20");
    check("i{float:left}img{width:30px;height:40px}", "<img id=a align=left><img id=b align=right>x", "a:0,0 30x40 b:370,0 30x40 x@30,0");
    // Around floats a box is as wide as the longest line with them.
    check("b{display:inline-block}i{float:left;width:40px;height:20px}", "<b id=b><i></i><i></i>aa</b>", "b:0,0 104x20 aa@80,0");
    check("b{display:inline-block}i{float:left;width:40px;height:20px}", "<b id=b><i></i><i style='clear:left'></i></b>", "b:0,0 40x40");
    check("table{border-spacing:0}td{padding:0}i{float:left;width:40px;height:30px}", "<table><td id=c><i></i>aa</table>", "c:0,0 64x30 aa@40,0");
}

#[test]
fn lines_from_right_to_left_stand_between_the_floats() {
    check(&format!("{BOXES}p{{margin:0;direction:rtl}}"), "<p><i id=f></i><i class=r id=g></i>\u{5d0}\u{5d0}</p>", "f:0,0 100x50 g:300,0 100x50 \u{5d0}\u{5d0}@276,0");
    check("p{margin:0;direction:rtl}i{float:inline-start;width:100px;height:50px}#g{float:inline-end}", "<p><i id=f></i><i id=g></i>\u{5d0}\u{5d0}</p>", "f:300,0 100x50 g:0,0 100x50 \u{5d0}\u{5d0}@276,0");
    // A float that comes later moves what the line has.
    check(&format!("{BOXES}p{{margin:0;direction:rtl}}"), "<p>\u{5d0}\u{5d0} <i class=r id=g></i>\u{5d1}</p>", "g:300,0 100x50 \u{5d0}\u{5d0}@276,0 \u{5d1}@252,0");
}

#[test]
fn a_float_does_not_divide_the_text_around_it() {
    check(BOXES, "<p style='margin:0'>aa<i id=f></i>bb</p>", "f:0,0 100x50 aa@100,0 bb@124,0");
    // A word goes on behind it, so no line ends there.
    check(&format!("{BOXES}#p{{margin:0;width:110px}}"), "<p id=p>c <span>aaaa<i id=f style='width:9px'></i>bbbb</span></p>", "p:0,0 110x40 f:0,20 9x50 c@0,0 aaaa@9,20 bbbb@57,20");
}

#[test]
fn items_cells_and_the_root_do_not_float() {
    check("#d{display:flex}i{float:right;width:50px;height:20px}", "<div id=d><i id=a></i><i id=b></i></div>", "d:0,0 400x20 a:0,0 50x20 b:50,0 50x20");
    check("table{border-spacing:0}td{padding:0;float:left}", "<table><td id=a>a<td id=b>b</table>", "a:0,0 12x20 b:12,0 12x20 a@0,0 b@12,0");
    check("html{float:left}", "<p style='margin:0' id=p>a</p>", "p:0,0 400x20 a@0,0");
}

/// The rules of section 9.5.1 without any shortcut: every float goes down
/// pixel by pixel until it fits, and looks at all floats before it each time.
#[test]
fn floats_of_any_size_stand_where_the_rules_put_them() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |below: u64| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; (state >> 20) % below };
    let mut lower = 0;
    for round in 0..1500 {
        let (mut body, mut wanted) = (String::new(), Vec::<([i32; 4], bool)>::new());
        for at in 0..2 + next(24) {
            let width = [0, 30, 60, 90, 130, 210, 390, 400, 450][next(9) as usize];
            let height = [0, 7, 20, 45, 45, 160][next(6) as usize];
            let (right, clear) = (next(3) == 0, next(12));
            let names = ["left", "right", "both"];
            body.push_str(&format!("<i id=f{at} style='float:{};clear:{};width:{width}px;height:{height}px'></i>", names[usize::from(right)], names.get(clear as usize).unwrap_or(&"none")));
            let mut y = wanted.last().map_or(0, |(last, _)| last[1]);
            let before = y;
            for (float, side) in &wanted {
                if clear == 2 || clear == u64::from(*side) { y = y.max(float[1] + float[3]); }
            }
            let x = loop {
                let beside = || wanted.iter().filter(|(float, _)| float[2] > 0 && float[1] <= y && y < float[1] + float[3]);
                let left = beside().filter(|(_, side)| !side).map(|(float, _)| float[0] + float[2]).fold(0, i32::max);
                let end = beside().filter(|(_, side)| *side).map(|(float, _)| float[0]).fold(400, i32::min);
                if left + width <= end || beside().next().is_none() { break if right { end - width } else { left }; }
                y += 1;
            };
            lower += usize::from(y > before);
            wanted.push(([x, y, width, height], right));
        }
        let wanted: Vec<String> = wanted.iter().enumerate().map(|(at, ([x, y, width, height], _))| format!("f{at}:{x},{y} {width}x{height}")).collect();
        assert_eq!(show("", &body), wanted.join(" "), "round {round}: {body}");
    }
    assert!(lower > 3000, "{lower}");
}

/// A tall float at the start and very many small ones beside it.
#[test]
fn many_floats_take_their_places_quickly() {
    let body = format!("<i class=r id=t style='height:10000px'></i>{}", "<i></i>".repeat(18_000));
    let (doc, page) = page(BOXES, &body);
    let last = doc.nodes.len() - 1;
    let rect = page.border_rects[last].as_ref().unwrap();
    // 200 rows of three beside it, and the others in rows of four.
    assert_eq!((page.reached_limit.get(), rect.x, rect.y), (None, 300, 10_000 + 50 * 4_349));
}

thread_local! {
    /// How many floats the searches for free room have looked at.
    pub(super) static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The floats that a search looks at do not grow with their number.
#[test]
fn many_floats_are_placed_in_even_time() {
    // Rows of three, with and without a tall one beside them; floats without
    // a width, which all stand at the same height.
    for (tall, each) in [("", "width:100px;height:10px"), ("<b></b>", "width:100px;height:10px"), ("", "width:0;height:10px"), ("<b></b>", "width:0;height:0")] {
        let steps = |count: usize| {
            let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0}}b{{float:left;width:50px;height:9000px}}i{{float:left;{each}}}</style><body>{tall}{}</body>", "<i></i>".repeat(count)));
            STEPS.set(0);
            layout(&doc, 350);
            STEPS.get()
        };
        let (few, many) = (steps(300), steps(1200));
        assert!(many <= few * 5, "{tall} {each}: {few} steps for 300 floats, {many} for 1200");
    }
}
