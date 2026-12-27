//! The size of images that comes from the attributes of the chosen source.
use super::*;

/// The box of the image in this body, in a window of 400 pixels. Its file has
/// 80 by 40 pixels, if it is there.
fn size(body: &str, zoom: f32, file: bool) -> (i32, i32) {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0}}img{{display:block}}</style><body>{body}"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("i")).unwrap();
    let files = if file { HashMap::from([(node, (80, 40))]) } else { HashMap::new() };
    let page = build_viewport(&doc, 400, 400, zoom, &HashMap::new(), &files);
    page.border_rects[node].map_or((0, 0), |rect| (rect.width, rect.height))
}

const WIDE: &str = "<source media='(min-width:300px)' srcset=/w width=200 height=60>";
const OWN: &str = "<img id=i src=/i width=30 height=20 alt=''>";

#[test]
fn an_image_has_the_size_that_the_chosen_source_gives_it() {
    for (sources, box_size) in [
        (WIDE, (200, 60)),
        ("<source media='(min-width:500px)' srcset=/w width=200 height=60>", (30, 20)),
        ("<source media='(min-width:500px)' srcset=/w width=200 height=60><source srcset=/v width=7 height=9><source srcset=/u width=1 height=1>", (7, 9)),
        // Without the attributes the image has its own size.
        ("<source srcset=/w><source srcset=/v width=7 height=9>", (30, 20)),
        // One of the attributes is enough for the source to count.
        ("<source srcset=/w width=200>", (200, 100)),
        ("<source srcset=/w height=60>", (120, 60)),
        ("<source srcset=/w width=x height=''>", (80, 40)),
        // Sources that cannot be chosen.
        ("<source width=7 height=9><source srcset='' width=7 height=9><source srcset=/w type=image/x width=7 height=9><source srcset=/w media='(' width=7 height=9>", (30, 20)),
    ] {
        assert_eq!(size(&format!("<picture>{sources}{OWN}</picture>"), 1.0, true), box_size, "{sources}");
    }
    assert_eq!(size(&format!("<picture>{OWN}{WIDE}</picture>"), 1.0, true), (30, 20), "a source after the image");
    assert_eq!(size(&format!("<picture>{WIDE}<span>{OWN}</span></picture>"), 1.0, true), (30, 20), "an image deeper in the picture");
    assert_eq!(size(&format!("<div>{WIDE}{OWN}</div>"), 1.0, true), (30, 20), "no picture");
}

#[test]
fn every_way_to_lay_an_image_out_uses_the_chosen_source() {
    let picture = |style: &str, image: &str| format!("<picture style='display:contents'>{WIDE}<img id=i src=/i alt='' {image} style='{style}'></picture>");
    let own = "width=30 height=20";
    for file in [true, false] {
        assert_eq!(size(&picture("", own), 1.0, file), (200, 60), "a block, {file}");
        assert_eq!(size(&picture("display:inline", own), 1.0, file), (200, 60), "in a line, {file}");
        assert_eq!(size(&format!("<div style='display:flex;align-items:start'>{}</div>", picture("", own)), 1.0, file), (200, 60), "a flex item, {file}");
        assert_eq!(size(&picture("position:absolute", ""), 1.0, file), (200, 60), "out of the flow, {file}");
        assert_eq!(size(&picture("width:50px;height:10px", own), 1.0, file), (50, 10), "a style wins, {file}");
    }
    assert_eq!(size(&format!("<picture style='display:contents'>{WIDE}<img id=i src=/i sizes=auto {own}></picture>"), 1.0, true), (200, 60));
    // The window has 200 CSS pixels at twice the size, and 800 at half of it.
    assert_eq!(size(&picture("", own), 2.0, true), (60, 40));
    assert_eq!(size(&picture("", own), 0.5, true), (100, 30));
}

#[test]
fn the_width_around_an_image_follows_the_chosen_source() {
    let doc = crate::html::parse(&format!("<!doctype html><body><div id=a style='display:inline-block'><picture>{WIDE}{OWN}</picture></div>"));
    let node = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    for files in [HashMap::new(), HashMap::from([(node("i"), (80, 40))])] {
        assert_eq!(build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &files).border_rects[node("a")].unwrap().width, 200);
    }
}
