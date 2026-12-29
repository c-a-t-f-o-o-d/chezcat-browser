//! Pictures with `width` and `height` attributes beside style sheets.
use super::super::*;

const USUAL: &str = "img,video,input{max-width:100%;height:auto}";

/// The boxes of the elements `i` and `o`, with this file for the picture, in a
/// window of 400 pixels.
fn boxes(rules: &str, body: &str, file: Option<(usize, usize)>, zoom: f32) -> [(i32, i32); 2] {
    let mut doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0}}img,input,video,svg{{display:block;border:0;padding:0;margin:0}}{rules}</style><body>{body}"));
    // Without scripts a canvas only shows what is in it.
    doc.scripting_enabled = body.contains("<canvas");
    let node = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id));
    let files = file.map(|size| (node("i").unwrap(), size)).into_iter().collect();
    let page = build_viewport(&doc, (400.0 * zoom) as i32, (400.0 * zoom) as i32, zoom, &HashMap::new(), &files);
    ["i", "o"].map(|id| node(id).and_then(|node| page.border_rects[node]).map_or((0, 0), |rect| (rect.width, rect.height)))
}

fn size(rules: &str, body: &str, file: Option<(usize, usize)>) -> (i32, i32) { boxes(rules, body, file, 1.0)[0] }

const FILE: Option<(usize, usize)> = Some((800, 600));
const PICTURE: &str = "<img id=i alt='' width=800 height=600>";

#[test]
fn a_style_sheet_overrides_the_size_attributes_of_a_picture_also_with_auto() {
    for (rules, expected) in [
        ("", (800, 600)),
        (USUAL, (400, 300)),
        ("img{max-width:100%}", (400, 600)),
        ("img{width:200px}", (200, 600)),
        ("img{width:200px;height:auto}", (200, 150)),
        ("img{height:300px}", (800, 300)),
        ("img{height:300px;width:auto}", (400, 300)),
        ("img{width:100%;height:auto}", (400, 300)),
        // Other ways to say `auto`, and values that are none.
        ("img{width:200px;height:initial}", (200, 150)),
        ("img{width:200px;height:unset}", (200, 150)),
        ("img{width:200px;--h:auto;height:var(--h)}", (200, 150)),
        ("img{width:200px;height:var(--none)}", (200, 150)),
        ("img{width:200px;height:tall}", (200, 600)),
        ("img{width:200px;height:-5px}", (200, 600)),
        // A later rule still wins.
        ("img{height:auto}img{height:50px}", (800, 50)),
        ("img{height:auto!important}img{width:200px;height:50px}", (200, 150)),
        // A percentage without a reference is `auto`, and not the attribute.
        ("img{width:200px;height:50%}", (200, 150)),
    ] {
        assert_eq!(size(rules, PICTURE, FILE), expected, "{rules}");
        // Before the file is there, the attributes give the shape.
        assert_eq!(size(rules, PICTURE, None), expected, "without the file, {rules}");
    }
    assert_eq!(size(USUAL, "<img id=i alt='' width=800 height=600 style='height:90px'>", FILE), (400, 90));
    assert_eq!(size("", "<img id=i alt='' width=800 height=600 style='width:80px;height:auto'>", FILE), (80, 60));
    // The file is larger than the attributes say.
    assert_eq!(size(USUAL, "<img id=i alt='' width=200 height=150>", Some((1600, 1200))), (200, 150));
    assert_eq!(size("img{width:auto}", "<img id=i alt='' width=80 height=60>", Some((160, 120))), (80, 60));
    assert_eq!(size("img{width:auto;height:auto}", "<img id=i alt='' width=80 height=60>", Some((160, 120))), (160, 120));
    // Its own shape wins over that of the attributes.
    assert_eq!(size("img{width:100px;height:auto}", "<img id=i alt='' width=80 height=80>", Some((160, 120))), (100, 75));
}

