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

/// A page file with scripts, opened like any other page.
fn open_file(name: &str, body: &str) -> App {
    let path = std::env::temp_dir().join(format!("chezcat-mathml-{name}-{}.html", std::process::id()));
    std::fs::write(&path, format!("<!doctype html><style>body{{margin:0}}mspace{{height:20px}}</style>{body}")).unwrap();
    let mut app = App::new();
    app.resize(400, 300);
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed, "{}", app.status);
    clean(&app);
    app
}
fn clean(app: &App) {
    let report = app.scripting.as_ref().unwrap().report();
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{report}");
}
fn eval(app: &mut App, source: &str) {
    let result = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, source);
    assert_eq!(result.errors, 0, "{source}\n{}", app.scripting.as_ref().unwrap().report());
    app.reflow_preserving_drag();
}
/// Red pixels of the formula that the current layout holds.
fn red(app: &App) -> usize {
    let picture = app.page.formulas[&node(app, "m")].paint(&|| true).unwrap();
    picture.pixels.iter().filter(|pixel| **pixel == 0xffff0000).count()
}
/// Compare the box that a script reads with left, top, width and height
/// relative to the formula.
const PLACE: &str = "function place(id,want){var m=document.getElementById('m').getBoundingClientRect(),r=document.getElementById(id).getBoundingClientRect(),
got=[r.left-m.left,r.top-m.top,r.width,r.height].join();if(got!==want)throw new Error(id+' '+got+' not '+want);}";

#[test]
fn mathml_page_scripts_measure_every_element() {
    let source = "<div id=before style='height:30px'></div><math id=m display=block style='width:300px'><mrow id=row><mspace id=a width=20px /><mspace id=b width=30px style='margin:0 5px;padding:2px;border:1px solid' /></mrow><mspace id=c width=40px style='height:10px' /></math>
<div style='height:900px'></div>";
    let mut app = open_file("measure", source);
    // Boxes with a height from a rule hang below the baseline. The box of b is
    // 6 wider and higher and has a margin of 5 on both sides.
    let check = format!("{PLACE}var x=a0();function a0(){{var m=document.getElementById('m').getBoundingClientRect(),r=document.getElementById('a').getBoundingClientRect();return r.left-m.left;}}
place('row',[x,0,66,26].join());place('a',[x,3,20,20].join());place('b',[x+25,0,36,26].join());place('c',[x+66,3,40,10].join());
var b=document.getElementById('b');if([b.clientWidth,b.clientHeight,b.clientLeft,b.clientTop].join()!=='34,24,1,1')throw new Error('client');
if(document.getElementById('m').getBoundingClientRect().top!==30-window.scrollY)throw new Error('top');");
    eval(&mut app, &check);
    app.scroll_by(20);
    eval(&mut app, &check);
}

#[test]
fn mathml_page_scripts_measure_tables_and_left_out_elements() {
    let cell = |id: &str, more: &str| format!("<mtd id={id} {more} style='padding:0'><mspace width=20px /></mtd>");
    let table = format!("<math id=m><mtable id=t style='border-spacing:4px'><mtr id=r>{}{}</mtr><mtr>{}</mtr></mtable></math>", cell("a", "rowspan=2"), cell("b", ""), cell("c", ""));
    let mut app = open_file("table", &table);
    eval(&mut app, &format!("{PLACE}place('t','0,0,52,52');place('r','4,4,44,20');place('a','4,4,20,44');place('b','28,4,20,20');place('c','28,28,20,20');"));
    let scripts = "<math id=m><mmultiscripts><mspace width=20px /><mspace id=s width=20px /><none id=n /><mprescripts id=p /></mmultiscripts><semantics><mspace width=5px /><annotation id=x>AA</annotation></semantics></math>";
    let mut app = open_file("missing", scripts);
    eval(&mut app, "['p','x'].forEach(function(id){var r=document.getElementById(id).getBoundingClientRect();if(r.width!==0||r.height!==0)throw new Error(id+' '+r.width);});
var s=document.getElementById('s').getBoundingClientRect(),n=document.getElementById('n').getBoundingClientRect();if(s.width!==20||n.width!==0||n.left<20)throw new Error('scripts '+n.left);");
}

#[test]
fn mathml_page_boxes_keep_their_size_under_zoom_and_direction() {
    let source = "<math id=m dir=rtl><mspace id=a width=20px /><mspace id=b width=30px /></math>";
    let mut app = open_file("zoom", source);
    let check = format!("{PLACE}place('a','30,0,20,20');place('b','0,0,30,20');");
    eval(&mut app, &check);
    app.set_zoom(2.0);
    eval(&mut app, &check);
    // A transform of the formula moves its elements as well.
    eval(&mut app, "document.getElementById('m').setAttribute('style','display:block;transform:translate(50px,10px)')");
    eval(&mut app, &check);
}

#[test]
fn mathml_page_pointer_meets_the_innermost_element() {
    let source = "<style>#a:hover{background:#ff0000}#n{pointer-events:none}#h{visibility:hidden}</style>
<math id=m><mrow id=row><mspace id=a width=20px /><mspace id=n width=20px /><mspace id=h width=20px /></mrow><mfrac id=f><mspace id=u width=20px /><mspace id=d width=20px /></mfrac></math>";
    let mut app = open_file("pointer", source);
    let at = |app: &App, id: &str| {
        let rect = app.page.border_rects[node(app, id)].unwrap();
        (rect.x + rect.width / 2, rect.y + rect.height / 2)
    };
    for (id, hit) in [("a", "a"), ("n", "row"), ("h", "row"), ("u", "u"), ("d", "d")] {
        let (x, y) = at(&app, id);
        assert_eq!(app.page.element_node_at(x, y), Some(node(&app, hit)), "{id}");
    }
    let (x, y) = at(&app, "a");
    app.pointer_move(x, y + app.content_top(), false);
    app.reflow_preserving_drag();
    assert_eq!(red(&app), 400, "the hover rule of one element");
    // A link around the formula stays a link.
    let app = open("", "<a href='#x'><math><mspace id=a width=20px height=20px /></math></a>");
    let (x, y) = at(&app, "a");
    assert_eq!(app.page.element_node_at(x, y), Some(node(&app, "a")));
    assert!(app.page.link_node_at(x, y).is_some());
}

#[test]
fn mathml_page_elements_have_a_class_list() {
    let mut app = open_file("class", "<style>.on{background:#ff0000}</style><math id=m><mspace id=a width=20px /></math>");
    eval(&mut app, "var a=document.getElementById('a');a.classList.add('on','x');a.classList.remove('x');if(a.getAttribute('class')!=='on'||!a.classList.contains('on'))throw new Error('class');");
    assert_eq!(red(&app), 400);
}
