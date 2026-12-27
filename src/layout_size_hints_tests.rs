//! Pictures with `width` and `height` attributes beside style sheets.
use super::super::*;

const USUAL: &str = "img,video,input{max-width:100%;height:auto}";

/// The boxes of the elements `i` and `o`, with this file for the picture, in a
/// window of 400 pixels.
fn boxes(rules: &str, body: &str, file: Option<(usize, usize)>, zoom: f32) -> [(i32, i32); 2] {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0}}img,input,video,svg{{display:block;border:0;padding:0;margin:0}}{rules}</style><body>{body}"));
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