#[test]
fn every_kind_of_container_keeps_the_shape_of_a_picture() {
    let around = |outer: &str| format!("<div id=o style='{outer}'>{PICTURE}</div>");
    for file in [FILE, None] {
        for (outer, rules, expected) in [
            ("width:200px", "", (200, 150)),
            ("width:200px;display:flex;align-items:flex-start", "", (200, 150)),
            ("width:200px;display:flex;flex-direction:column;align-items:flex-start", "", (200, 150)),
            ("width:200px;display:grid;grid-template-columns:200px", "", (200, 150)),
            ("width:200px;position:relative", "img{position:absolute}", (200, 150)),
            ("width:200px", "img{display:inline}", (200, 150)),
            ("width:200px", "img{display:inline-block}", (200, 150)),
            ("width:200px;overflow:hidden", "", (200, 150)),
            ("width:200px;position:relative", "img{position:relative}", (200, 150)),
        ] {
            assert_eq!(size(&format!("{USUAL}{rules}"), &around(outer), file), expected, "{outer} {rules} {file:?}");
        }
        for (rules, expected) in [("img{position:absolute;width:80px;height:auto}", (80, 60)), ("img{position:absolute;height:60px;width:auto}", (80, 60)),
            ("img{position:absolute;width:80px}", (80, 600)), ("img{position:fixed;width:50%;height:auto}", (200, 150))] {
            assert_eq!(size(rules, PICTURE, file), expected, "{rules} {file:?}");
        }
        assert_eq!(size(USUAL, &format!("<table cellspacing=0 cellpadding=0 width=200><tr><td>{PICTURE}</table>"), file), (200, 150), "{file:?}");
    }
}

#[test]
fn a_percentage_of_a_picture_lets_its_container_be_smaller() {
    let around = |outer: &str| format!("<div id=o style='{outer}'>{PICTURE}</div>");
    // The preferred width is that of the picture, and the smallest one nothing.
    assert_eq!(boxes(USUAL, &around("display:inline-block"), FILE, 1.0), [(400, 300), (400, 300)]);
    assert_eq!(boxes("img{width:50%;height:auto}", &around("display:inline-block"), FILE, 1.0)[0], (200, 150));
    let grid = "<div style='display:grid;width:400px;grid-template-columns:auto 300px'><div id=o><img id=i alt='' width=800 height=600></div><p>x</p></div>";
    assert_eq!(boxes(USUAL, grid, FILE, 1.0)[0], (100, 75));
    // A calculation keeps its fixed part, and a smallest height counts.
    let least = |rules: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0}}img{{display:block;{rules}}}</style><body><table cellspacing=0 cellpadding=0 width=1><tr><td id=o>{PICTURE}</table>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("o")).unwrap();
        let picture = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("i")).unwrap();
        build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::from([(picture, (800, 600))])).border_rects[node].unwrap().width
    };
    assert_eq!(least("height:auto;max-width:calc(50% + 40px)"), 40);
    assert_eq!(least("height:auto;max-width:100%;min-height:60px"), 80);
    assert_eq!(least("height:auto;max-width:100px"), 100);
}

#[test]
fn the_attributes_follow_the_rules_of_html_for_dimensions() {
    for (attributes, expected) in [
        ("width=100", (100, 75)),
        ("height=60", (80, 60)),
        ("width=100px height=50px", (100, 50)),
        ("width='  100' height=50.9em", (100, 51)),
        ("width=50%", (200, 150)),
        ("width=12.5% height=30", (50, 30)),
        ("width=100 height=50%", (100, 75)),
        ("width=+100 height=60", (80, 60)),
        ("width=-100 height=60", (80, 60)),
        ("width=.5 height=60", (80, 60)),
        ("width=1e2 height=60", (1, 60)),
        ("width=x height=''", (400, 300)),
        ("width=0 height=0", (0, 0)),
    ] {
        assert_eq!(size("img{max-width:400px}", &format!("<img id=i alt='' {attributes}>"), FILE), expected, "{attributes}");
    }
    // A height in percent has a reference here.
    assert_eq!(size("", "<div style='height:100px'><img id=i alt='' height=50%></div>", FILE), (66, 50));
    // Tables take no width of zero.
    let table = |attribute: &str| boxes("", &format!("<table id=o cellspacing=0 cellpadding=0 {attribute}><tr><td>ab</table>"), None, 1.0)[1].0;
    let usual = table("");
    assert_eq!([table("width=0"), table("width=200px"), table("width='50%x'"), table("width=x")], [usual, 200, 200, usual]);
    assert_eq!(boxes("", "<table id=o cellspacing=5px cellpadding='+3.9'><tr><td>ab</table>", None, 1.0)[1].0, usual + 16);
}

#[test]
fn other_pictures_with_the_attributes_follow_the_same_rules() {
    for file in [FILE, None] {
        for element in ["<video id=i width=800 height=600></video>", "<input id=i type=image alt='' width=800 height=600>"] {
            assert_eq!(size(USUAL, element, file), (400, 300), "{element} {file:?}");
            assert_eq!(size("", element, file), (800, 600), "{element} {file:?}");
            assert_eq!(size(&format!("{USUAL}video,input{{position:absolute}}"), element, file), (400, 300), "{element} {file:?}");
        }
    }
    assert_eq!(size("input{height:90px;width:auto}", "<input id=i type=image alt='' width=800 height=600>", None), (120, 90));
    // A video has a usual width, and its shape comes from the attributes.
    assert_eq!(size("video{width:auto;height:auto}", "<video id=i width=160 height=90></video>", None), (300, 169));
    assert_eq!(size("", "<video id=i></video>", None), (300, 150));
    assert_eq!(size("video{width:200px}", "<video id=i></video>", None), (200, 100));
}

