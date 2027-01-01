//! Annotated texts. Without fonts each letter of a base is 12 pixels wide and
//! 18 high, and each one of an annotation 6 and 9. Lines are 20 pixels high.
use super::*;

/// The texts of a page with their places, and its height.
fn texts(style: &str, body: &str, width: i32) -> (Vec<(String, i32, i32)>, i32) {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}{style}</style>{body}"));
    let page = layout(&doc, width);
    let runs = page.runs.iter().filter(|run| !run.text.is_empty()).map(|run| (run.text.clone(), run.x, run.y)).collect();
    (runs, page.height - 16)
}

fn check(style: &str, body: &str, width: i32, wanted: &[(&str, i32, i32)], height: i32) {
    let (found, high) = texts(style, body, width);
    let found: Vec<_> = found.iter().map(|(text, x, y)| (text.as_str(), *x, *y)).collect();
    assert_eq!((found.as_slice(), high), (wanted, height), "{style} {body}");
}

#[test]
fn annotations_stand_over_the_middle_of_their_base() {
    check("", "一<ruby>漢<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢", 12, 8), ("かん", 12, -1), ("二", 24, 8)], 27);
    check("", "一<ruby>漢<rt>か</ruby>二", 400, &[("一", 0, 8), ("漢", 12, 8), ("か", 15, -1), ("二", 24, 8)], 27);
    check("", "一<ruby>漢<rt>かんかん</ruby>二", 400, &[("一", 0, 8), ("漢", 18, 8), ("かんかん", 12, -1), ("二", 36, 8)], 27);
    check("ruby{ruby-position:under}", "一<ruby>漢<rt>かん</ruby>二", 400, &[("一", 0, 1), ("漢", 12, 1), ("かん", 12, 19), ("二", 24, 1)], 28);
}

#[test]
fn letters_share_the_room_of_a_wider_part() {
    // Half of a part goes to each side, and a whole one between two letters.
    check("", "一<ruby>漢字<rt>かんかんかんかん</ruby>二", 400, &[("一", 0, 8), ("漢字", 18, 8), ("かんかんかんかん", 12, -1), ("二", 60, 8)], 27);
    check("", "一<ruby>漢字語<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢字語", 12, 8), ("かん", 18, -1), ("二", 48, 8)], 27);
    check("ruby{ruby-align:center}", "一<ruby>漢字語<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢字語", 12, 8), ("かん", 24, -1), ("二", 48, 8)], 27);
    check("ruby{ruby-align:start}", "一<ruby>漢字語<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢字語", 12, 8), ("かん", 12, -1), ("二", 48, 8)], 27);
    check("ruby{ruby-align:space-between}", "一<ruby>漢字語<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢字語", 12, 8), ("かん", 12, -1), ("二", 48, 8)], 27);
    check("ruby{ruby-align:start}", "一<ruby>漢<rt>かんかん</ruby>二", 400, &[("一", 0, 8), ("漢", 12, 8), ("かんかん", 12, -1), ("二", 36, 8)], 27);
    // Latin letters stay together.
    for align in ["space-around", "space-between", "center"] {
        check(&format!("ruby{{ruby-align:{align}}}"), "<ruby>漢字<rt>ab</ruby>", 400, &[("漢字", 0, 8), ("ab", 6, -1)], 27);
        check(&format!("ruby{{ruby-align:{align}}}"), "<ruby>ab<rt>漢字漢字漢字</ruby>", 400, &[("ab", 6, 8), ("漢字漢字漢字", 0, -1)], 27);
    }
    let doc = crate::html::parse("<!doctype html><style>body{margin:0;font-size:16px;line-height:20px}</style><ruby>漢字語<rt>かん</ruby>");
    let page = layout(&doc, 400);
    let run = page.runs.iter().find(|run| run.text == "かん").unwrap();
    assert_eq!((run.part(0, 1).0, run.part(1, 2).0), (6, 24));
}

