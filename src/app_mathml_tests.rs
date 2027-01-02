//! MathML formulas in pages, through the real App cascade, layout and paint.
use super::*;
use crate::fonts::Book;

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
#[test]
fn mathml_page_scripts_change_notations_lines_and_labels() {
    let source = "<math id=m><mtable id=t><mlabeledtr><mtd id=l><mspace width=20px /></mtd><mtd style='padding:0'><menclose id=e mathcolor=red><mspace id=s width=40px style='background:#0000ff' /></menclose></mtd></mlabeledtr></mtable></math>";
    let mut app = open_file("notations", source);
    let width = "document.getElementById('m').getBoundingClientRect().width";
    // The label is a part of the formula with a box of its own.
    eval(&mut app, &format!("var w={width},l=document.getElementById('l').getBoundingClientRect();if(l.width!==20||l.left<40)throw new Error('label '+l.width+' '+l.left);"));
    assert_eq!(red(&app), 0);
    eval(&mut app, "document.getElementById('e').setAttribute('notation','box')");
    assert!(red(&app) > 60, "{}", red(&app));
    eval(&mut app, &format!("if(!({width}>w))throw new Error('box '+{width});"));
    eval(&mut app, "document.getElementById('e').setAttribute('notation','verticalstrike')");
    let strike = red(&app);
    assert!(strike > 10 && strike < 60, "{strike}");
    eval(&mut app, &format!("if({width}!==w)throw new Error('strike '+{width});document.getElementById('e').removeAttribute('notation');document.getElementById('t').setAttribute('mathcolor','red');document.getElementById('t').setAttribute('frame','solid');"));
    assert!(red(&app) > 60);
    eval(&mut app, &format!("document.getElementById('t').removeAttribute('frame');document.getElementById('t').setAttribute('side','left');if({width}!==w||document.getElementById('l').getBoundingClientRect().left>=document.getElementById('s').getBoundingClientRect().left)throw new Error('side');"));
}

#[test]
fn mathml_page_scripts_change_fences_without_new_elements() {
    let mut app = open_file("fences", "<math id=m><mfenced id=f open='' close=''><mspace width=20px /><mspace width=30px /></mfenced></math>");
    eval(&mut app, "function wide(){return document.getElementById('m').getBoundingClientRect().width;}var f=document.getElementById('f'),html=f.outerHTML,comma=wide();if(!(comma>50))throw new Error('comma '+comma);f.setAttribute('separators','');");
    eval(&mut app, "if(wide()!==50)throw new Error('none '+wide());f.removeAttribute('open');f.removeAttribute('close');");
    eval(&mut app, "if(!(wide()>50))throw new Error('fences '+wide());var s=document.createElementNS(f.namespaceURI,'mspace');s.setAttribute('width','40px');f.setAttribute('open','');f.setAttribute('close','');f.appendChild(s);");
    eval(&mut app, "if(wide()!==90)throw new Error('child '+wide());if(f.childNodes.length!==3||f.children.length!==3)throw new Error('elements');f.removeChild(s);f.removeAttribute('separators');");
    eval(&mut app, "if(wide()!==comma||f.outerHTML.length!==html.length)throw new Error('back '+f.outerHTML);");
}

#[test]
fn mathml_page_older_markup_works_in_xml_documents() {
    let path = std::env::temp_dir().join(format!("chezcat-mathml-older-{}.xhtml", std::process::id()));
    std::fs::write(&path, "<html xmlns='http://www.w3.org/1999/xhtml'><head><title>t</title></head><body><m:math xmlns:m='http://www.w3.org/1998/Math/MathML' id='m'><m:mtable rowlines='solid' mathcolor='red'><m:mlabeledtr><m:mtd id='l'><m:mspace width='20px' height='20px'/></m:mtd><m:mtd><m:mspace id='s' width='40px' height='20px'/></m:mtd></m:mlabeledtr><m:mtr><m:mtd><m:menclose notation='left'><m:mspace width='40px' height='20px'/></m:menclose></m:mtd></m:mtr></m:mtable></m:math></body></html>").unwrap();
    let mut app = App::new();
    app.resize(400, 300);
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed, "{}", app.status);
    assert!(red(&app) > 50, "{}", red(&app));
    eval(&mut app, "if(!(document.getElementById('l').getBoundingClientRect().left>document.getElementById('s').getBoundingClientRect().right))throw new Error('label');");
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