#[test]
fn drawings_in_the_page_follow_the_same_rules() {
    let drawing = |attributes: &str| format!("<svg id=i viewBox='0 0 800 600' {attributes}></svg>");
    for (rules, attributes, expected) in [
        ("", "width=800 height=600", (800, 600)),
        ("svg{max-width:100%;height:auto}", "width=800 height=600", (400, 300)),
        ("svg{width:200px}", "width=800 height=600", (200, 600)),
        ("svg{width:200px;height:auto}", "width=800 height=600", (200, 150)),
        ("svg{font-size:20px}", "width=2em height=30px", (40, 30)),
        ("", "width=50% height=30", (200, 30)),
        // Bounds of every kind, once with padding inside of the size.
        ("svg{max-height:150px}", "", (200, 150)),
        ("svg{min-width:300px;width:100px}", "", (300, 225)),
        ("svg{box-sizing:border-box;padding:10px;width:100px;height:80px}", "", (100, 80)),
    ] {
        assert_eq!(size(rules, &drawing(attributes), FILE), expected, "{rules} {attributes}");
    }
}

#[test]
fn an_image_out_of_the_flow_takes_the_size_of_the_chosen_source() {
    let picture = "<picture><source srcset=/w width=200 height=60><img id=i alt='' width=30 height=20></picture>";
    for file in [FILE, None] {
        for position in ["absolute", "fixed", "relative", "static"] {
            assert_eq!(size(&format!("img{{position:{position}}}"), picture, file), (200, 60), "{position} {file:?}");
            assert_eq!(size(&format!("img{{position:{position};width:100px;height:auto}}"), picture, file).0, 100);
        }
    }
    // Without a file and attributes there is no shape to keep.
    assert_eq!(size("img{height:300px}", "<img id=i alt=''>", None).0, size("", "<img id=i alt=''>", None).0);
    // The shape of a picture that is not there comes from the source too.
    assert_eq!(size("img{width:100px;height:auto}", picture, None), (100, 30));
}

#[test]
fn the_size_of_the_border_box_counts_with_the_attributes() {
    let rules = "img{box-sizing:border-box;padding:10px;border:5px solid}";
    for file in [FILE, None] {
        assert_eq!(size(rules, "<img id=i alt='' width=130 height=100>", file), (130, 100), "{file:?}");
        assert_eq!(size(&format!("{rules}img{{height:auto}}"), "<img id=i alt='' width=130 height=100>", file).0, 130, "{file:?}");
    }
    assert_eq!(size(&format!("{rules}img{{height:auto}}"), "<img id=i alt='' width=130 height=1>", FILE), (130, 105));
}

#[test]
fn the_zoom_of_the_page_changes_every_size_alike() {
    for zoom in [0.5, 1.5, 2.0] {
        let scaled = |size: i32| (size as f32 * zoom).round() as i32;
        for file in [FILE, None] {
            assert_eq!(boxes(USUAL, PICTURE, file, zoom)[0], (scaled(400), scaled(300)), "{zoom} {file:?}");
            assert_eq!(boxes("", "<img id=i alt='' width=90 height=60>", file, zoom)[0], (scaled(90), scaled(60)), "{zoom} {file:?}");
            assert_eq!(boxes("img{width:160px;height:auto}", "<img id=i alt='' width=16 height=9>", file.map(|_| (1600, 900)), zoom)[0], (scaled(160), scaled(90)), "{zoom} {file:?}");
        }
    }
}

/// A drawing with a shape of 4 to 3 and no size.
const SHAPE: &str = "<svg id=i viewBox='0 0 80 60'></svg>";

