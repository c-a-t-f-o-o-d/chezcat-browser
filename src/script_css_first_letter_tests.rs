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

#[test]
fn scripts_read_and_change_large_initials() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>body{margin:0}p{width:200px;margin:0;font:16px/20px serif}b{initial-letter:3;font-weight:400}</style></head><body><p id=target><b id=letter>A</b>bcd</p><p id=next>ef</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target'),b=document.getElementById('letter'),n=document.getElementById('next'),s=getComputedStyle(b);
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
function left(node){var range=document.createRange();range.selectNodeContents(node);return range.getBoundingClientRect().left;}
same(CSS.supports('initial-letter','3 drop'),true);same(CSS.supports('initial-letter','0'),false);same(CSS.supports('selector(p::first-letter::prefix)'),true);same(CSS.supports('selector(p::prefix)'),false);
// What is used for the letter does not change its computed values.
same(s.initialLetter,'3 3');same(s.fontSize,'16px');same(s.lineHeight,'20px');same(s.float,'none');same(s.display,'inline');same(s.initialLetterAlign,'alphabetic');
var high=b.getBoundingClientRect().height;if(high<50||high>60)throw 'height '+high;
if(left(t.lastChild)<30)throw 'the line is not beside it';
if(left(n.firstChild)<30)throw 'the next block is not beside it';
t.insertBefore(document.createTextNode('x'),b);if(b.getBoundingClientRect().height>25)throw 'not at the beginning';
t.removeChild(t.firstChild);same(b.getBoundingClientRect().height,high);
b.style.initialLetter='2 raise';same(s.initialLetter,'2 1');same(b.style.initialLetter,'2 raise');if(b.getBoundingClientRect().height>=high)throw 'not smaller';
b.style.initialLetter='normal';if(b.getBoundingClientRect().height>25)throw 'still large';
b.style.initialLetter='';b.firstChild.data='';if(left(t.lastChild)!==0)throw 'an empty letter takes room';
same(t.textContent,'bcd');document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}
