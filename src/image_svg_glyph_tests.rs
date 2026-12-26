use super::*;

const RED: u32 = 0xffff0000;
const GREEN: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
const TEXT: u32 = 0xff112233;

/// A tenth of a pixel for a unit, and 100 pixels for the font size.
fn view(palette: &[u32]) -> GlyphView<'_> { GlyphView { units: 1000., scale: 0.1, advance: 1000., text: 0x112233, palette } }

fn document(attributes: &str, content: &str) -> GlyphDocument {
    GlyphDocument::parse(format!(r#"<svg version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {attributes}>{content}</svg>"#).as_bytes()).unwrap()
}

/// The first glyph of a document with these elements.
fn draw(content: &str) -> GlyphPicture { document("", content).draw("glyph1", &view(&[])).unwrap().unwrap() }

/// Left, top, right and bottom edge.
fn edges(picture: &GlyphPicture) -> [i32; 4] {
    [picture.left, picture.top, picture.left + picture.bitmap.width as i32, picture.top + picture.bitmap.height as i32]
}

/// The color of a pixel, with rows from the baseline downward.
fn at(picture: &GlyphPicture, x: i32, y: i32) -> u32 {
    let (x, y) = (x - picture.left, y - picture.top);
    if x < 0 || y < 0 || x >= picture.bitmap.width as i32 || y >= picture.bitmap.height as i32 { return 0; }
    picture.bitmap.pixels[y as usize * picture.bitmap.width + x as usize]
}

/// A red square of ten pixels on the baseline.
const SQUARE: &str = r##"<rect id="glyph1" y="-100" width="100" height="100" fill="#f00"/>"##;

#[test]
fn units_are_those_of_the_font() {
    let picture = draw(SQUARE);
    assert_eq!((edges(&picture), at(&picture, 0, -1), at(&picture, 9, -10), picture.foreground), ([0, -10, 10, 0], RED, RED, false));
    // Below the baseline and left of the pen, and far away from both.
    assert_eq!(edges(&draw(r#"<rect id="glyph1" x="-200" y="100" width="100" height="50"/>"#)), [-20, 10, -10, 15]);
    assert_eq!(edges(&draw(r#"<rect id="glyph1" x="-900" y="-3000" width="3900" height="3500"/>"#)), [-90, -300, 300, 50]);
    // A box of its own scales the document to the square of the font size, and
    // a size does so against the box.
    let sized = |attributes: &str| edges(&document(attributes, SQUARE).draw("glyph1", &view(&[])).unwrap().unwrap());
    assert_eq!(sized(r#"viewBox="0 0 2000 2000""#), [0, -5, 5, 0]);
    assert_eq!(sized(r#"viewBox="0 1000 1000 1000""#), [0, -110, 10, -100]);
    assert_eq!(sized(r#"viewBox="0 0 100 100" width="500" height="500""#), [0, -50, 50, 0]);
    assert_eq!(sized(r#"viewBox="0 0 100 100" width="50%" height="50%""#), [0, -50, 50, 0]);
    // The root does not cut a glyph, whatever it says.
    for cut in [r#"overflow="hidden""#, r#"overflow="hidden" clip="rect(0,0,0,0)""#, r#"style="overflow:hidden""#] { assert_eq!(sized(cut), [0, -10, 10, 0], "{cut}"); }
}

#[test]
fn a_glyph_is_used_like_a_definition() {
    // Neither other glyphs nor the elements around it count. The values of
    // the root do.
    let content = r##"<g fill="blue" transform="translate(500)" opacity="0.5" display="none"><rect id="glyph1" y="-100" width="100" height="100"/></g>
        <g id="glyph2" transform="translate(100)"><use xlink:href="#glyph1"/><rect y="-300" width="100" height="100" fill="#0f0"/></g>"##;
    let two = document(r#"fill="red""#, content);
    let [first, second] = ["glyph1", "glyph2"].map(|id| two.draw(id, &view(&[])).unwrap().unwrap());
    assert_eq!((edges(&first), at(&first, 5, -5)), ([0, -10, 10, 0], RED));
    assert_eq!((edges(&second), at(&second, 15, -5), at(&second, 15, -25)), ([10, -30, 20, 0], RED, GREEN));
    assert!(two.draw("glyph3", &view(&[])).unwrap().is_none());
    // A glyph can be the root, or be in the definitions.
    let root = GlyphDocument::parse(br#"<svg id="glyph1" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 500 500"><rect y="-50" width="50" height="50"/></svg>"#).unwrap();
    assert_eq!(edges(&root.draw("glyph1", &view(&[])).unwrap().unwrap()), [0, -10, 10, 0]);
    assert_eq!(edges(&draw(&format!("<defs><g>{SQUARE}</g></defs>"))), [0, -10, 10, 0]);
    // Nothing to see is a glyph too.
    for empty in [r#"<g id="glyph1"/>"#, r#"<rect id="glyph1" width="100" height="100" fill="none"/>"#, r#"<g id="glyph1" display="none"><rect width="9" height="9"/></g>"#] { assert_eq!(draw(empty).bitmap.pixels.len(), 0, "{empty}"); }
    assert_eq!(document(r#"width="0""#, SQUARE).draw("glyph1", &view(&[])).unwrap().unwrap().bitmap.pixels.len(), 0);
}

#[test]
fn definitions_come_along() {
    // Gradients that build on each other, clips, masks and patterns, each with
    // values from the elements around them.
    let content = r##"<defs><linearGradient id="a"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
        <g color="#0f0"><linearGradient id="c"><stop stop-color="currentColor"/></linearGradient></g>
        <linearGradient id="b" xlink:href="#a" gradientTransform="translate(0)"/>
        <clipPath id="cut"><rect y="-100" width="50" height="100"/></clipPath>
        <pattern id="tiles" width="100" height="100" patternUnits="userSpaceOnUse"><rect width="50" height="100" fill="blue"/></pattern>
        <rect id="glyph1" y="-100" width="100" height="100" fill="url(#b)"/>
        <rect id="glyph2" y="-100" width="100" height="100" fill="url(#c)" clip-path="url(#cut)"/>
        <rect id="glyph3" y="-100" width="100" height="100" fill="url('#tiles')"/>"##;
    let document = document("", content);
    let [first, second, third] = ["glyph1", "glyph2", "glyph3"].map(|id| document.draw(id, &view(&[])).unwrap().unwrap());
    let (left, right) = (at(&first, 0, -5), at(&first, 9, -5));
    assert!(left >> 16 & 255 > 230 && left & 255 < 25 && right & 255 > 230 && right >> 16 & 255 < 25, "{left:x} {right:x}");
    assert_eq!((edges(&second), at(&second, 2, -5)), ([0, -10, 5, 0], GREEN));
    assert_eq!((edges(&third), at(&third, 2, -5)), ([0, -10, 5, 0], BLUE));
    // Only what a glyph needs is drawn from. The root, the definitions around
    // all, one gradient with its base, their stops and parents, the glyph, and
    // the use of it.
    let target = document.ids["glyph1"];
    let part = document.part("glyph1", target);
    let names: Vec<&str> = part.iter().filter(|node| node.name != "#text").map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["svg", "defs", "defs", "linearGradient", "stop", "stop", "linearGradient", "rect", "use"]);
    for (index, node) in part.iter().enumerate() { assert!(node.children.iter().all(|child| part[*child].parent == Some(index))); }
}

#[test]
fn colors_come_from_text_and_palette() {
    let paint = |content: &str, palette: &[u32]| { let picture = document("", content).draw("glyph1", &view(palette)).unwrap().unwrap(); (at(&picture, 5, -5), picture.foreground) };
    let fill = |fill: &str| SQUARE.replace("#f00", fill);
    assert_eq!(paint(&fill("currentColor"), &[]), (TEXT, true));
    assert_eq!(paint(&fill("CurrentColor").replace("<rect", "<rect color='lime'"), &[]), (GREEN, true));
    // The default is black, and not the color of the text.
    assert_eq!(paint(r#"<rect id="glyph1" y="-100" width="100" height="100"/>"#, &[]), (0xff00_0000, false));
    let palette = [BLUE, 0x8000_ff00];
    assert_eq!(paint(&fill("var(--color0, red)"), &palette).0, BLUE);
    assert_eq!(paint(&fill("var(--color0)"), &palette).0, BLUE);
    // Without such an entry the other value counts, which can be another one.
    assert_eq!([paint(&fill("var(--color2, red)"), &palette).0, paint(&fill("var(--color0, red)"), &[]).0, paint(&fill("var(--color2, var(--color0))"), &palette).0], [RED, RED, BLUE]);
    // The alpha of the palette counts together with the opacity.
    assert_eq!(paint(&fill("var(--color1)"), &palette).0, 0x8000_ff00);
    assert_eq!(paint(&fill("var(--color1)").replace("<rect", "<rect fill-opacity='0.5'"), &palette).0 >> 24, 64);
    let stops = r##"<linearGradient id="a"><stop stop-color="var(--color0, red)"/></linearGradient>"##;
    assert_eq!(paint(&format!("{stops}{}", fill("url(#a)")), &palette).0, BLUE);
    // System colors and functions of later standards are not for fonts, so the
    // value from above counts.
    for wrong in ["ButtonText", "windowtext", "rgba(0,0,255,1)", "hsl(240,100%,50%)", "#0000ffff", "#00ff", "var(--color9, rgba(0,0,255,1))", "color(srgb 0 0 1)"] {
        assert_eq!(paint(&format!("<g id='glyph1' fill='red'>{}</g>", fill(wrong).replace("glyph1", "x")), &palette).0, RED, "{wrong}");
    }
    for right in ["rgb(0,0,255)", "rgb(0%,0%,100%)", "#00f", "#0000FF", "Blue", " blue "] { assert_eq!(paint(&fill(right), &[]).0, BLUE, "{right}"); }
}

#[test]
fn style_sheets_count_without_media() {
    let paint = |sheet: &str| { let picture = draw(&format!("<style>{sheet}</style><g class='g'>{}</g>", SQUARE.replace("#f00", "red").replace("<rect", "<rect class='a'"))); at(&picture, 5, -5) };
    assert_eq!(paint(".a{fill:blue}"), BLUE);
    assert_eq!(paint("@media all{.a{fill:blue}}"), RED);
    assert_eq!(paint("@media screen { .a{fill:blue} g{x:'}'} } .g .a{fill:#0f0} @MEDIA print{.a{fill:blue}}"), GREEN);
    // One that ends early, and one that never ends.
    assert_eq!([paint("@media screen;.a{fill:blue}"), paint(".a{fill:blue} @media screen{.a{fill:#0f0}")], [BLUE, BLUE]);
    let picture = draw(&format!("<style media='screen'>rect{{fill:blue}}</style><style media='all'>rect{{stroke:none}}</style>{SQUARE}"));
    assert_eq!(at(&picture, 5, -5), RED);
    let picture = draw(&SQUARE.replace("fill=\"#f00\"", "style='fill:var(--none, blue);transform:translate(100px)'"));
    assert_eq!((edges(&picture), at(&picture, 15, -5)), ([10, -10, 20, 0], BLUE));
}

#[test]
fn fonts_may_not_use_everything() {
    let content = |inner: &str| format!(r##"<g id="glyph1">{SQUARE}{inner}</g>"##).replacen(r#"<rect id="glyph1""#, "<rect", 1);
    let other = r##"<rect x="300" y="-100" width="100" height="100"/>"##;
    let hidden = [
        format!("<switch>{other}</switch>"), format!("<a>{other}</a>"), "<text x='300' font-size='300'>A</text>".into(), format!("<view>{other}</view>"),
        "<foreignObject x='300' y='-100' width='100' height='100'><p xmlns='http://www.w3.org/1999/xhtml'>A</p></foreignObject>".into(), "<script>x()</script>".into(),
        other.replace("300", "3em"), other.replace("width=\"100\"", "width=\"9ex\""), format!("<g><desc>{other}</desc><title>A</title><metadata>{other}</metadata></g>"),
        "<image x='300' y='-100' width='100' height='100' href='other.png'/>".into(),
        "<image x='300' y='-100' width='100' height='100' href=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='9' height='9'%3E%3Crect width='9' height='9'/%3E%3C/svg%3E\"/>".replace("href=\"", "href=\"").replace("xmlns='", "xmlns='"),
        "<image x='300' y='-100' width='100' height='100' href='data:image/x-portable-pixmap;base64,UDYgMSAxIDI1NQr/AAA='/>".into(),
    ];
    for hidden in &hidden { assert_eq!(edges(&draw(&content(hidden))), [0, -10, 10, 0], "{hidden}"); }
    // The same content without these names is there.
    assert_eq!(edges(&draw(&content(&format!("<g>{other}</g>")))), [0, -10, 40, 0]);
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    assert_eq!(edges(&draw(&content(&format!("<image x='300' y='-100' width='100' height='100' xlink:href='{png}'/>")))), [0, -10, 40, 0]);
    // Filters have the same pictures, and elements of the document.
    let filtered = |href: &str| {
        let picture = draw(&format!("<rect id='x' y='-100' width='100' height='100' fill='blue'/><filter id='f' x='0' y='0' width='1' height='1'><feImage href=\"{href}\"/></filter>{}", SQUARE.replace("/>", " filter='url(#f)'/>")));
        at(&picture, 5, -5)
    };
    assert_eq!([filtered("#x"), filtered("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='9' height='9'%3E%3Crect width='9' height='9'/%3E%3C/svg%3E"), filtered("other.png")], [BLUE, 0, 0]);
    assert_ne!(filtered(png), 0);
    // Animations never run, so the values are those of the document.
    let moving = SQUARE.replace("/>", "><set attributeName='x' to='500'/><animate attributeName='width' from='0' to='900' dur='1s'/></rect>");
    assert_eq!(edges(&draw(&moving)), [0, -10, 10, 0]);
}

#[test]
fn damaged_documents_have_no_glyphs() {
    for wrong in ["", "<svg", "<p xmlns='http://www.w3.org/1999/xhtml'/>", "<svg xmlns='http://www.w3.org/2000/svg'><g></svg>"] {
        let drawn = GlyphDocument::parse(wrong.as_bytes()).and_then(|document| document.draw("glyph1", &view(&[])));
        assert!(!matches!(drawn, Ok(Some(_))), "{wrong}");
    }
    assert!(GlyphDocument::parse(b"<svg xmlns='http://www.w3.org/2000/svg'>\xff</svg>").is_err());
    // Glyphs that use themselves or each other end, and too much work leaves
    // no picture.
    assert_eq!(edges(&draw(&format!("<g id='glyph1'><use href='#glyph1'/>{}</g>", SQUARE.replace("glyph1", "x")))), [0, -10, 10, 0]);
    let mut many = String::from(SQUARE).replace("glyph1", "n0");
    for index in 1..27 { many += &format!("<g id='n{index}'><use href='#n{0}'/><use href='#n{0}'/></g>", index - 1); }
    assert!(document("", &format!("{many}<use id='glyph1' href='#n26'/>")).draw("glyph1", &view(&[])).is_err_and(|error| !error.contains("nesting")));
}