#[test]
fn several_levels_and_annotations_over_all_bases() {
    check("rt{ruby-position:over}rtc{ruby-position:under}", "一<ruby><rb>東</rb><rb>京</rb><rt>とう</rt><rt>きょう</rt><rtc>Tokyo</rtc></ruby>二", 400,
        &[("一", 0, 9), ("東", 12, 9), ("とう", 12, 0), ("京", 27, 9), ("きょう", 24, 0), ("Tokyo", 12, 27), ("二", 42, 9)], 36);
    // A wider one divides its room equally, and no line ends under it.
    let body = "<ruby><rb>旧</rb><rb>金</rb><rb>山</rb><rt>jiù</rt><rt>jīn</rt><rt>shān</rt><rtc>San Francisco city</rtc></ruby>";
    for width in [400, 50] {
        check("", body, width, &[("旧", 11, 9), ("jiù", 8, 0), ("金", 45, 9), ("jīn", 42, 0), ("山", 82, 9), ("shān", 76, 0), ("San", 0, 27), ("Francisco", 24, 27), ("city", 84, 27)], 36);
    }
    // The next level stands on the other side.
    check("rtc{ruby-position:over}", "<ruby><rb>旧</rb><rb>金</rb><rtc>San</rtc><rt>jiù</rt><rt>jīn</rt></ruby>", 400,
        &[("旧", 3, 9), ("jiù", 0, 27), ("金", 21, 9), ("jīn", 18, 27), ("San", 9, 0)], 36);
    // Two on one side stack outwards.
    check("ruby{ruby-position:over}", "<ruby><rb>旧</rb><rb>金</rb><rt>jiù</rt><rt>jīn</rt><rtc>San</rtc></ruby>", 400,
        &[("旧", 3, 17), ("jiù", 0, 8), ("金", 21, 17), ("jīn", 18, 8), ("San", 9, -1)], 36);
    let body = "<ruby><rbc><rb>漢</rb><rb>字</rb></rbc> <rtc><rt>かん</rt><rt>じ</rt></rtc> <rtc>kanji</rtc> </ruby>";
    for style in ["", "rbc{display:ruby-base-container}"] {
        check(style, body, 400, &[("漢", 1, 9), ("かん", 0, 0), ("字", 16, 9), ("じ", 19, 0), ("kanji", 0, 27)], 36);
    }
}

#[test]
fn merged_annotations_share_the_room_of_all_bases() {
    let body = "一<ruby><rb>無<rb>常<rt>む<rt>じょう</ruby>二";
    for merge in ["merge", "auto"] {
        check(&format!("ruby{{ruby-merge:{merge}}}"), body, 400, &[("一", 0, 8), ("無", 12, 8), ("常", 24, 8), ("む", 12, -1), ("じょう", 18, -1), ("二", 36, 8)], 27);
    }
    check("", body, 400, &[("一", 0, 8), ("無", 12, 8), ("む", 15, -1), ("常", 27, 8), ("じょう", 24, -1), ("二", 42, 8)], 27);
    // All of them fit.
    check("ruby{ruby-merge:auto}", "一<ruby><rb>無<rb>常<rt>む<rt>じ</ruby>二", 400, &[("一", 0, 8), ("無", 12, 8), ("む", 15, -1), ("常", 24, 8), ("じ", 27, -1), ("二", 36, 8)], 27);
}

#[test]
fn lines_end_between_bases_only() {
    let body = "<ruby>蝴<rt>hú</rt>蝶<rt>dié</rt></ruby>";
    check("", body, 30, &[("蝴", 0, 8), ("hú", 0, -1), ("蝶", 15, 8), ("dié", 12, -1)], 27);
    check("", body, 29, &[("蝴", 0, 8), ("hú", 0, -1), ("蝶", 3, 35), ("dié", 0, 26)], 54);
    check("ruby{word-break:keep-all}", body, 29, &[("蝴", 0, 8), ("hú", 0, -1), ("蝶", 15, 8), ("dié", 12, -1)], 27);
    check("ruby{white-space:nowrap}", body, 29, &[("蝴", 0, 8), ("hú", 0, -1), ("蝶", 15, 8), ("dié", 12, -1)], 27);
    // A sign that no line begins with stays with the base.
    check("", "一二<ruby>漢<rt>か</rt></ruby>。三", 36, &[("一二", 0, 1), ("漢", 0, 28), ("か", 3, 19), ("。三", 12, 28)], 47);
    check("", "<ruby><rb>one</rb> <rb>two</rb> <rt>1</rt> <rt>2</rt></ruby>", 60, &[("one", 0, 8), ("1", 15, -1), ("two", 0, 35), ("2", 15, 26)], 54);
}