#[test]
fn a_drawing_with_a_shape_and_no_size_fills_its_place() {
    for (outer, rules, expected) in [
        ("width:200px", "", (200, 150)),
        ("width:200px", "svg{display:inline}", (200, 150)),
        ("width:200px", "svg{display:inline-block}", (200, 150)),
        ("width:200px", "svg{margin:0 20px 0 10px;padding:5px;border:5px solid}", (170, 133)),
        ("width:200px;display:flex", "svg{align-self:flex-start}", (200, 150)),
        ("width:200px;display:flex;flex-direction:column", "", (200, 150)),
        ("width:200px;display:flex;flex-direction:column;align-items:flex-start", "", (200, 150)),
        ("width:200px;display:grid", "", (200, 150)),
        ("width:200px;display:grid;grid-template-columns:120px 80px", "", (120, 90)),
        ("width:200px;position:relative", "svg{position:absolute}", (200, 150)),
        ("width:200px;position:relative", "svg{position:absolute;left:30px;right:50px}", (120, 90)),
        // Shrinking places have the width of the window at most.
        ("display:inline-block", "", (400, 300)),
        ("position:absolute", "", (400, 300)),
        // Given sides, also those that depend on the place.
        ("width:200px", "svg{width:100px}", (100, 75)),
        ("width:200px", "svg{width:50%}", (100, 75)),
        ("width:200px", "svg{height:30px}", (40, 30)),
        ("width:200px;height:100px", "svg{height:60%}", (80, 60)),
        ("width:200px", "svg{height:60%}", (200, 150)),
        ("width:200px;display:flex", "svg{height:30px}", (40, 30)),
        // Bounds keep the shape where they can.
        ("width:200px", "svg{max-width:100px}", (100, 75)),
        ("width:200px", "svg{max-height:60px}", (80, 60)),
        ("width:200px", "svg{min-height:300px}", (400, 300)),
        ("width:200px", "svg{min-width:240px}", (240, 180)),
        ("width:200px", "svg{max-width:100px;min-height:150px}", (100, 150)),
        ("width:200px", "svg{min-width:100px;max-height:30px}", (100, 30)),
    ] {
        for file in [Some((80, 60)), None] {
            assert_eq!(size(rules, &format!("<div id=o style='{outer}'>{SHAPE}</div>"), file), expected, "{outer} | {rules}");
        }
    }
    let table = format!("<table cellspacing=0 cellpadding=0 width=200><tr><td>{SHAPE}</table>");
    assert_eq!(size("", &table, Some((80, 60))), (200, 150));
    for zoom in [0.5, 2.0] {
        assert_eq!(boxes("", &format!("<div style='width:200px'>{SHAPE}</div>"), Some((80, 60)), zoom)[0], ((200.0 * zoom) as i32, (150.0 * zoom) as i32));
    }
}

#[test]
fn a_drawing_without_a_size_leaves_room_for_the_others() {
    // Its smallest width is nothing, so it shrinks and the text keeps its room.
    let [drawing, text] = boxes("", &format!("<div style='display:flex;width:200px'>{SHAPE}<p id=o style='margin:0'>abcde</p></div>"), Some((80, 60)), 1.0);
    assert_eq!((drawing.0 + text.0, text.0), (200, 60));
    let [drawing, text] = boxes("", &format!("<table cellspacing=0 cellpadding=0 width=200><tr><td>{SHAPE}<td id=o>abcde</table>"), Some((80, 60)), 1.0);
    assert!(drawing.0 + text.0 == 200 && text.0 >= 60, "{drawing:?} {text:?}");
    // Bounds are its smallest and preferred width.
    for (rules, expected) in [("svg{min-width:120px}", 120), ("svg{min-height:60px}", 80), ("svg{max-width:90px}", 90), ("svg{width:70px}", 70), ("svg{height:30px}", 40), ("svg{min-width:40px;min-height:60px}", 80)] {
        assert_eq!(boxes(rules, &format!("<div id=o style='display:inline-block'>{SHAPE}</div>"), Some((80, 60)), 1.0)[1].0, expected, "{rules}");
    }
}

#[test]
fn what_a_drawing_says_about_its_size_decides_about_its_shape() {
    for (attributes, rules, expected) in [
        // The shape of the viewBox, however small its numbers are.
        ("viewBox='0 0 .5 .25'", "", (200, 100)),
        ("viewBox='0 0 1 3'", "svg{width:10px}", (10, 30)),
        ("viewBox='-5 -5 160,40'", "", (200, 50)),
        ("viewBox='0 0 80 60' width=100%", "", (200, 150)),
        ("viewBox='0 0 80 60' width=50%", "", (100, 75)),
        ("viewBox='0 0 80 60' height=100%", "", (200, 150)),
        ("viewBox='0 0 80 60' width=100% height=100%", "", (200, 150)),
        // One side of its own gives the other one.
        ("viewBox='0 0 80 60' height=30", "", (40, 30)),
        // Without a shape the sides do not depend on each other.
        ("", "svg{width:100px}", (100, 150)),
        ("", "svg{height:30px}", (300, 30)),
        ("", "svg{max-width:100%}", (200, 150)),
        ("viewBox='0 0 0 5'", "svg{width:100px}", (100, 150)),
        ("viewBox='wide'", "svg{width:100px}", (100, 150)),
        ("width=100%", "", (200, 150)),
        ("width=80", "svg{max-width:40px}", (40, 150)),
        // Two sides are a shape.
        ("width=300 height=150", "svg{max-width:100%;height:auto}", (200, 100)),
    ] {
        let natural = if attributes.contains("80 60' height=30") { (40, 30) } else if attributes == "width=80" { (80, 150) } else { (300, 150) };
        assert_eq!(size(rules, &format!("<div style='width:200px'><svg id=i {attributes}></svg></div>"), Some(natural)), expected, "{attributes} | {rules}");
    }
}

