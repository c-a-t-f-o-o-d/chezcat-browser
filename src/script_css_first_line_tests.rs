//! First lines for scripts, which see the document without them.
use super::*;

#[test]
fn scripts_find_whole_elements_on_first_lines() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>p{width:100px;margin:0;font:16px/20px serif}p::first-line{font-size:32px;line-height:40px;color:red}b{position:relative}</style></head><body><p id=target>ab<b id=child> cd ef <i id=inner>gh</i></b></p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target'),b=document.getElementById('child'),i=document.getElementById('inner');
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(CSS.supports('selector(p::first-line)'),true);same(CSS.supports('selector(p:first-line)'),true);same(CSS.supports('selector(p::first-line b)'),false);
same(t.childNodes.length,2);same(t.innerHTML,'ab<b id="child"> cd ef <i id="inner">gh</i></b>');
same(getComputedStyle(t).fontSize,'16px');same(getComputedStyle(b).fontSize,'16px');
function rect(node,from,to){var range=document.createRange();range.setStart(node,from);range.setEnd(node,to);var r=range.getBoundingClientRect();return [r.left,r.top,r.width]+'';}
same(t.offsetHeight,60);same(rect(t.firstChild,1,2),'32,10,24');
var x=rect(b.firstChild,1,2);same(x,'8,49,12');same(rect(i.firstChild,0,1),'80,49,12');
same(i.offsetParent,b);
same([...b.getClientRects()].filter(function(r){return r.width>0}).map(function(r){return [r.left,r.width]}).join(' '),'8,96');
t.style.width='200px';same(rect(b.firstChild,1,2),'80,10,24');same(rect(i.firstChild,0,1),'8,49,12');
same([...b.getClientRects()].map(function(r){return [r.left,r.width]}).join(' '),'80,120 8,24');
same(b.getBoundingClientRect().left,8);same(b.getBoundingClientRect().width,192);same(b.getBoundingClientRect().height>40,true);
t.style.width='600px';same(t.offsetHeight,40);same(b.getClientRects().length,1);
t.firstChild.data='';b.firstChild.data='z';same(t.offsetHeight,40);same(rect(b.firstChild,0,1),'8,10,24');
document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}