#[test]
fn white_space_between_the_parts() {
    check("", "<ruby>\n 屋<rt>おく</rt>内<rt>ない</rt>\n 禁<rt>きん</rt>煙<rt>えん</rt>\n</ruby>", 400,
        &[("屋", 0, 8), ("おく", 0, -1), ("内", 12, 8), ("ない", 12, -1), ("禁", 24, 8), ("きん", 24, -1), ("煙", 36, 8), ("えん", 36, -1)], 27);
    check("", "<ruby>\n 屋<rt>おく</rt> 内<rt>ない</rt>\n 禁<rt>きん</rt> 煙<rt>えん</rt>\n</ruby>", 400,
        &[("屋", 0, 8), ("おく", 0, -1), ("内", 24, 8), ("ない", 24, -1), ("禁", 36, 8), ("きん", 36, -1), ("煙", 60, 8), ("えん", 60, -1)], 27);
    check("", "<ruby><rb>W</rb><rb>W</rb><rb>W</rb> <rt>World</rt> <rt>Wide</rt> <rt>Web</rt></ruby>", 400,
        &[("W", 9, 8), ("World", 0, -1), ("W", 42, 8), ("Wide", 36, -1), ("W", 69, 8), ("Web", 66, -1)], 27);
}

#[test]
fn annotations_with_the_text_of_their_base_are_hidden() {
    let body = "<ruby><rb>振</rb><rb>り</rb><rb>仮</rb><rp>(</rp><rt>ふ</rt><rt>り</rt><rt>が</rt><rp>)</rp></ruby>";
    check("", body, 400, &[("振", 0, 8), ("ふ", 3, -1), ("り", 12, 8), ("仮", 24, 8), ("が", 27, -1)], 27);
    let body = "<ruby><rb>昆<rb>虫<rb>記<rt>こん<rt id=x>ちゅう<rt>き</ruby>";
    check("#x{visibility:collapse}", body, 400, &[("昆", 0, 8), ("こん", 0, -1), ("虫", 12, 8), ("記", 24, 8), ("き", 27, -1)], 27);
    check("rt{visibility:collapse}", "一<ruby>漢<rt>かん</ruby>二", 400, &[("一", 0, 1), ("漢", 12, 1), ("二", 24, 1)], 20);
    check("#x{display:none}", body, 400, &[("昆", 0, 8), ("こん", 0, -1), ("虫", 12, 8), ("き", 15, -1), ("記", 24, 8)], 27);
}

#[test]
fn annotations_reach_over_kana_beside_them() {
    check("", "のの<ruby>漢<rt>かんかん</ruby>のの", 400, &[("のの", 0, 8), ("漢", 26, 8), ("かんかん", 20, -1), ("のの", 40, 8)], 27);
    check("ruby{ruby-overhang:none}", "のの<ruby>漢<rt>かんかん</ruby>のの", 400, &[("のの", 0, 8), ("漢", 30, 8), ("かんかん", 24, -1), ("のの", 48, 8)], 27);
    // Nothing goes over the edges of the line.
    check("", "の<ruby>漢<rt>かんかん</ruby>の", 31, &[("の", 0, 1), ("漢", 6, 28), ("かんかん", 0, 19), ("の", 0, 48)], 67);
}

