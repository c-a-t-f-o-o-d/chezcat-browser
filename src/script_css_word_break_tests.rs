//! Scripts read and set `word-break` and `line-break`.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><style>#parent{word-break:keep-all;line-break:strict;--word:BREAK-ALL}#target{word-break:var(--word);line-break:Loose}</style><div id=parent><div id=target style='opacity:0.5'></div><div id=other></div></div>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 360, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(source: &str) {
    let (mut doc, mut forms, mut page) = fixture();
    let start = "var t=document.getElementById('target'),s=t.style,c=getComputedStyle(t),o=getComputedStyle(document.getElementById('other'));function is(a,b){if(a!==b)throw a+' is not '+b}";
    assert_eq!(page.console_eval(&mut doc, &mut forms, &format!("{start}{source}")).errors, 0, "{}", page.report());
}

#[test]
fn computed_values_inherit_and_follow_variables() {
    run(r#"
is(c.wordBreak,'break-all');is(c.lineBreak,'loose');is(c.getPropertyValue('WORD-BREAK'),'break-all');is(c.getPropertyValue('line-break'),'loose');
is(o.wordBreak,'keep-all');is(o.lineBreak,'strict');
is(getComputedStyle(document.body).wordBreak,'normal');is(getComputedStyle(document.body).lineBreak,'auto');
document.getElementById('parent').style.setProperty('--word','manual');is(c.wordBreak,'manual');
document.getElementById('parent').style.setProperty('--word','anywhere');is(c.wordBreak,'keep-all');
for(var v of ['inherit','unset','var(--none)']){s.wordBreak=v;s.lineBreak=v;is(c.wordBreak,'keep-all');is(c.lineBreak,'strict')}
s.wordBreak=s.lineBreak='initial';is(c.wordBreak,'normal');is(c.lineBreak,'auto');
"#);
}

#[test]
fn every_value_is_read_back_and_others_are_refused() {
    run(r#"
for(var v of ['normal','break-all','keep-all','manual','auto-phrase','break-word']){s.wordBreak=v.toUpperCase();is(s.wordBreak,v);is(c.wordBreak,v)}
for(var v of ['auto','loose','normal','strict','anywhere']){s.lineBreak=v.toUpperCase();is(s.lineBreak,v);is(c.lineBreak,v)}
for(var v of ['auto','anywhere','normal normal','1px','']){if(v)s.wordBreak=v;is(s.wordBreak,'break-word')}
for(var v of ['break-all','keep-all','none']){s.setProperty('line-break',v);is(s.lineBreak,'anywhere')}
"#);
}

#[test]
fn declarations_keep_their_order_and_priority() {
    run(r#"
s.cssText='word-break:Break-All!important;word-break:normal;line-break:Anywhere;opacity:0.5';
is(s.wordBreak,'break-all');is(s.getPropertyPriority('word-break'),'important');is(s.getPropertyPriority('line-break'),'');is(s.length,3);
is(s.cssText,'word-break: break-all !important; line-break: anywhere; opacity: 0.5;');
is(s.removeProperty('word-break'),'break-all');is(s.wordBreak,'');is(s.length,2);is(s.item(0),'line-break');
"#);
}