/// A picture file with a shape of 4 to 3, or with sides that do not depend on
/// each other, in the place of its natural size.
fn file(extent: crate::image::natural_size::Extent) -> Option<(usize, usize)> { Some(crate::image::natural_size::entry((80, 60), extent)) }

#[test]
fn a_file_with_a_shape_and_no_size_fills_its_place() {
    use crate::image::natural_size::Extent;
    let shape = file(Extent::Shape(4.0 / 3.0));
    for (outer, rules, expected) in [
        ("width:200px", "", (200, 150)),
        ("width:200px", "img{display:block;margin:0 20px 0 10px;padding:5px;border:5px solid}", (170, 133)),
        ("width:200px;display:flex", "img{align-self:flex-start}", (200, 150)),
        ("width:200px;display:flex;flex-direction:column", "", (200, 150)),
        ("width:200px;display:grid", "", (200, 150)),
        ("width:200px;position:relative", "img{position:absolute;left:30px;right:50px}", (120, 90)),
        ("display:inline-block", "", (400, 300)),
        ("width:200px", "img{width:100px}", (100, 75)),
        ("width:200px", "img{height:30px}", (40, 30)),
        ("width:200px", "img{max-width:100px}", (100, 75)),
        ("width:200px", "img{max-height:60px}", (80, 60)),
        ("width:200px", "img{width:auto;height:auto;max-width:100%}", (200, 150)),
    ] {
        assert_eq!(size(rules, &format!("<div id=o style='{outer}'><img id=i></div>"), shape), expected, "{outer} | {rules}");
    }
    for (attributes, expected) in [("width=100", (100, 75)), ("height=30", (40, 30)), ("width=100 height=20", (100, 20)), ("width=50%", (100, 75))] {
        assert_eq!(size("", &format!("<div style='width:200px'><img id=i {attributes}></div>"), shape), expected, "{attributes}");
    }
    let sides = file(Extent::Sides([false; 2]));
    for (rules, expected) in [("", (80, 60)), ("img{width:100px}", (100, 60)), ("img{height:30px}", (80, 30)), ("img{max-width:40px}", (40, 60))] {
        assert_eq!(size(rules, "<div style='width:200px'><img id=i></div>", sides), expected, "{rules}");
    }
    // A size of its own is not changed by any of this.
    assert_eq!(size("", "<div style='width:200px'><img id=i></div>", file(Extent::Whole)), (80, 60));
}

/// Section 10.4 of CSS 2.1: the size of a picture of 80 by 60 whose width and
/// height are `auto`, in the order of the rows of its table.
/// https://www.w3.org/TR/CSS21/visudet.html#min-max-widths
fn within([min_w, max_w, min_h, max_h]: [f64; 4]) -> (i32, i32) {
    let (w, h) = (80.0, 60.0);
    let (max_w, max_h) = (max_w.max(min_w), max_h.max(min_h));
    let (wide, narrow, high, low) = (w > max_w, w < min_w, h > max_h, h < min_h);
    let (width, height) = match (wide, narrow, high, low) {
        (false, false, false, false) => (w, h),
        (true, _, false, false) => (max_w, (max_w * h / w).max(min_h)),
        (_, true, false, false) => (min_w, (min_w * h / w).min(max_h)),
        (false, false, true, _) => ((max_h * w / h).max(min_w), max_h),
        (false, false, _, true) => ((min_h * w / h).min(max_w), min_h),
        (true, _, true, _) if max_w / w <= max_h / h => (max_w, (max_w * h / w).max(min_h)),
        (true, _, true, _) => ((max_h * w / h).max(min_w), max_h),
        (_, true, _, true) if min_w / w <= min_h / h => ((min_h * w / h).min(max_w), min_h),
        (_, true, _, true) => (min_w, (min_w * h / w).min(max_h)),
        (_, true, true, _) => (min_w, max_h),
        (true, _, _, true) => (max_w, min_h),
    };
    (width as i32, height as i32)
}