#[test]
fn annotations_between_bases() {
    check("ruby{ruby-position:inter-character}", "一<ruby>漢<rt>ㄓㄨㄥ</ruby>二", 400, &[("一", 0, 1), ("漢", 12, 1), ("ㄓㄨㄥ", 24, 1), ("二", 33, 1)], 20);
    check("ruby{ruby-position:inter-character}", "一<ruby>漢<rt>ㄓ</ruby>二", 400, &[("一", 0, 1), ("漢", 12, 1), ("ㄓ", 24, 7), ("二", 33, 1)], 20);
}

#[test]
fn parts_without_an_annotated_text_get_one() {
    check("", "<rb>a</rb><rt>b</rt>c<div style='display:block ruby'>漢<rt>かん</div>", 400,
        &[("a", 0, 8), ("b", 3, -1), ("c", 12, 8), ("漢", 0, 35), ("かん", 0, 26)], 54);
    check("", "<ruby><ruby>漢<rt>かん</rt>字<rt>じ</rt></ruby><rt>kanji</rt></ruby>", 400,
        &[("漢", 1, 17), ("かん", 1, 8), ("字", 17, 17), ("じ", 20, 8), ("kanji", 0, -1)], 36);
}

#[test]
fn widths_by_content_hold_the_annotations() {
    check("", "<span style=display:inline-block>一<ruby>漢<rt>かんかん</ruby>二</span>x", 400, &[("一", 0, 8), ("漢", 18, 8), ("かんかん", 12, -1), ("二", 36, 8), ("x", 48, 8)], 27);
    check("", "<div style=width:min-content>一<ruby>漢<rt>か</rt>字<rt>かんじ</rt></ruby>。二</div>", 400,
        &[("一", 0, 8), ("漢", 12, 8), ("か", 15, -1), ("字", 3, 35), ("かんじ", 0, 26), ("。", 18, 35), ("二", 0, 55)], 74);
}

#[test]
fn justified_lines_keep_columns_together() {
    check("", "<div style=text-align:justify;width:80px>一<ruby>漢字<rt>か</ruby>二三四五六七八</div>", 400,
        &[("一", 0, 8), ("漢字", 14, 8), ("か", 23, -1), ("二三四", 40, 8), ("五六七八", 0, 28)], 47);
}

#[test]
fn annotations_in_vertical_lines() {
    for mode in ["vertical-rl", "vertical-lr"] {
        let (found, _) = texts("", &format!("<div style=writing-mode:{mode};height:200px;width:27px>一<ruby>漢<rt>かんかん</ruby>二</div>"), 400);
        let found: Vec<_> = found.iter().map(|(text, x, y)| (text.as_str(), *x, *y)).collect();
        assert_eq!(found, [("一", 1, 0), ("漢", 1, 18), ("かんかん", 19, 12), ("二", 1, 36)], "{mode}");
        // A box as wide as its line, and one whose line has room between lines.
        for (height, width) in [(20, 27), (30, 30), (40, 40)] {
            let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px;line-height:{height}px}}</style><div style='display:inline-block;border:1px solid;writing-mode:{mode}'>一<ruby>漢<rt>かん</ruby></div>"));
            let page = layout(&doc, 400);
            assert_eq!(page.border_rects.iter().flatten().filter(|rect| rect.width < 380).map(|rect| rect.width - 2).max(), Some(width), "{mode} {height}");
        }
    }
}

#[test]
fn bases_go_from_right_to_left() {
    let body = "<rb>אב</rb><rb>ג</rb><rt>x</rt><rt>yzwv</rt></ruby>";
    check("", &format!("<ruby dir=rtl>{body}"), 400, &[("אב", 24, 8), ("x", 33, -1), ("ג", 6, 8), ("yzwv", 0, -1)], 27);
    check("", &format!("<div dir=rtl>אב <ruby>{body} גד</div>"), 400, &[("אב", 376, 8), ("אב", 340, 8), ("x", 349, -1), ("ג", 322, 8), ("yzwv", 316, -1), ("גד", 280, 8)], 27);
}

