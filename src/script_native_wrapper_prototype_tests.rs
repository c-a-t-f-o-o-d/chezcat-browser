//! Template author wrapper prototypes retain the real native interface.
use super::*;

#[test]
fn template_author_prototype_keeps_native_brand_and_rejects_unrelated_chain() {
    let mut doc = crate::html::parse("<html><body><template id=t><span>safe</span></template></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let changed = page.console_eval(&mut doc, &mut forms, r#"
var template=document.getElementById('t'), canonical=HTMLTemplateElement.prototype;
var author=Object.create(canonical);author.customState='ready';
if(Reflect.setPrototypeOf(template,author)!==true||Object.getPrototypeOf(template)!==author||
   !(template instanceof HTMLTemplateElement)||template.customState!=='ready'||
   template.content.firstChild.localName!=='span')throw 'template wrapper chain';
if(Reflect.setPrototypeOf(template,{})!==false||Object.getPrototypeOf(template)!==author)throw 'unsafe Reflect chain';
var refused=false;try{Object.setPrototypeOf(template,{});}catch(e){refused=e instanceof TypeError;}
if(!refused||Object.getPrototypeOf(template)!==author||template.content.firstChild.textContent!=='safe')throw 'unsafe Object chain';
"#);
    assert_eq!(changed.errors, 0, "{}", page.report());
}
