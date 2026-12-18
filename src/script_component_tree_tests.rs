//! Fragment caption mutations retain actual native button and form state.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut d = crate::html::parse_loaded_document_with_scripting("<body><form id=f action='/result'><input id=neighbor name=keep value=seed><button id=button name=send value=payload><span id=inside>Seed</span></button></form>", true, &|| Ok(())).unwrap();
    let mut f = Forms::new(&d);
    let mut p = Page::new();
    let l = crate::navigation::address("https://caption-fragments.test/source", &crate::navigation::Location::home()).unwrap();
    p.set_location(&l); p.set_resource_base(&l);
    assert_eq!(p.start(&mut d, &mut f, &[]).errors, 0);
    (d, f, p)
}
fn id(d: &Document, name: &str) -> usize {
    (0..d.nodes.len()).find(|&n| d.attr(n, "id") == Some(name)).unwrap()
}
fn run(d: &mut Document, f: &mut Forms, p: &mut Page, s: &str) {
    p.runtime.execute(s, &mut Bridge { doc: d, forms: f, state: &mut p.state }).unwrap();
}
fn native(d: &Document, f: &Forms, caption: &str) {
    let b = &f.controls[&id(d, "button")];
    assert_eq!(b.caption, caption); assert_eq!(b.kind, Kind::Submit);
    assert_eq!(b.owner, Some(id(d, "f")));
    assert_eq!(b.name, "send"); assert_eq!(b.value.text(), "payload");
    assert_eq!(f.controls.len(), 2);
}

#[test]
fn component_button_fragment_append_insert_identity_observers_and_caption() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var inside=document.getElementById('inside'),frag=document.createDocumentFragment(),leaf=document.createElement('b');leaf.textContent=' tail';frag.appendChild(leaf);var watch=new MutationObserver(function(){});watch.observe(inside,{childList:true});if(inside.appendChild(frag)!==frag||frag.firstChild!==null||inside.lastChild!==leaf||leaf.parentNode!==inside||!leaf.isConnected)throw 'fragment append identity';var rs=watch.takeRecords();if(rs.length!==1||rs[0].addedNodes[0]!==leaf)throw 'fragment append observation';var prefix=document.createDocumentFragment(),text=document.createTextNode('Front ');prefix.appendChild(text);if(inside.insertBefore(prefix,inside.firstChild)!==prefix||inside.firstChild!==text||prefix.firstChild!==null)throw 'fragment insertion identity';rs=watch.takeRecords();if(rs.length!==1||rs[0].addedNodes[0]!==text||inside.textContent!=='Front Seed tail')throw 'fragment insertion observation';
"#);
    native(&d, &f, "Front Seed tail");
    assert!(!p.has_navigation_request()); assert!(p.take_dynamic_scripts().is_empty());
}

#[test]
fn component_button_fragment_parent_batches_preserve_submission() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var inside=document.getElementById('inside'),frag=document.createDocumentFragment(),leaf=document.createElement('b');leaf.textContent='New';frag.appendChild(leaf);inside.replaceChildren(frag);if(inside.firstChild!==leaf||frag.firstChild!==null)throw 'replacement identity';var before=document.createDocumentFragment();before.appendChild(document.createTextNode('Before '));inside.prepend(before);var after=document.createDocumentFragment();after.appendChild(document.createTextNode(' after'));inside.append(after);if(inside.textContent!=='Before New after'||before.firstChild!==null||after.firstChild!==null)throw 'batch identity';document.getElementById('neighbor').value='edited';
"#);
    native(&d, &f, "Before New after");
    let l = crate::navigation::address("https://caption-fragments.test/source", &crate::navigation::Location::home()).unwrap();
    let request = f.submit_request(&d, id(&d,"f"), Some(id(&d,"button")), &l, &l).unwrap();
    assert_eq!(request.location.url.unwrap().query.as_deref(), Some("keep=edited&send=payload"));
    assert!(!p.has_navigation_request());
}

