//! `text-transform` for scripts.
use super::*;

#[test]
fn text_transform_is_read_and_written() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>b{display:inline-block}</style></head><body><div id=target><button id=button>a</button><b id=child>stra\u{df}e</b><math><mi id=mi>x</mi><mn id=mn>1</mn></math></div></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target'),s=t.style,b=document.getElementById('child'),computed=function(id){return getComputedStyle(document.getElementById(id)).textTransform;};
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(computed('target'),'none');same(computed('mi'),'math-auto');
var wide=b.offsetWidth;
for(var row of [['capitalize','capitalize'],['UPPERCASE','uppercase'],['lowercase','lowercase'],['full-width','full-width'],['full-size-kana','full-size-kana'],['full-size-kana  full-width uppercase','uppercase full-width full-size-kana'],['full-width capitalize','capitalize full-width'],['math-auto','math-auto'],['none','none']]){
  s.textTransform=row[0];same(computed('target'),row[1]);same(computed('child'),row[1]);same(computed('button'),'none');same(computed('mi'),'math-auto');same(computed('mn'),row[1]);
}
s.textTransform='uppercase';
same(b.offsetWidth>wide,true);same(b.textContent,'stra\u00dfe');same(b.firstChild.data,'stra\u00dfe');same(t.innerHTML.indexOf('STRA'),-1);
for(var bad of ['uppercase lowercase','none full-width','full-width full-width','math-auto uppercase','upper','uppercase,full-width','1px']){s.textTransform=bad;same(s.textTransform,'uppercase');same(CSS.supports('text-transform',bad),false);}
same(CSS.supports('text-transform','full-width lowercase'),true);
s.setProperty('text-transform','capitalize','important');same(s.getPropertyPriority('text-transform'),'important');same(getComputedStyle(t).getPropertyValue('text-transform'),'capitalize');
s.removeProperty('text-transform');same(computed('target'),'none');same(b.offsetWidth,wide);
s.cssText='--case:full-width uppercase;text-transform:var(--case)';same(computed('child'),'uppercase full-width');
b.style.textTransform='initial';same(computed('child'),'none');
document.getElementById('button').style.textTransform='inherit';same(computed('button'),'uppercase full-width');
document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"));
}