/// An empty box of 40 by 20 that stands on the baseline.
const BOX: &str = "<b class=box></b>";
const BOX_STYLE: &str = "<style>.box{display:inline-block;width:40px;height:20px}math{line-height:0}mspace{height:auto}</style>";

#[test]
fn mathml_page_html_takes_its_place_between_the_symbols() {
    let source = format!("{BOX_STYLE}<p style='text-align:right'><math id=m><mspace id=a width=30px height=50px /><mtext id=t style='margin:0 5px'>{BOX}</mtext>\
        <mfrac id=f><mtext id=u>{BOX}</mtext><mspace width=100px height=10px /></mfrac><mspace id=e width=10px /></math></p>");
    let mut app = open_file("html-place", &source);
    eval(&mut app, "function r(e){return e.getBoundingClientRect()}
var ids=['m','a','t','u','f','e'],b=document.getElementsByTagName('b'),q={};ids.forEach(function(i){q[i]=r(document.getElementById(i))});
var one=r(b[0]),two=r(b[1]);
var got=[q.t.left-q.a.right,q.t.width,q.t.height,q.t.bottom-q.a.bottom,one.left-q.t.left,one.top-q.t.top,one.width,one.height,q.f.left-q.t.right,q.f.right-q.e.left,(two.left-q.f.left)-(q.f.right-two.right),two.top-q.u.top,q.e.right-q.m.right].join();
if(got!=='5,40,20,0,0,0,40,20,5,0,0,0,0')throw new Error(got);");
}

#[test]
fn mathml_page_html_lines_grow_the_brackets_around_them() {
    let lines = |count: usize| format!("<math id=m><mo id=o stretchy=true>A</mo><mtext id=t>{}</mtext></math>", vec![BOX; count].join("<br>"));
    let height = |source: &str, id: &str| {
        let app = open(".box{display:inline-block;width:40px;height:20px}math{line-height:0}", source);
        let rect = app.page.border_rects[node(&app, id)].unwrap();
        (rect.width, rect.height)
    };
    assert_eq!(height(&lines(3), "t"), (40, 60));
    assert_eq!(height(&lines(1), "t"), (40, 20));
    let (tall, short) = (height(&lines(3), "o"), height(&lines(1), "o"));
    assert!(tall.1 > short.1, "{tall:?} {short:?}");
}

#[test]
fn mathml_page_html_in_a_formula_works_like_on_the_page() {
    let source = "<math id=m><mtext><a id=a href='#x'>AAA</a></mtext><mo>+</mo><mtext><input id=i style='width:60px;height:20px'></mtext>\
        <mtext><img id=p width=30 height=20 src='data:image/svg+xml,<svg xmlns=\"http://www.w3.org/2000/svg\"/>'></mtext><mtext><math id=n><mspace id=s width=20px height=20px /></math></mtext></math>";
    let app = open_file("html-use", source);
    let rects: Vec<_> = ["a", "i", "p", "s"].iter().map(|id| app.page.border_rects[node(&app, id)].unwrap()).collect();
    let middle = |index: usize| (rects[index].x + rects[index].width / 2, rects[index].y + rects[index].height / 2);
    let ((ax, ay), (ix, iy), (px, py), (sx, sy)) = (middle(0), middle(1), middle(2), middle(3));
    assert_eq!(app.page.link_node_at(ax, ay), Some(node(&app, "a")));
    assert_eq!(app.page.control_at(ix, iy), Some(node(&app, "i")));
    assert_eq!(app.page.element_node_at(px, py), Some(node(&app, "p")));
    assert_eq!(app.page.element_node_at(sx, sy), Some(node(&app, "s")));
    assert!(rects.windows(2).all(|pair| pair[0].x + pair[0].width <= pair[1].x), "{rects:?}");
}

#[test]
fn mathml_page_html_keeps_the_text_order_and_lies_on_the_background() {
    let app = open("b{color:#0000ff}", "o<math id=m><mstyle mathbackground='#ff0000'><mn>1</mn><mtext>V<b>o</b></mtext><mn>1</mn></mstyle></math>o");
    let text: String = app.page.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(text, "o1Vo1o");
    assert!(app.page.runs.iter().all(|run| !run.separator_before.contains('\n')));
    assert!(app.page.runs.windows(2).all(|pair| pair[0].x + pair[0].width() <= pair[1].x), "{:?}", app.page.runs);
    // The picture lies above the plain symbols and below the other content.
    let order: Vec<Option<usize>> = app.page.items.iter().filter_map(|item| match item {
        layout::PaintItem::Text(run) => Some(Some(*run)), layout::PaintItem::Image { .. } => Some(None), _ => None }).collect();
    assert_eq!(order, [Some(0), Some(1), Some(4), None, Some(2), Some(3), Some(5)]);
    assert!(area(&app, 0x0000ff).is_some(), "the bold letter shows on the background");
}

#[test]
fn mathml_page_html_sizes_containers_that_fit_their_content() {
    let formula = format!("<math><mspace width=30px height=10px /><mtext>{BOX}</mtext></math>");
    for style in ["display:inline-block", "display:inline-flex", "display:inline-flex;flex-flow:column wrap;height:50px", "position:absolute"] {
        let app = open_file("html-fit", &format!("{BOX_STYLE}<div id=w style='{style}'>{formula}</div>"));
        assert_eq!(app.page.border_rects[node(&app, "w")].unwrap().width, 70, "{style}");
        let first = app.page.border_rects[app.document.nodes.iter().position(|node| matches!(&node.kind, crate::html::NodeKind::Element { tag, .. } if tag == "b")).unwrap()].unwrap();
        assert_eq!((first.width, first.height), (40, 20), "{style}");
    }
    let app = open_file("html-grid", &format!("{BOX_STYLE}<div style='display:grid;grid-template-columns:max-content 1fr'><div id=w>{formula}</div><i>A</i></div>"));
    assert_eq!(app.page.border_rects[node(&app, "w")].unwrap().width, 70);
}

#[test]
fn mathml_page_scripts_change_html_in_a_formula() {
    let mut app = open_file("html-change", &format!("{BOX_STYLE}<math id=m><mtext id=t>{BOX}</mtext><mspace id=e width=10px height=10px /></math>"));
    let left = |app: &App| app.page.border_rects[node(app, "e")].unwrap().x - app.page.border_rects[node(app, "t")].unwrap().x;
    assert_eq!(left(&app), 40);
    eval(&mut app, "document.getElementsByTagName('b')[0].style.width='90px'");
    app.reflow_preserving_drag();
    assert_eq!(left(&app), 90);
    // An element of the page as a direct part of a row.
    eval(&mut app, "var s=document.createElement('span');s.style.display='inline-block';s.style.width='25px';s.style.height='5px';document.getElementById('m').insertBefore(s,document.getElementById('e'))");
    app.reflow_preserving_drag();
    assert_eq!(left(&app), 115);
}

#[test]
fn mathml_page_deeply_nested_formulas_and_html_end() {
    let source = format!("{BOX_STYLE}{}{BOX}{}", "<math><mtext>".repeat(60), "</mtext></math>".repeat(60));
    let started = std::time::Instant::now();
    let app = open("", &source);
    assert!(!app.page.items.is_empty());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// The border boxes of elements relative to the formula.
fn boxes<const N: usize>(app: &App, ids: [&str; N]) -> [[i32; 4]; N] {
    let origin = app.page.border_rects[node(app, "m")].unwrap();
    ids.map(|id| {
        let rect = app.page.border_rects[node(app, id)].unwrap_or_else(|| panic!("no box of {id}"));
        [rect.x - origin.x, rect.y - origin.y, rect.width, rect.height]
    })
}

#[test]
fn mathml_page_parts_follow_other_display_values() {
    let parts = "<mspace id=a width=30px height=10px /><mspace id=b width=50px height=20px />";
    let source = |style: &str| format!("<style>mspace{{height:auto}}math{{line-height:0}}</style><math id=m><mspace width=7px height=40px /><mrow id=r style='{style}'>{parts}</mrow><mspace id=e width=5px height=5px /></math>");
    // Parts of a block are formulas of their own, below each other and centered.
    let app = open_file("block", &source("display:block"));
    let [r, a, b, e] = boxes(&app, ["r", "a", "b", "e"]);
    assert_eq!((r[0], r[2], r[3]), (7, 50, 30));
    assert_eq!((a[0] - r[0], a[1] - r[1]), (10, 0));
    assert_eq!((b[0] - r[0], b[1] - r[1]), (0, 10));
    assert_eq!(e[0], 57);
    let app = open_file("flex", &source("display:flex;gap:4px;align-items:flex-start"));
    let [r, a, b, e] = boxes(&app, ["r", "a", "b", "e"]);
    assert_eq!((r[2], r[3], a[0] - r[0], b[0] - r[0], b[1] - a[1], e[0]), (84, 20, 0, 34, 0, 91));
    // The usual value changes nothing.
    let app = open_file("math", &source("display:block math"));
    let [a, b, e] = boxes(&app, ["a", "b", "e"]);
    assert_eq!((a[0], b[0], e[0], a[1] + a[3]), (7, 37, 87, b[1] + b[3]));
}

#[test]
fn mathml_page_positioned_parts_leave_the_row() {
    let label = |style: &str| format!("<style>mspace{{height:auto}}</style><math id=m><mspace width=20px height=40px /><mrow id=r style='position:relative;padding:0 6px 0 4px'><mspace id=a width=60px height=40px />\
        <mspace id=p width=8px height=9px style='position:absolute;background:#ff0000;{style}' /></mrow><mspace id=e width=5px height=5px /></math>");
    for (style, place) in [("right:0;top:0", [82, 0]), ("left:1px;bottom:2px", [21, 29]), ("", [24, 0])] {
        let app = open_file("placed", &label(style));
        let [r, p, e] = boxes(&app, ["r", "p", "e"]);
        assert_eq!((r, e[0]), ([20, 0, 70, 40], 90), "{style}");
        assert_eq!(p, [place[0], place[1], 8, 9], "{style}");
        let at = app.page.border_rects[node(&app, "p")].unwrap();
        assert_eq!(app.page.element_node_at(at.x + 4, at.y + 4), Some(node(&app, "p")), "{style}");
    }
    // Alone, and with content of the page.
    let app = open_file("alone", "<div style='position:relative;width:200px;height:100px'><math id=m><mtext id=p style='position:absolute;right:10px;bottom:0'><b style='display:inline-block;width:30px;height:20px'></b></mtext></math></div>");
    let rect = app.page.border_rects[node(&app, "p")].unwrap();
    assert_eq!((rect.x, rect.width, rect.y + rect.height), (160, 30, 100));
}

#[test]
fn mathml_page_parts_outside_of_a_formula_are_drawn() {
    let mut app = open_file("outside", "<div id=host></div>");
    eval(&mut app, "var ns='http://www.w3.org/1998/Math/MathML',f=document.createElementNS(ns,'mfrac');f.setAttribute('id','m');
for(var i=0;i<2;i++){var s=document.createElementNS(ns,'mspace');s.setAttribute('width',i?'30px':'20px');s.setAttribute('id',i?'b':'a');f.appendChild(s)}
document.getElementById('host').appendChild(f);");
    app.reflow_preserving_drag();
    let [a, b] = boxes(&app, ["a", "b"]);
    assert_eq!((b[0] - a[0], a[2], b[2]), (-5, 20, 30));
    assert!(b[1] >= a[1] + a[3]);
}

#[test]
fn mathml_page_formulas_in_formulas_show_their_pictures() {
    let bar = "<mspace width=30px height=20px style='background:#0000ff' />";
    for inner in [format!("<mtext>A<math>{bar}</math></mtext>"), format!("<mrow style='display:block'><mrow>{bar}</mrow></mrow>"), format!("<mrow style='position:absolute;left:50px;top:40px'>{bar}</mrow>")] {
        let app = open("", &format!("<math id=m><mspace width=10px height=10px />{inner}</math>"));
        let shown = area(&app, 0x0000ff).unwrap_or_else(|| panic!("nothing shows: {inner}"));
        assert_eq!((shown[2] - shown[0] + 1, shown[3] - shown[1] + 1), (30, 20), "{inner}");
    }
}

/// A page with a font in which x is 34 wide and its italic form 30.
fn open_letters(style: &str, body: &str, mapped: &[(u32, u32)]) -> App {
    let mut app = App::new();
    app.resize(600, 300);
    app.fonts = Book::empty();
    app.fonts.add("Plain".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_mapping(mapped)).unwrap())).unwrap();
    app.document = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:50px Plain}}{style}</style>{body}"));
    app.reflow();
    app
}

