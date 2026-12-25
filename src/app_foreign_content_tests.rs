//! A real page whose SVG, MathML and nested HTML come from the HTML parser.
use super::*;

struct Fixture(PathBuf);
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

fn open(name: &str, source: &str) -> (App, Fixture) {
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-foreign-content-{name}-{}.html", std::process::id())));
    std::fs::write(&file.0, source).unwrap();
    let mut app = App::new();
    app.resize(480, 320);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    (app, file)
}

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap()
}

#[test]
fn foreign_content_actual_app_text_link_and_nested_control() {
    let (mut app, _file) = open("flow", r##"<!doctype html><html><head><title>Start</title><style>body{margin:0;background:white}#art{position:absolute;left:10px;top:10px}#go{position:absolute;left:260px;top:10px;display:block;width:100px;height:30px;background:#2040e0}#field{position:absolute;left:10px;top:120px;width:140px;height:30px}#run{position:absolute;left:10px;top:170px;width:140px;height:30px}#out{position:absolute;left:200px;top:170px;width:200px;height:30px}</style></head><body>
<svg id=art width=40 height=40 viewbox="0 0 40 40"><title>Red <b>square</b></title><rect width=40 height=40 fill="#ff0000"/></svg>
<p id=sum style="position:absolute;left:10px;top:70px;margin:0">Total <math><mi>x</mi><mo>=</mo><mn>5</mn></math> done</p>
<input id=field value=seed><button id=run type=button>Run</button><div id=out></div><a id=go href=#end>Continue</a><div id=end></div>
<script>var sum=document.getElementById('sum');document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'trusted';
var mi=sum.querySelector('mi');if(mi.namespaceURI!=='http://www.w3.org/1998/Math/MathML'||document.getElementById('art').querySelector('b').namespaceURI!=='http://www.w3.org/1999/xhtml')throw 'namespaces';
var copy=document.cloneNode(true);if(copy.querySelector('mn').textContent!=='5')throw 'copy';document.getElementById('out').textContent=copy.querySelector('math').textContent;document.title='Active';};document.title='Ready';</script></body></html>"##);
    assert_eq!(app.document.title, "Ready", "{}", app.scripting.as_ref().unwrap().report());
    let (field, run, go, out) = (id(&app, "field"), id(&app, "run"), id(&app, "go"), id(&app, "out"));
    let text = |app: &App, node: usize| {
        let rect = app.page.border_rects[node].unwrap();
        app.page.runs.iter().filter(|run| run.x >= rect.x && run.x < rect.x + rect.width && run.y >= rect.y && run.y < rect.y + rect.height)
            .map(|run| run.text.as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join("")
    };
    assert_eq!(text(&app, id(&app, "sum")), "Totalx=5done");
    let top = app.content_top();
    let canvas = app.draw();
    assert_eq!(canvas.pixels[(top + 30) as usize * canvas.width + 30] & 0xffffff, 0xff0000, "shape with a nested title is painted");
    let click = |app: &mut App, node| {
        let rect = app.page.controls.iter().find(|rect| rect.node == node).unwrap();
        let (x, y) = (rect.x + 10, app.content_top() + rect.y + 10 - app.scroll);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
    };
    click(&mut app, field);
    app.paste("edited");
    let edited = app.forms.controls[&field].value.text();
    click(&mut app, run);
    assert_eq!(app.document.title, "Active", "{}", app.scripting.as_ref().unwrap().report());
    assert_eq!(text(&app, out), "x=5");
    assert_eq!(app.forms.controls[&field].value.text(), edited);
    assert_eq!(app.page.link_node_at(280, 20), Some(go));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

/// Scripts change a formula and a drawing. Pixels, boxes and hits follow.
#[test]
fn foreign_content_actual_app_edits_reach_the_screen() {
    let (mut app, _file) = open("edits", r##"<!doctype html><html><head><title>Start</title><style>body{margin:0;background:white}#run{position:absolute;left:200px;top:20px}
math,svg{position:absolute;left:20px}math{top:20px}svg{top:80px}mspace{background:#ff0000}.on{background:#0000ff}</style></head><body>
<math id=sum><mrow id=row><mspace id=one width=20px height=20px /></mrow></math>
<svg id=art width=100 height=40><foreignObject width=100 height=40><math id=inner style="display:block math"><mspace id=two width=20px height=20px /></math></foreignObject></svg>
<button id=run type=button>Run</button>
<script>document.getElementById('run').onclick=function(){
for(var place of ['row','inner']){var more=document.createElementNS('http://www.w3.org/1998/Math/MathML','mspace');more.setAttribute('width','30px');more.setAttribute('height','20px');
more.setAttribute('id',place+'-new');more.setAttribute('class','on');document.getElementById(place).appendChild(more);}
document.getElementById('one').setAttribute('width','40px');
var html=document.createElement('mspace');html.id='same-name';document.getElementById('row').appendChild(html);document.title='Done';};document.title='Ready';</script></body></html>"##);
    assert_eq!(app.document.title, "Ready", "{}", app.scripting.as_ref().unwrap().report());
    let rect = |app: &App, name: &str| { let rect = app.page.border_rects[id(app, name)].unwrap_or_else(|| panic!("{name}")); [rect.x, rect.y, rect.width, rect.height] };
    let color = |app: &App, [x, y, ..]: [i32; 4]| { let canvas = app.draw(); canvas.pixels[(y + 5 + app.content_top()) as usize * canvas.width + x as usize + 5] & 0xffffff };
    let two = rect(&app, "two");
    assert_eq!((rect(&app, "one")[2], color(&app, rect(&app, "one")), color(&app, two)), (20, 0xff0000, 0xff0000));
    let button = app.page.controls.iter().find(|control| control.node == id(&app, "run")).map(|control| (control.x + 5, control.y + 5)).unwrap();
    app.pointer_down(button.0, button.1 + app.content_top(), false);
    app.pointer_up(button.0, button.1 + app.content_top());
    assert_eq!(app.document.title, "Done", "{}", app.scripting.as_ref().unwrap().report());
    let one = rect(&app, "one");
    assert_eq!((one[2], color(&app, one)), (40, 0xff0000));
    for name in ["row-new", "inner-new"] {
        let place = rect(&app, name);
        assert_eq!((place[2], place[3], color(&app, place)), (30, 20, 0x0000ff), "{name}");
        assert_eq!(app.page.element_node_at(place[0] + 5, place[1] + 5), Some(id(&app, name)), "{name}");
    }
    // An HTML element of the same name is no part of the formula.
    assert_eq!(app.document.nodes[id(&app, "same-name")].namespace, crate::html::Namespace::Html);
    assert_eq!(rect(&app, "sum")[2], 70);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

#[test]
fn foreign_content_actual_app_resources_follow_the_namespace() {
    let (app, _file) = open("resources", r##"<!doctype html><html><head><title>Start</title><style>#a,#b{width:10px}</style></head><body>
<math><script>document.title='math script ran';window.bad=1;</script><style>#a{width:77px}</style><base href="https://wrong.test/"></base><link rel=stylesheet href="missing.css"></link></math>
<svg><base href="https://wrong.test/"></base><script src="missing.js">window.svg=1&lt;2;</script><script href="external.js">window.external=1;</script><style>#b{width:33px}</style><foreignObject><script>window.html='x&lt;y';</script></foreignObject></svg>
<div id=a></div><div id=b></div><script>document.title=[typeof window.bad,typeof window.external,window.svg,window.html,document.baseURI===document.URL].join(' ');</script></body></html>"##);
    assert_eq!(app.document.title, "undefined undefined true x&lt;y true", "{}", app.scripting.as_ref().unwrap().report());
    assert_eq!(app.page.border_rects[id(&app, "a")].unwrap().width, 10);
    assert_eq!(app.page.border_rects[id(&app, "b")].unwrap().width, 33);
}
