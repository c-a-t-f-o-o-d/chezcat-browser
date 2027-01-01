//! First letters for scripts, which see the document without them.
use super::*;

#[test]
fn scripts_find_the_document_without_first_letters() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>p{width:200px;margin:0;font:16px/20px serif}p::first-letter{float:left;font-size:32px;line-height:40px;color:red}</style></head><body><p id=target>Abcd <b id=child>ef</b></p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target');
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(CSS.supports('selector(p::first-letter)'),true);same(CSS.supports('selector(:first-letter)'),true);same(CSS.supports('selector(p::first-letter b)'),false);
same(t.childNodes.length,2);same(t.firstChild.data,'Abcd ');same(t.innerHTML,'Abcd <b id="child">ef</b>');same(document.querySelectorAll('*').length,document.getElementsByTagName('*').length);
same(getComputedStyle(t).float,'none');same(getComputedStyle(t).fontSize,'16px');
function rect(from,to){var range=document.createRange();range.setStart(t.firstChild,from);range.setEnd(t.firstChild,to);var r=range.getBoundingClientRect();return [r.left,r.width]+'';}
same(rect(0,1),'8,24');same(rect(1,2),'32,12');same(rect(3,4),'56,12');
t.firstChild.data='xy';same(rect(0,1),'8,24');same(rect(1,2),'32,12');
t.firstChild.data='';same(t.offsetHeight,20);same(t.innerHTML,'<b id="child">ef</b>');
t.firstChild.data='. ';t.style.overflow='hidden';same(rect(0,1),'8,12');
document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}
