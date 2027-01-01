//! Annotated texts for scripts, which see the document without added boxes.
use super::*;

#[test]
fn scripts_read_and_change_annotated_texts() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>p{margin:0;font:16px/20px serif;width:400px}</style></head><body><p id=target>一<ruby id=ruby>漢<rt id=rt>かんかん</rt></ruby>二</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target'),ruby=document.getElementById('ruby'),rt=document.getElementById('rt');
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(CSS.supports('display','ruby'),true);same(CSS.supports('display: block ruby'),true);same(CSS.supports('ruby-position','over under'),false);
same(CSS.supports('visibility','collapse'),true);same(CSS.supports('text-justify','ruby'),true);
var style=getComputedStyle(rt);
same(style.display,'ruby-text');same(getComputedStyle(ruby).display,'ruby');same(style.fontSize,'8px');same(style.textJustify,'ruby');same(style.unicodeBidi,'isolate');same(style.whiteSpace,'nowrap');
same(style.rubyPosition,'alternate');same(style.rubyAlign,'space-around');same(style.rubyMerge,'separate');same(style.rubyOverhang,'auto');
ruby.style.rubyPosition='under alternate';same(style.rubyPosition,'alternate under');
ruby.style.rubyPosition='under over';same(style.rubyPosition,'alternate under');ruby.style.rubyPosition='';
same(t.childNodes.length,3);same(ruby.innerHTML,'漢<rt id="rt">かんかん</rt>');same(t.textContent,'一漢かんかん二');
function rect(node){var r=node.getBoundingClientRect();return [r.left,r.width,r.height]+'';}
function letters(node,from,to){var range=document.createRange();range.setStart(node,from);range.setEnd(node,to);var r=range.getBoundingClientRect();return [r.left,r.width]+'';}
same(rect(rt),'20,24,9');same(letters(ruby.firstChild,0,1),'26,12');same(letters(rt.firstChild,1,3),'26,12');same(letters(t.lastChild,0,1),'44,12');same(t.offsetHeight,27);
same(rt.getBoundingClientRect().bottom<=ruby.getBoundingClientRect().top+1,true);
rt.style.rubyPosition='under';same(t.offsetHeight,27);ruby.style.rubyPosition='under';same(rt.getBoundingClientRect().top>=ruby.getBoundingClientRect().bottom-1,true);
rt.style.visibility='collapse';same(t.offsetHeight,20);same(letters(t.lastChild,0,1),'32,12');rt.style.visibility='';
rt.textContent='漢';same(t.offsetHeight,20);rt.textContent='か';same(rect(rt),'20,12,9');
rt.remove();same(t.offsetHeight,20);same(letters(ruby.firstChild,0,1),'20,12');
ruby.style.display='block ruby';same(getComputedStyle(ruby).display,'block ruby');
document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}