#[test]
fn component_button_fragment_replace_child_existing_caption_transaction() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var inside=document.getElementById('inside'),old=inside.firstChild,frag=document.createDocumentFragment(),leaf=document.createElement('b');leaf.textContent='Replacement';frag.appendChild(leaf);if(inside.replaceChild(frag,old)!==old||inside.firstChild!==leaf||old.parentNode!==null||frag.firstChild!==null)throw 'replacement transaction';
"#);
    native(&d, &f, "Replacement");
}

#[test]
fn component_button_fragment_caption_allocation_refusal_and_retry() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, "var inside=document.getElementById('inside'),frag=document.createDocumentFragment(),leaf=document.createElement('b');leaf.textContent=' long caption requiring retained native caption storage';frag.appendChild(leaf);var watch=new MutationObserver(function(){});watch.observe(inside,{childList:true});");
    let before = format!("{:?}", d.nodes);
    let retained = p.state.retained; let commits = p.state.dom_commits;
    let limit = p.state.retained_limit; p.state.retained_limit = retained;
    assert!(p.runtime.execute("inside.appendChild(frag)", &mut Bridge { doc: &mut d, forms: &mut f, state: &mut p.state }).is_err());
    assert_eq!(format!("{:?}", d.nodes), before);
    assert_eq!((p.state.retained, p.state.dom_commits), (retained, commits));
    native(&d, &f, "Seed");
    p.state.retained_limit = limit; p.begin_job();
    run(&mut d, &mut f, &mut p, "if(frag.firstChild!==leaf||leaf.parentNode!==frag||watch.takeRecords().length)throw 'atomic refusal';inside.appendChild(frag);if(frag.firstChild!==null||inside.lastChild!==leaf||watch.takeRecords().length!==1)throw 'retry identity';");
    native(&d, &f, "Seed long caption requiring retained native caption storage");
}

#[test]
fn component_button_fragment_direct_caption_empty_donor_and_clear() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, "var button=document.getElementById('button'),empty=document.createDocumentFragment(),watch=new MutationObserver(function(){});watch.observe(button,{childList:true});if(button.appendChild(empty)!==empty||watch.takeRecords().length)throw 'empty append no mutation';var frag=document.createDocumentFragment(),leaf=document.createElement('span');leaf.textContent='Tail';frag.appendChild(leaf);button.appendChild(frag);if(button.lastChild!==leaf||frag.firstChild!==null)throw 'direct caption identity';");
    native(&d, &f, "SeedTail");
    p.begin_job();
    run(&mut d, &mut f, &mut p, "watch.takeRecords();button.replaceChildren(empty);var rs=watch.takeRecords();if(button.firstChild!==null||leaf.parentNode!==null||rs.length!==1||rs[0].removedNodes.length!==2)throw 'native caption clear';");
    native(&d, &f, "");
}

#[test]
fn component_button_fragment_control_descendant_refusal_is_atomic() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, "var inside=document.getElementById('inside'),frag=document.createDocumentFragment(),good=document.createElement('b'),bad=document.createElement('input');good.textContent='Good';frag.appendChild(good);frag.appendChild(bad);var watch=new MutationObserver(function(){});watch.observe(inside,{childList:true});");
    let before = format!("{:?}", d.nodes);
    let count = f.controls.len(); let commits = p.state.dom_commits; let retained = p.state.retained;
    assert!(p.runtime.execute("inside.appendChild(frag)", &mut Bridge { doc: &mut d, forms: &mut f, state: &mut p.state }).is_err());
    assert_eq!(format!("{:?}", d.nodes), before); assert_eq!(f.controls.len(), count);
    assert_eq!((p.state.retained, p.state.dom_commits), (retained, commits));
    assert_eq!(f.controls[&id(&d, "button")].caption, "Seed");
    p.begin_job();
    run(&mut d, &mut f, &mut p, "if(frag.childNodes.length!==2||frag.firstChild!==good||frag.lastChild!==bad||good.parentNode!==frag||bad.parentNode!==frag||watch.takeRecords().length||inside.textContent!=='Seed')throw 'no refused prefix';");
    assert!(!p.has_navigation_request()); assert!(p.take_dynamic_scripts().is_empty());
    assert!(p.take_dynamic_stylesheets().is_empty());
}