#[test]
fn first_lines_and_letters_hold_annotations() {
    let first = "p{margin:0}p::first-line{font-size:32px}";
    let body = "<p>一<ruby>漢<rt>かん</rt>字<rt>じ</rt></ruby>二三四五";
    check(first, body, 400, &[("一", 0, 18), ("漢", 24, 18), ("かん", 24, 0), ("字", 48, 18), ("じ", 54, 0), ("二三四五", 72, 18)], 54);
    check(first, body, 60, &[("一", 0, 18), ("漢", 24, 18), ("かん", 24, 0), ("字", 0, 62), ("じ", 3, 53), ("二三四五", 12, 62)], 81);
    check("p{margin:0}p::first-letter{color:red}", "<p><ruby>漢字<rt>かん</rt></ruby>二", 50, &[("漢", 0, 8), ("字", 12, 8), ("かん", 3, -1), ("二", 24, 8)], 27);
}

#[test]
fn lines_grow_only_when_annotations_need_it() {
    check("body{line-height:40px!important}", "一<ruby>漢<rt>かん</ruby>二", 400, &[("一", 0, 11), ("漢", 12, 11), ("かん", 12, 2), ("二", 24, 11)], 40);
    check("", "一<ruby style=vertical-align:10px>漢<rt>かん</ruby>二", 400, &[("一", 0, 18), ("漢", 12, 8), ("かん", 12, -1), ("二", 24, 18)], 37);
    check("rb{padding:0 2px;background:red}rt{padding:0 3px;border:1px solid}", "<ruby><rb>漢</rb><rt>か</rt></ruby>一", 400, &[("漢", 2, 10), ("か", 5, 0), ("一", 16, 10)], 29);
    // Sizes of boxes do not apply to annotations.
    check("rt{width:100px;height:40px;text-indent:20px;overflow:hidden}", "一<ruby>漢<rt>かん</ruby>二", 400, &[("一", 0, 8), ("漢", 12, 8), ("かん", 12, -1), ("二", 24, 8)], 27);
    check("", "<ruby>漢<rt>かん<ruby>字<rt>じ</rt></ruby></rt></ruby>二", 400, &[("漢", 3, 17), ("かん", 0, 8), ("字", 12, 8), ("じ", 12, -1), ("二", 18, 17)], 36);
}

#[test]
fn parts_can_be_empty_or_outside_of_the_flow() {
    check("", "<ruby><rt>x</rt></ruby>一", 400, &[("x", 0, -1), ("一", 6, 8)], 27);
    check("", "<ruby></ruby><ruby> </ruby><ruby>a</ruby><ruby><rt></rt></ruby><rp>x</rp>b", 400, &[("a", 0, 1), ("b", 12, 1)], 20);
    check("", "<ruby><span style=display:contents>漢<rt>かん</rt></span></ruby>一", 400, &[("漢", 0, 8), ("かん", 0, -1), ("一", 12, 8)], 27);
    check("", "<ruby>漢<rt style=position:absolute;left:100px;top:0>x</rt></ruby>一", 400, &[("漢", 0, 1), ("x", 100, -1), ("一", 12, 1)], 20);
    check("", "<div style='float:left;width:20px;height:30px'></div>一<ruby>漢<rt>かんか</rt>字<rt>じ</rt></ruby>二三四", 50,
        &[("一", 20, 8), ("漢", 35, 8), ("かんか", 32, -1), ("字", 20, 35), ("じ", 23, 26), ("二", 32, 35), ("三四", 0, 55)], 74);
    // A forced end of a line is a space in an annotation, and a real one in a base.
    check("", "一<ruby>漢<rt>か<br>ん</ruby>", 400, &[("一", 0, 8), ("漢", 15, 8), ("か", 12, -1), ("ん", 24, -1)], 27);
    check("", "一<ruby>漢<br>字<rt>かん</ruby>二", 400, &[("一", 0, 1), ("漢", 12, 1), ("字", 0, 28), ("かん", 0, 19), ("二", 12, 28)], 47);
}