/// The words of a formula show other letters where the page asks for it, and
/// are found and copied with their own.
#[test]
fn words_of_formulas_show_the_letters_that_the_page_asks_for() {
    let mapped = [(0x49, 3), (0x53, 4), (0x61, 5), (0x69, 1), (0x76, 6), (0xdf, 2)];
    let drawn = |style: &str, body: &str| open_letters(style, &format!("<p><math style='font-family:Plain'>{body}</math></p>"), &mapped).draw().pixels;
    let upper = "p{text-transform:uppercase}";
    for (own, shown) in [("<mtext>a\u{df}v</mtext>", "<mtext>ASSV</mtext>"), ("<mrow><mn>a</mn><mo>v</mo><mi>ia</mi></mrow>", "<mrow><mn>A</mn><mo>V</mo><mi>ia</mi></mrow>"), ("<mtext lang=lt>i\u{307}a</mtext>", "<mtext>IA</mtext>")] {
        assert!(drawn(upper, own) == drawn("", shown), "{own}");
        assert!(drawn(upper, own) != drawn("", own), "{own}");
    }
    let mut app = open_letters(upper, "<p><math style='font-family:Plain'><mtext>a\u{df}v</mtext></math></p>", &mapped);
    let plain = open_letters("", "<p><math style='font-family:Plain'><mtext>ASSV</mtext></math></p>", &mapped);
    let run = |app: &App| app.page.runs.iter().position(|run| !run.text.is_empty()).unwrap();
    let (own, shown) = (&app.page.runs[run(&app)], &plain.page.runs[run(&plain)]);
    assert_eq!((own.text.as_str(), shown.text.as_str(), own.x, own.width()), ("a\u{df}v", "ASSV", shown.x, shown.width()));
    for (at, place) in [(0, 0), (1, 1), (2, 3), (3, 4)] { assert_eq!(own.character_x(at), shown.character_x(place), "{at}"); }
    app.search("\u{df}v");
    assert_eq!(app.matches.len(), 1);
    app.selection = app.matches.first().copied();
    assert_eq!(app.selected_text(), "\u{df}v");
}

