//! Native text to default/on INPUT transitions and atomic refusal witnesses.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><title>Created native INPUT</title><body><form id=f action='/result'><input id=neighbor name=neighbor value=original><div id=host></div></form><form id=g action='/other'><div id=destination></div></form><svg id=foreign><g id=foreignchild></g></svg><template id=inert></template></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let base = current();
    page.set_location(&base);
    page.set_resource_base(&base);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn current() -> crate::navigation::Location {
    crate::navigation::address("https://created-input.test/start", &crate::navigation::Location::home()).unwrap()
}

fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap()
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
    assert!(!page.has_navigation_request());
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.take_dynamic_stylesheets().is_empty());
    assert!(page.take_image_changes().2.is_empty());
}


#[test]
fn checkable_transition_live_value_attribute_alias_and_ordered_records() {
 let(mut d,mut f,mut p)=fixture();
 run(&mut d,&mut f,&mut p,r#"
 for(var kind of ['radio','checkbox']){
  var x=document.createElement('input');x.id='new-'+kind;x.setAttribute('value','old');
  var a=x.getAttributeNode('value');x.value='t\nvalue';x.checked=true;
  var watch=new MutationObserver(function(){});watch.observe(x,{attributes:true,attributeOldValue:true});
  x.setAttribute('type',kind);var records=watch.takeRecords();
  if(x.type!==kind||x.value!=='tvalue'||x.defaultValue!=='tvalue'||a.value!=='tvalue'||x.getAttributeNode('value')!==a||!x.checked)throw 'native value transfer';
  if(records.length!==2||records[0].attributeName!=='type'||records[0].oldValue!==null||records[1].attributeName!=='value'||records[1].oldValue!=='old')throw 'ordered transition records';
  x.value='new\nraw';if(x.value!=='new\nraw'||a.value!==x.value)throw 'default/on after transition';
  x.removeAttribute('value');if(x.value!=='on'||x.defaultValue!=='')throw 'default/on missing';
 }
 "#);
 for(kind,name)in[(Kind::Radio,"new-radio"),(Kind::Checkbox,"new-checkbox")]{let c=&f.controls[&id(&d,name)];assert_eq!(c.kind,kind);assert!(c.dirty_value&&c.dirty_checked&&c.checked);assert_eq!(c.owner,None);assert_eq!(c.group_root,id(&d,name));}
}

#[test]
fn checkable_transition_empty_live_keeps_content_or_missing_default() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 for(var initial of [null,'','original']){
  var x=document.createElement('input');if(initial!==null)x.setAttribute('value',initial);x.value='';
  var watch=new MutationObserver(function(){});watch.observe(x,{attributes:true,attributeOldValue:true});x.type='checkbox';
  if(x.getAttribute('value')!==initial||x.value!==(initial===null?'on':initial)||watch.takeRecords().length!==1)throw 'empty live must not copy';
 }
 "#);
}