#[test]
fn underlines_of_the_text_leave_annotations_out() {
    let doc = crate::html::parse("<!doctype html><u>一<ruby>漢<rt>かん</ruby></u><ruby>漢<rt><u>かん</u></ruby>");
    let page = layout(&doc, 400);
    let lined: Vec<(&str, bool)> = page.runs.iter().map(|run| (run.text.as_str(), run.underline)).collect();
    assert_eq!(lined, [("一", true), ("漢", true), ("かん", false), ("漢", false), ("かん", true)]);
}

/// Texts with a fixed order of numbers, in which each annotation follows its
/// base.
#[test]
fn many_texts_keep_annotations_with_their_bases() {
    let mut state = 7u32;
    let mut next = |most: u32| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) % most };
    let (mut pairs, mut broken) = (0, 0);
    for round in 0..400 {
        let mut body = String::new();
        for _ in 0..2 + next(5) {
            match next(4) {
                0 => body.push_str(["の", "一二三", "、", "ab cd", " "][next(5) as usize]),
                _ => {
                    let bases = 1 + next(3);
                    let own = next(2) == 0;
                    let parts: Vec<(String, String)> = (0..bases).map(|_| ("漢".repeat(1 + next(3) as usize), "か".repeat(1 + next(6) as usize))).collect();
                    body.push_str("<ruby>");
                    if own { for part in &parts { body.push_str(&format!("<rb>{}</rb>", part.0)); } for part in &parts { body.push_str(&format!("<rt>{}</rt>", part.1)); } }
                    else { for part in &parts { body.push_str(&format!("{}<rt>{}</rt>", part.0, part.1)); } }
                    body.push_str("</ruby>");
                }
            }
        }
        let style = ["", "text-align:justify", "direction:rtl", "text-align:right", "text-align:center;text-indent:10px"][round % 5];
        let whole = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}</style><div style='{style}'>{body}</div>"));
        let least = { let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}</style><div id=in style='width:min-content'>{body}</div>"));
            layout(&doc, 2_000).border_rects.iter().flatten().filter(|rect| rect.width < 2_000).map(|rect| rect.width).max().unwrap_or(0) };
        let most = { let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}</style><div style='display:inline-block'>{body}</div>"));
            let page = layout(&doc, 4_000);
            assert!(page.runs.iter().filter(|run| run.scale > 1).all(|run| run.y == page.runs.iter().filter(|run| run.scale > 1).map(|run| run.y).min().unwrap()), "one line {body} {:?}", page.runs.iter().map(|run| (run.text.as_str(), run.x, run.y, run.scale)).collect::<Vec<_>>()); page };
        let all = |page: &Layout| page.runs.iter().map(|run| run.text.replace(' ', "")).collect::<String>();
        for width in [40, 75, 130, 400, least] {
            let page = layout(&whole, width);
            assert_eq!(all(&page), all(&most), "{style} {width} {body}");
            let case = || format!("{style} {width} {body}\n{:?}", page.runs.iter().map(|run| (run.text.as_str(), run.x, run.y, run.width())).collect::<Vec<_>>());
            let mut ends: HashMap<i32, i32> = HashMap::new();
            for (at, note) in page.runs.iter().enumerate().filter(|(_, run)| run.scale == 1) {
                let base = &page.runs[at - 1];
                pairs += 1;
                assert_eq!((base.scale, note.y), (2, base.y - 9), "{}", case());
                // Both stand in the middle of the column.
                let middle = |run: &TextRun| 2 * run.x + run.width();
                assert!((middle(base) - middle(note)).abs() <= 2, "{}", case());
                if style != "direction:rtl" {
                    let end = ends.insert(note.y, note.x + note.width());
                    assert!(end.is_none_or(|end| end <= note.x), "{}", case());
                }
            }
            if width >= least + if style.contains("indent") { 10 } else { 0 } {
                // Nothing is wider than the line.
                assert!(page.runs.iter().filter(|run| !run.text.trim().is_empty()).all(|run| run.x >= 0 && run.x + run.width() <= width), "{least} {}", case());
            } else { broken += 1; }
        }
    }
    assert!(pairs > 5_000 && broken > 100, "{pairs} {broken}");
}
