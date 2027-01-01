//! `hanging-punctuation` for scripts.
use super::*;

#[test]
fn hanging_punctuation_is_read_and_written() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>pre{color:red}</style></head><body><div id=target><pre id=pre>a</pre><b id=child>a</b></div></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"
var t=document.getElementById('target'),s=t.style,computed=function(id){return getComputedStyle(document.getElementById(id)).hangingPunctuation;};
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(computed('target'),'none');
for(var row of [['first','first'],['LAST','last'],['last first','first last'],['last  allow-end first','first allow-end last'],['force-end','force-end'],['last force-end','force-end last'],['none','none']]){
  s.hangingPunctuation=row[0];same(computed('target'),row[1]);same(computed('child'),row[1]);same(computed('pre'),'none');
}
s.hangingPunctuation='first';
for(var bad of ['first first','none last','force-end allow-end','end','first,last','1px']){s.hangingPunctuation=bad;same(s.hangingPunctuation,'first');same(CSS.supports('hanging-punctuation',bad),false);}
same(CSS.supports('hanging-punctuation','last allow-end'),true);
s.setProperty('hanging-punctuation','last','important');same(s.getPropertyPriority('hanging-punctuation'),'important');same(getComputedStyle(t).getPropertyValue('hanging-punctuation'),'last');
s.removeProperty('hanging-punctuation');same(computed('target'),'none');
s.cssText='--edge:first force-end;hanging-punctuation:var(--edge)';same(computed('child'),'first force-end');
document.getElementById('child').style.hangingPunctuation='initial';same(computed('child'),'none');
document.getElementById('pre').style.hangingPunctuation='inherit';same(computed('pre'),'first force-end');
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
}
