//! MathML formulas in pages, through the real App cascade, layout and paint.
use super::*;

fn open(css: &str, body: &str) -> App {
    let mut app = App::new();
    app.base_fonts.add("Test".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse_math(&crate::font::tests::math_fixture()).unwrap())).unwrap();
    app.fonts = app.base_fonts.clone();
    app.resize(600, 500);
    app.document = crate::html::parse(&format!("<!doctype html><html><head><style>html,body{{margin:0;background:#fff}}body,math{{font:50px Test}}{css}</style></head><body>{body}</body></html>"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn node(app: &App, id: &str) -> usize {
    (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(id)).unwrap()
}
fn size(app: &App, id: &str) -> (usize, usize) {
    let image = app.images.get(&node(app, id)).unwrap_or_else(|| panic!("no picture: {}", app.status));
    (image.width, image.height)
}
/// The page area that holds one color, as left, top, right and bottom.
fn area(app: &App, color: u32) -> Option<[i32; 4]> {
    let canvas = app.draw();
    let top = app.content_top();
    canvas.pixels.iter().enumerate().filter(|(_, pixel)| **pixel & 0xffffff == color)
        .map(|(at, _)| ((at % canvas.width) as i32, (at / canvas.width) as i32 - top))
        .fold(None, |found, (x, y)| {
            let [l, t, r, b] = found.unwrap_or([x, y, x, y]);
            Some([l.min(x), t.min(y), r.max(x), b.max(y)])
        })
}
const SQUARE: &str = "<mspace width=20px height=20px style='background:#ff0000' />";

#[test]
fn mathml_page_formula_sits_on_the_text_baseline() {
    let app = open("", &format!("A<math id=m>{SQUARE}<mn>1</mn></math><span style='display:inline-block;width:20px;height:20px;background:#0000ff'></span>"));
    let (formula, block) = (area(&app, 0xff0000).unwrap(), area(&app, 0x0000ff).unwrap());
    assert_eq!((formula[2] - formula[0], formula[3] - formula[1]), (19, 19));
    assert_eq!(formula[3], block[3], "both squares stand on the baseline");
    assert!(formula[0] >= 34 && block[0] >= formula[2] + 34, "{formula:?} {block:?}");
}

#[test]
fn mathml_page_display_formula_is_centered_on_its_own_line() {
    let app = open("", &format!("<math id=m display=block>{SQUARE}</math><div style='width:20px;height:20px;margin:auto;background:#0000ff'></div>"));
    let (formula, next) = (area(&app, 0xff0000).unwrap(), area(&app, 0x0000ff).unwrap());
    assert_eq!((formula[0], formula[2]), (next[0], next[2]));
    assert!(next[1] > formula[3], "{formula:?} {next:?}");
}

#[test]
fn mathml_page_formula_follows_style_and_zoom() {
    let fraction = "<math id=m><mfrac><mn>1</mn><mn>A</mn></mfrac></math>";
    let (small, large) = (size(&open("", fraction), "m"), size(&open("math{font-size:100px}", fraction), "m"));
    assert!((large.0 as i32 - 2 * small.0 as i32).abs() <= 3 && (large.1 as i32 - 2 * small.1 as i32).abs() <= 1, "{small:?} {large:?}");
    assert!(size(&open("math{math-style:normal}", fraction), "m").1 > small.1);
    let red = area(&open("math{color:#ff0000}", fraction), 0xff0000);
    assert!(red.is_some());
    assert!(area(&open("mfrac{color:#ff0000}", fraction), 0xff0000).is_some());
    let hidden = open("math{display:none}", fraction);
    assert!(!hidden.images.contains_key(&node(&hidden, "m")));
    assert!(area(&open("math{visibility:hidden;color:#ff0000}", fraction), 0xff0000).is_none());
}

#[test]
fn mathml_page_scripts_build_and_change_formulas() {
    let path = std::env::temp_dir().join(format!("chezcat-mathml-{}.html", std::process::id()));
    std::fs::write(&path, "<!doctype html><body><div id=host></div><script>
var ns='http://www.w3.org/1998/Math/MathML',m=document.createElementNS(ns,'math'),s=document.createElementNS(ns,'mspace');
m.setAttribute('id','m');s.setAttribute('id','s');s.setAttribute('width','30px');s.setAttribute('height','10px');m.appendChild(s);
document.getElementById('host').appendChild(m);
if(m.namespaceURI!==ns||m.localName!=='math'||s.getAttribute('width')!=='30px')throw new Error('names');
</script></body>").unwrap();
    let mut app = App::new();
    app.resize(400, 300);
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed, "{}", app.status);
    assert_eq!(app.scripting.as_ref().unwrap().report().lines().filter(|line| line.contains("error at")).collect::<Vec<_>>(), Vec::<&str>::new());

    assert_eq!(size(&app, "m").0, 30);
    let result = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, "document.getElementById('s').setAttribute('width','70px')");
    assert_eq!(result.errors, 0);
    app.reflow_preserving_drag();
    assert_eq!(size(&app, "m").0, 70);
}

#[test]
fn mathml_page_formula_leaves_no_loose_text() {
    let app = open("", "<p>A</p><math id=m><semantics><mn>1</mn><annotation encoding='application/x-tex'>AAAAAA</annotation></semantics></math><p>A</p>");
    assert_eq!(size(&app, "m").0, 34);
    let text: String = app.page.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(text.matches('A').count(), 2, "{text}");
}

#[test]
fn mathml_page_formula_text_can_be_found_and_copied() {
    let app = open("", "o<math id=m><msup><mi>V</mi><mn>1</mn></msup><mo>+</mo><mfrac><mi>A</mi><mphantom><mi>o</mi></mphantom></mfrac></math>o");
    let text: String = app.page.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(text, "oV1+Ao");
    let canvas = |app: &App| app.draw().pixels;
    let plain = canvas(&app);
    let mut app = app;
    app.find_open = true;
    app.find.set("+a");
    app.update_find(false);
    assert_eq!(app.matches.len(), 1);
    assert_ne!(canvas(&app), plain, "the match is highlighted below the formula");
    let runs = &app.page.runs;
    assert!(runs[0].x + runs[0].width() <= runs[1].x && runs[2].y < runs[1].y && runs[4].x + runs[4].width() <= runs[5].x);
    // Every run lies inside of the picture on the page.
    let (x, y, width, height) = app.page.items.iter().find_map(|item| match item {
        layout::PaintItem::Image { x, y, width, height, .. } => Some((*x, *y, *width, *height)), _ => None }).unwrap();
    for run in &runs[1..5] {
        assert!(run.x >= x && run.x + run.width() <= x + width && run.y + run.height() > y && run.y < y + height, "{run:?}");
    }
}

#[test]
fn mathml_page_matrix_has_the_height_of_its_letters() {
    // Three rows of 35 high letters with 5 above and below each.
    let cell = "<mtd style='padding:5px 0'><mn>1</mn></mtd>";
    let row = format!("<mtr style='background:#ff0000'>{cell}{cell}</mtr>");
    let app = open("math{color:#0000ff}", &format!("<div style='background:#00ff00'><math id=m display=block><mtable>{}</mtable></math></div>", row.repeat(3)));
    assert_eq!(size(&app, "m").1, 135);
    let (table, letters) = (area(&app, 0xff0000).unwrap(), area(&app, 0x0000ff).unwrap());
    assert_eq!(table[3] - table[1] + 1, 135);
    assert_eq!((letters[1] - table[1], table[3] - letters[3]), (5, 5));
}

#[test]
fn mathml_page_formula_boxes_follow_style_rules_and_the_window() {
    let app = open("mfrac{width:200px}mspace{height:30px;background:#ff0000}", "<math id=m><mfrac><mn>1</mn><mn>1</mn></mfrac><mspace width=10vw /></math>");
    let space = area(&app, 0xff0000).unwrap();
    assert_eq!((space[2] - space[0] + 1, space[3] - space[1] + 1), (60, 30));
    assert!((201..=203).contains(&space[0]), "{space:?}");
    let mut app = app;
    app.resize(300, 500);
    app.reflow();
    let space = area(&app, 0xff0000).unwrap();
    assert_eq!(space[2] - space[0] + 1, 30, "the space follows the new window");
}