#[test]
fn math_auto_changes_page_text_of_one_letter() {
    let italic = [(0x78, 2), (0x1d465, 4)];
    let width = |app: &App, id: &str| {
        let text = app.document.nodes[node(app, id)].children[0];
        app.page.runs.iter().filter(|run| run.node == text).map(|run| (run.text.clone(), run.width())).collect::<Vec<_>>()
    };
    let body = "<p><i id=one>x</i> <i id=two>xx</i> <i id=off>x</i> <i id=other>1</i> <i id=outer><b id=part>x</b>x</i></p><p id=plain>x</p>";
    let app = open_letters("i,b{font-style:normal;font-weight:400}p{text-transform:math-auto}#off,#plain{text-transform:none}", body, &italic);
    let plain = width(&app, "plain")[0].1;
    let one = width(&app, "one");
    assert_eq!(one[0].0, "x", "the text keeps its letter");
    assert_ne!(one[0].1, plain);
    assert_eq!(width(&app, "part"), one, "each text counts for itself");
    assert_eq!(width(&app, "off"), width(&app, "plain"));
    assert_eq!(width(&app, "two"), [("xx".to_string(), 2 * plain)]);
    assert_eq!(width(&app, "other")[0].0, "1");
    // Search and copy read the original letters.
    let mut app = open_letters("p{text-transform:math-auto}", "<p>x</p>", &italic);
    app.search("x");
    assert_eq!(app.matches.len(), 1);
    app.selection = app.matches.first().copied();
    assert_eq!(app.selected_text(), "x");
    app.search("\u{1d465}");
    assert!(app.matches.is_empty());
    // Boxes that fit their text use the width of the shown letter.
    let app = open_letters("div{display:inline-block;text-transform:math-auto}", "<div id=w>x</div>", &italic);
    assert_eq!(app.page.border_rects[node(&app, "w")].unwrap().width, one[0].1);
    // Without an italic letter in any font the original stays, not slanted.
    let app = open_letters("p{text-transform:math-auto}", "<p id=one>x</p>", &italic[..1]);
    assert_eq!(width(&app, "one"), [("x".to_string(), plain)]);
    for body in ["<p class=a>x</p>", "<math style='font-family:Plain'><mi class=a>x</mi></math>"] {
        let drawn = |value: &str| open_letters(&format!(".a{{text-transform:{value}}}"), body, &italic[..1]).draw().pixels;
        assert!(drawn("math-auto") == drawn("none"), "{body}");
        let drawn = |value: &str| open_letters(&format!(".a{{text-transform:{value}}}"), body, &italic).draw().pixels;
        assert!(drawn("math-auto") != drawn("none"), "{body}");
    }
}