/// Smallest and largest width, smallest and largest height, for every row of
/// the table, also where a further limit stops the other side.
const LIMITS: &[[f64; 4]] = &[
    [0.0, 999.0, 0.0, 999.0], [0.0, 40.0, 0.0, 999.0], [0.0, 40.0, 45.0, 999.0], [120.0, 999.0, 0.0, 999.0], [120.0, 999.0, 0.0, 75.0],
    [0.0, 999.0, 0.0, 30.0], [60.0, 999.0, 0.0, 30.0], [0.0, 999.0, 90.0, 999.0], [0.0, 100.0, 90.0, 999.0],
    [0.0, 40.0, 0.0, 45.0], [0.0, 40.0, 33.0, 45.0], [0.0, 60.0, 0.0, 30.0], [48.0, 60.0, 0.0, 30.0],
    [120.0, 999.0, 120.0, 999.0], [120.0, 140.0, 120.0, 999.0], [160.0, 999.0, 90.0, 999.0], [160.0, 999.0, 90.0, 100.0],
    [120.0, 999.0, 0.0, 30.0], [0.0, 40.0, 90.0, 999.0],
    // The smallest size wins over a largest one that is smaller.
    [120.0, 40.0, 0.0, 999.0], [0.0, 999.0, 90.0, 30.0],
];

const ELEMENTS: [(&str, &str); 5] = [("<img id=i alt=''>", "img"), ("<video id=i></video>", "video"), ("<canvas id=i width=80 height=60></canvas>", "canvas"),
    ("<svg id=i width=80 height=60 viewBox='0 0 80 60'></svg>", "svg"), ("<input id=i type=image alt=''>", "input")];

/// Rules of the container and of the picture in it. None of them stretches or
/// shrinks the picture.
const CONTAINERS: [(&str, &str); 18] = [("", ""), ("", "display:inline"), ("", "display:inline-block"), ("", "float:left"), ("", "float:right"),
    ("position:relative", "position:absolute"), ("", "position:fixed"), ("", "position:relative"), ("display:flex;align-items:flex-start", ""),
    ("display:flex;align-items:flex-start", "flex-shrink:0"), ("display:inline-flex;align-items:flex-end", ""), ("display:flex;flex-wrap:wrap;align-items:flex-start", ""),
    ("display:flex;flex-direction:column;align-items:flex-start", ""), ("display:grid;align-items:start;justify-items:start", ""),
    ("display:grid;grid-template-columns:300px;align-items:start;justify-items:start", ""), ("display:table-cell", ""), ("overflow:hidden", ""), ("display:inline-block", "")];