#[test]
fn checkable_transition_clean_value_checked_defaults_and_native_neighbor() {
 let(mut d,mut f,mut p)=fixture();let before=f.controls[&id(&d,"neighbor")].value.text();
 run(&mut d,&mut f,&mut p,r#"
 var x=document.createElement('input');x.id='clean';x.setAttribute('value','clean');x.setAttribute('checked','');
 x.type='RADIO';if(x.value!=='clean'||!x.checked||x.type!=='radio')throw 'clean transition';
 x.removeAttribute('checked');if(x.checked)throw 'clean checked synchronizes';
 x.setAttribute('checked','');if(!x.checked)throw 'clean checked restore';
 "#);let c=&f.controls[&id(&d,"clean")];assert_eq!(c.kind,Kind::Radio);assert!(!c.dirty_value&&!c.dirty_checked);assert_eq!(f.controls[&id(&d,"neighbor")].value.text(),before);
}

#[test]
fn checkable_transition_all_native_type_writers_and_same_state() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 function fresh(){var x=document.createElement('input');x.type='text';x.value='preserved';return x;}
 function check(x){if(x.type!=='radio'||x.value!=='preserved'||x.getAttribute('value')!=='preserved')throw 'writer transition';}
 var x=fresh(),a=x.getAttributeNode('type');a.value='radio';check(x);
 x=fresh();x.setAttributeNS(null,'type','radio');check(x);
 x=fresh();var a=document.createAttribute('type');a.value='radio';x.setAttributeNode(a);check(x);if(x.getAttributeNode('type')!==a)throw 'type Attr identity';
 x=fresh();var a=document.createAttribute('type');a.value='radio';x.attributes.setNamedItem(a);check(x);
 var watch=new MutationObserver(function(){});watch.observe(x,{attributes:true,attributeOldValue:true});
 x.setAttribute('type','RADIO');if(watch.takeRecords().length!==1||x.value!=='preserved')throw 'same state no second copy';
 var calls=0;x=fresh();x.type={toString:function(){calls++;return 'radio';}};check(x);if(calls!==1)throw 'conversion once';
 "#);
}

#[test]
fn checkable_transition_guarded_connected_parented_and_other_types() {
 for(setup,kind)in[("document.getElementById('host').appendChild(x);","radio"),("var parent=document.createElement('div');parent.appendChild(x);","checkbox"),("","hidden"),("","file"),("","submit"),("","button")]{
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,&format!("var x=document.createElement('input');x.id='guarded';x.value='kept';{setup}var watch=new MutationObserver(function(){{}});watch.observe(x,{{attributes:true,attributeOldValue:true}});"));
  let node=id(&d,"guarded");let before=format!("{:?}",d.nodes);let native=(f.controls[&node].kind,f.controls[&node].value.text(),f.controls[&node].checked,f.controls[&node].owner);
  let outcome=p.console_eval(&mut d,&mut f,&format!("x.type='{kind}';"));assert_eq!(outcome.errors,1,"{setup}/{kind}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!((f.controls[&node].kind,f.controls[&node].value.text(),f.controls[&node].checked,f.controls[&node].owner),native);
  run(&mut d,&mut f,&mut p,"if(x.hasAttribute('type')||x.value!=='kept'||watch.takeRecords().length)throw 'unchanged guarded transition';");
 }
}

#[test]
fn checkable_transition_atomic_budget_refusal_and_recovery() {
 for mode in 0..4 {
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var x=document.createElement('input');x.id='x';x.setAttribute('value','old');x.value='longer live replacement';x.checked=true;var a=x.getAttributeNode('value');var watch=new MutationObserver(function(){});watch.observe(x,{attributes:true,attributeOldValue:true});");
  p.state.rebuild(&d).unwrap();let node=id(&d,"x");let before=format!("{:?}",d.nodes);let native=(f.controls[&node].kind,f.controls[&node].value.text(),f.text_default_value(node).ok().map(str::to_owned),f.controls[&node].dirty_value,f.controls[&node].dirty_checked,f.controls[&node].checked);let state=(p.state.retained,p.state.dom_commits,p.state.attributes.len(),p.state.attached_attributes.len());let limit=p.state.retained_limit;
  p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(p.runtime.execute("x.type='radio';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"refusal {mode}");
  assert_eq!(format!("{:?}",d.nodes),before);assert_eq!((f.controls[&node].kind,f.controls[&node].value.text(),f.text_default_value(node).ok().map(str::to_owned),f.controls[&node].dirty_value,f.controls[&node].dirty_checked,f.controls[&node].checked),native);assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len(),p.state.attached_attributes.len()),state);
  p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||a.value!=='old'||x.value!=='longer live replacement'||x.hasAttribute('type'))throw 'atomic refusal';x.type='radio';var records=watch.takeRecords();if(records.length!==2||a.value!=='longer live replacement'||!x.checked)throw 'recovery';");
 }
}