#[test]
fn page_text_can_use_the_math_font() {
    let book = Book::system();
    let Some(math) = book.math() else { return };
    let spec = |family: &str| crate::text::FontSpec::new(&book, &[family.into()], 400, false, 100.0).unwrap();
    assert!(std::sync::Arc::ptr_eq(&book.select(&["math".into()], 400, false).unwrap(), &math));
    // Letters of mathematics show in other text as well.
    assert!(book.select(&["serif".into()], 400, false).is_some_and(|face| !std::sync::Arc::ptr_eq(&face, &math)));
    assert!(book.resolve(&["serif".into()], 400, false, '\u{1d465}').is_some_and(|face| face.supports('\u{1d465}')));
    let (ascent, descent) = spec("math").metrics();
    assert!((90..180).contains(&(ascent + descent)), "the height of text, not of the tallest glyph: {ascent} {descent}");
}

#[test]
fn mathml_page_relative_parts_move_by_their_offsets() {
    let square = |id: &str, style: &str| format!("<mspace id={id} width=20px height=20px style='background:#ff0000;{style}' />");
    let page = |parts: &str| open("p{margin:60px 0 0 60px}", &format!("<p><math id=m><mrow id=r>{parts}</mrow></math><span style='display:inline-block;width:20px;height:20px;background:#0000ff'></span></p>"));
    let still = page(&square("s", ""));
    let start = area(&still, 0xff0000).unwrap();
    let rect = |app: &App, id: &str| { let at = app.page.border_rects[node(app, id)].unwrap(); [at.x, at.y, at.width, at.height] };
    for (style, dx, dy) in [("left:7px;top:5px", 7, 5), ("right:30px;bottom:40px", -30, -40), ("left:45px;right:3px", 45, 0), ("top:30px;bottom:9px", 0, 30),
        ("left:50%", 10, 0), ("top:50%", 0, 0), ("left:1em", 50, 0), ("", 0, 0)] {
        let app = page(&square("s", &format!("position:relative;{style}")));
        let moved = area(&app, 0xff0000).unwrap_or_else(|| panic!("not drawn: {style}"));
        // The blue box is painted later and can cover the right side.
        assert_eq!([moved[0], moved[1], moved[3]], [start[0] + dx, start[1] + dy, start[3] + dy], "{style}");
        // The line and the formula stay, the box of the part goes along.
        if dx <= 0 { assert_eq!(area(&app, 0x0000ff), area(&still, 0x0000ff), "{style}"); }
        assert_eq!((rect(&app, "m"), rect(&app, "r")), (rect(&still, "m"), rect(&still, "r")), "{style}");
        let ([x, y, w, h], [a, b, ..]) = (rect(&app, "s"), rect(&still, "s"));
        assert_eq!([x, y, w, h], [a + dx, b + dy, 20, 20], "{style}");
        assert_eq!(app.page.element_node_at(x + 2, y + 2), Some(node(&app, "s")), "{style}");
        // Space between the moved part and the formula belongs to neither.
        if dy < -20 { assert_ne!(app.page.element_node_at(x + 25, y + 2), Some(node(&app, "m")), "{style}"); }
    }
    // A height by a rule makes vertical percentages definite.
    let app = page(&format!("<mrow style='height:40px'>{}</mrow>", square("s", "position:relative;top:50%")));
    let flat = page(&format!("<mrow style='height:40px'>{}</mrow>", square("s", "")));
    assert_eq!(area(&app, 0xff0000).unwrap()[1], area(&flat, 0xff0000).unwrap()[1] + 20);
}