/// Every picture in every container has this size.
fn everywhere(cases: &[(String, (i32, i32))]) {
    let mut wrong = Vec::new();
    for (element, name) in ELEMENTS {
        for (outer, own) in CONTAINERS {
            for (rules, expected) in cases {
                let sheet = format!("#o{{{outer}}}{name}{{width:auto;height:auto;border:0;padding:0;{own};{rules}}}");
                let file = (!matches!(name, "canvas" | "svg")).then_some((80, 60));
                let got = size(&sheet, &format!("<div id=o>{element}</div>"), file);
                if got != *expected { wrong.push(format!("{name} [{outer}] [{own}] {rules}: {got:?}, not {expected:?}")); }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {}\n{}", wrong.len(), ELEMENTS.len() * CONTAINERS.len() * cases.len(), wrong.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_picture_keeps_its_shape_within_its_limits_in_every_container() {
    everywhere(&LIMITS.iter().map(|&limits| {
        let [a, b, c, d] = limits;
        (format!("min-width:{a}px;max-width:{b}px;min-height:{c}px;max-height:{d}px"), within(limits))
    }).collect::<Vec<_>>());
}

/// With one side given, that side is brought into its limits first and then
/// gives the other one, whose limits do not change the first.
#[test]
fn a_given_side_gives_the_other_one_in_every_container() {
    let cases = [
        ("width:40px", (40, 30)), ("height:30px", (40, 30)), ("width:160px;max-width:120px", (120, 90)), ("width:40px;min-width:120px", (120, 90)),
        ("height:120px;max-height:30px", (40, 30)), ("height:30px;min-height:90px", (120, 90)), ("width:160px;max-height:30px", (160, 30)),
        ("width:40px;min-height:90px", (40, 90)), ("height:120px;max-width:40px", (40, 120)), ("height:30px;min-width:120px", (120, 30)),
        ("width:40px;height:90px", (40, 90)), ("width:40px;height:90px;max-height:50px;min-width:50px", (50, 50)),
        // Padding and lines around the content. The sizes here are those of the whole box.
        ("width:60px;padding:0 10px;box-sizing:border-box", (60, 30)), ("width:40px;padding:0 10px", (60, 30)),
        ("height:50px;border:10px solid;box-sizing:border-box", (60, 50)), ("max-width:60px;padding:5px 10px;box-sizing:border-box", (60, 40)),
        ("max-width:40px;padding:5px 10px", (60, 40)), ("min-height:100px;border:5px solid;box-sizing:border-box", (130, 100)),
        ("min-width:max-content;width:40px", (80, 60)), ("max-width:min-content;width:160px", (80, 60)), ("inline-size:40px", (40, 30)), ("max-block-size:30px", (40, 30)),
    ];
    everywhere(&cases.map(|(rules, expected)| (rules.to_owned(), expected)));
}

/// Flex and grid containers that stretch a picture or make it smaller.
/// https://www.w3.org/TR/css-flexbox-1/#algo-main-item
/// https://www.w3.org/TR/css-flexbox-1/#min-size-auto
/// https://www.w3.org/TR/css-grid-1/#grid-item-sizing
#[test]
fn a_picture_keeps_its_shape_when_its_container_stretches_or_shrinks_it() {
    let mut wrong = Vec::new();
    let start = "align-items:flex-start";
    for (element, name) in ELEMENTS {
        for (outer, own, expected) in [
            // Its own size is the smallest one, unless the page says otherwise.
            (format!("display:flex;width:40px;{start}"), "", (80, 60)),
            (format!("display:flex;width:40px;{start}"), "min-width:0", (40, 30)),
            ("display:flex;width:40px".into(), "min-width:0", (40, 30)),
            (format!("display:flex;width:40px;{start}"), "min-width:0;min-height:50px", (40, 50)),
            (format!("display:flex;width:40px;{start}"), "min-width:0;flex-shrink:0", (80, 60)),
            (format!("display:flex;width:100px;{start}"), "width:200px", (100, 75)),
            (format!("display:flex;width:40px;{start}"), "max-height:30px", (40, 30)),
            (format!("display:flex;width:20px;{start}"), "max-height:30px", (40, 30)),
            (format!("display:flex;width:200px;{start}"), "flex-grow:1", (200, 150)),
            (format!("display:flex;width:200px;{start}"), "flex-grow:1;max-width:120px", (120, 90)),
            (format!("display:flex;width:200px;{start}"), "flex-basis:40px", (80, 60)),
            (format!("display:flex;width:200px;{start}"), "flex-basis:40px;min-width:0", (40, 30)),
            (format!("display:flex;width:200px;{start}"), "flex-basis:160px", (160, 120)),
            (format!("display:flex;width:100px;{start}"), "width:200px;height:150px", (200, 150)),
            (format!("display:flex;width:50px;{start}"), "width:200px;padding:0 10px;box-sizing:border-box", (100, 60)),
            // A stretched side is a given one.
            ("display:flex;height:120px;width:300px".into(), "padding:15px 10px", (140, 120)),
            ("display:flex;flex-wrap:wrap;align-content:flex-start;height:120px;width:300px".into(), "", (80, 60)),
            ("display:flex;height:120px;width:300px".into(), "", (160, 120)),
            ("display:flex;height:120px;width:300px".into(), "max-height:90px", (120, 90)),
            ("display:flex;height:120px;width:300px".into(), "max-width:100px", (100, 120)),
            ("display:flex;height:120px;width:300px".into(), "align-self:center", (80, 60)),
            ("display:flex;flex-direction:column;width:200px".into(), "", (200, 150)),
            ("display:flex;flex-direction:column;width:200px".into(), "max-width:120px", (120, 90)),
            ("display:flex;flex-direction:column;width:200px".into(), "margin:0 auto", (80, 60)),
            (format!("display:flex;flex-direction:column;height:30px;{start}"), "", (80, 60)),
            (format!("display:flex;flex-direction:column;width:40px;{start}"), "", (80, 60)),
            (format!("display:flex;flex-direction:column;height:120px;width:300px;{start}"), "flex-grow:1", (160, 120)),
            (format!("display:flex;flex-direction:column;height:30px;{start}"), "min-height:0", (40, 30)),
            // In a grid a picture has its own size, if it is not told to stretch.
            ("display:grid;width:200px".into(), "", (80, 60)),
            ("display:grid;width:200px".into(), "max-width:40px", (40, 30)),
            ("display:grid;width:200px".into(), "justify-self:stretch", (200, 150)),
            ("display:grid;width:200px;height:120px".into(), "align-self:stretch", (160, 120)),
            ("display:grid;width:200px;height:120px".into(), "align-self:stretch;justify-self:stretch", (200, 150)),
            ("display:grid;width:200px;height:120px".into(), "place-self:center", (80, 60)),
            ("display:grid;grid-template-columns:40px".into(), "", (80, 60)),
            ("display:grid;grid-template-columns:40px".into(), "max-width:100%", (40, 30)),
            ("display:grid;grid-template-columns:40px".into(), "width:100%", (40, 30)),
        ] {
            let sheet = format!("#o{{{outer}}}{name}{{width:auto;height:auto;border:0;padding:0;{own}}}");
            let file = (!matches!(name, "canvas" | "svg")).then_some((80, 60));
            let got = size(&sheet, &format!("<div id=o>{element}</div>"), file);
            if got != expected { wrong.push(format!("{name} [{outer}] [{own}]: {got:?}, not {expected:?}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// The place and the size of a picture in a container of 200 by 120.
#[test]
fn a_picture_in_a_grid_follows_the_place_that_the_page_names() {
    let mut wrong = Vec::new();
    for (element, name) in ELEMENTS {
        for (outer, own, expected) in [
            ("", "", [0, 0, 80, 60]), ("align-items:normal", "", [0, 0, 80, 60]), ("align-items:center", "", [0, 30, 80, 60]),
            ("place-items:center", "", [60, 30, 80, 60]), ("place-items:end", "", [120, 60, 80, 60]), ("align-items:stretch", "", [0, 0, 160, 120]),
            ("align-items:stretch;justify-items:center", "", [20, 0, 160, 120]), ("align-items:stretch;justify-items:end", "", [40, 0, 160, 120]),
            ("align-items:stretch", "margin-left:auto", [40, 0, 160, 120]), ("align-items:stretch", "margin:0 auto", [20, 0, 160, 120]),
            ("align-items:stretch", "margin:10px", [10, 10, 133, 100]), ("align-items:stretch", "max-height:90px", [0, 0, 120, 90]),
            ("align-items:stretch", "align-self:normal", [0, 0, 80, 60]), ("align-items:stretch", "align-self:end", [0, 60, 80, 60]),
            ("align-items:stretch", "width:50px", [0, 0, 50, 120]), ("", "margin:auto", [60, 30, 80, 60]), ("", "margin-top:auto", [0, 60, 80, 60]),
            ("align-items:center", "height:50%", [0, 30, 80, 60]), ("", "height:100%", [0, 0, 160, 120]), ("place-items:center", "height:100%", [20, 0, 160, 120]),
            ("place-items:center", "height:100%;width:100%", [0, 0, 200, 150]), ("", "max-height:25%", [0, 0, 40, 30]),
        ] {
            let sheet = format!("body{{margin:0}}#o{{display:grid;width:200px;height:120px;{outer}}}{name}{{width:auto;height:auto;border:0;padding:0;{own}}}");
            let mut doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><body><div id=o>{element}</div>"));
            doc.scripting_enabled = name == "canvas";
            let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("i")).unwrap();
            let files = (!matches!(name, "canvas" | "svg")).then_some((node, (80, 60))).into_iter().collect();
            let page = build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &files);
            let got = page.border_rects[node].map(|rect| [rect.x, rect.y, rect.width, rect.height]);
            let origin = page.border_rects[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("o")).unwrap()].map_or([0; 2], |rect| [rect.x, rect.y]);
            let got = got.map(|[x, y, w, h]| [x - origin[0], y - origin[1], w, h]);
            if got != Some(expected) { wrong.push(format!("{name} [{outer}] [{own}]: {got:?}, not {expected:?}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// The width that a stretched picture has counts for the containers around it.
#[test]
fn a_container_is_as_wide_as_its_stretched_picture() {
    for (outer, expected) in [
        ("display:inline-flex;height:120px", (160, 120)), ("float:left;display:flex;height:120px", (160, 120)),
        ("display:inline-flex;height:120px;padding:10px;box-sizing:border-box", (153, 120)), ("display:inline-flex;height:120px;align-items:center", (80, 120)),
        ("display:inline-flex", (80, 60)), ("position:absolute;display:flex;height:120px", (160, 120)),
    ] {
        assert_eq!(boxes(&format!("#o{{{outer}}}"), "<div id=o><img id=i alt=''></div>", Some((80, 60)), 1.0)[1], expected, "{outer}");
    }
}