#[test]
fn mathml_page_relative_parts_take_their_content_along() {
    let green = "<span style='display:inline-block;width:10px;height:10px;background:#00ff00'></span>";
    let body = |outer: &str, inner: &str, row: &str| format!("<p><math><mrow style='position:relative;{outer}'>{SQUARE}<mtext style='position:relative;{inner}'>{green}</mtext></mrow>\
        <mtable><mtr style='position:relative;{row}'><mtd><mspace width=10px height=10px style='background:#0000ff' /></mtd></mtr><mtr><mtd><mspace width=10px height=10px style='background:#ff00ff' /></mtd></mtr></mtable></math></p>");
    let draw = |outer: &str, inner: &str, row: &str| {
        let app = open("p{margin:60px 0 0 60px}", &body(outer, inner, row));
        [0xff0000, 0x00ff00, 0x0000ff, 0xff00ff].map(|color| area(&app, color).unwrap()[..2].to_vec())
    };
    let still = draw("", "", "");
    let moved = draw("top:-30px;left:4px", "left:6px", "left:-9px");
    let by = |index: usize, dx: i32, dy: i32| assert_eq!(moved[index], [still[index][0] + dx, still[index][1] + dy], "{index}");
    by(0, 4, -30);
    by(1, 10, -30);
    by(2, -9, 0);
    by(3, 0, 0);
    // A part that is moved out of sight costs no picture.
    let app = open("", &format!("<math id=m><mrow style='position:relative;left:-99999px;top:-99999px'>{SQUARE}</mrow><mspace width=9px height=9px style='background:#0000ff'/></math>"));
    assert!(area(&app, 0xff0000).is_none() && area(&app, 0x0000ff).is_some());
    let over = app.page.formulas[&node(&app, "m")].over;
    assert!(over.iter().all(|room| *room <= 4_096), "{over:?}");
}

#[test]
fn mathml_page_selection_in_a_formula_follows_its_letters() {
    let app = open("", "<math><mtext>Vo</mtext><mfrac><mn>1</mn><mtext>oV</mtext></mfrac></math>");
    let places = |text: &str| {
        let run = app.page.runs.iter().find(|run| run.text == text).unwrap();
        let shape = run.shaped.as_ref().unwrap();
        ([0, 1, 2].map(|at| shape.x(at)), [16, 18, 31, 33, 50].map(|x| shape.hit(x)))
    };
    assert_eq!(places("Vo"), ([0, 34, 64], [0, 1, 1, 1, 2]));
    // The letters of a fraction in a line are smaller.
    assert_eq!(places("oV").0[1], 21);
}
