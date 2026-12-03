//! Original native query identity and mutation witnesses.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut doc=crate::html::parse("<!doctype html><html><body><section id=scope><div id=a><span id=hit class=hit></span></div><div id=b></div></section><aside id=outside></aside></body></html>");doc.scripting_enabled=true;
 let mut forms=Forms::new(&doc);let mut page=Page::for_test();
 let location=crate::navigation::address("https://relational-selector.test/",&crate::navigation::Location::home()).unwrap();page.set_location(&location);page.set_resource_base(&location);
 assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0,"{}",page.report());(doc,forms,page)
}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str){assert_eq!(page.console_eval(doc,forms,source).errors,0,"{}",page.report());}
#[test]
fn relational_selector_script_scope_is_receiver_and_snapshots_keep_native_identity(){
 let (mut doc,mut forms,mut page)=fixture();
 run(&mut doc,&mut forms,&mut page,r#"
var scope=document.getElementById('scope'),a=document.getElementById('a'),b=document.getElementById('b'),hit=document.getElementById('hit');
if(scope.querySelector(':scope')!==null||scope.querySelector(':scope > div')!==a||scope.querySelectorAll(':scope > div').length!==2||document.querySelector(':scope')!==document.documentElement)throw 'query receiver scope';
if(!a.matches(':scope')||hit.closest(':scope')!==hit||hit.closest(':scope > span')!==null||hit.closest('div:has(> .hit)')!==a)throw 'matches/closest fixed receiver scope';
var list=scope.querySelectorAll(':scope > div:has(.hit)');if(list.length!==1||list[0]!==a||!(list instanceof NodeList))throw 'native relational snapshot';
b.appendChild(hit);if(list[0]!==a||scope.querySelector('div:has(> .hit)')!==b||a.matches(':has(.hit)')||!b.matches(':has(.hit)'))throw 'real moved identity';
if(scope.querySelector(':scope > div:has(+ div)')!==a||scope.querySelector(':scope + aside')!==null||!scope.matches(':has(+ aside)'))throw 'candidate scope and sibling anchors';
hit.removeAttribute('class');if(scope.querySelector('div:has(.hit)')!==null)throw 'attribute invalidation';
var detached=document.createElement('section'),child=document.createElement('span');detached.appendChild(child);if(detached.querySelector(':scope > span')!==child||!detached.matches(':has(span)')||!detached.matches(':scope'))throw 'detached native scope';
"#);
}
#[test]
fn relational_selector_inert_fragments_use_featureless_scope_without_becoming_results(){
 let (mut doc,mut forms,mut page)=fixture();
 run(&mut doc,&mut forms,&mut page,r#"
var t=document.createElement('template');t.innerHTML='<div id="first"><span class="hit"></span></div><div id="second"></div>';var f=t.content,first=f.firstChild,second=first.nextSibling;
if(t.matches(':has(.hit)')||!f.querySelector('div:has(.hit)'))throw 'template content is not a host descendant';
if(f.querySelector(':scope')!==null||f.querySelector(':scope > div')!==first||f.querySelectorAll(':scope > div').length!==2||f.querySelector(':is(:scope) > div')!==first||f.querySelector('*:scope > div')!==null||f.querySelector(':scope:not(.bad) > div')!==null)throw 'featureless fragment scope';
if(f.querySelector(':scope:has(.hit) > div')!==first||f.querySelector(':has(.hit) > div')!==null||f.querySelector(':scope > div:has(.hit)')!==first||!first.matches(':scope:has(.hit)')||first.closest(':scope')!==first)throw 'inert relative identity';
second.appendChild(first.firstChild);if(f.querySelector(':scope > div:has(.hit)')!==second)throw 'inert move invalidation';
var other=document.implementation.createHTMLDocument('other');if(other.querySelector(':scope')!==other.documentElement||other.body.querySelector(':scope')!==null||!other.body.matches(':scope'))throw 'inert document scope';
"#);
}
#[test]
fn relational_selector_conversion_effects_precede_matching_and_errors_recover(){
 let (mut doc,mut forms,mut page)=fixture();
 run(&mut doc,&mut forms,&mut page,r#"
var a=document.getElementById('a'),b=document.getElementById('b'),hit=document.getElementById('hit'),scope=document.getElementById('scope'),calls=0;
var source={toString:function(){calls++;b.appendChild(hit);return ':scope > div:has(.hit)';}};if(scope.querySelector(source)!==b||calls!==1)throw 'conversion precedes actual topology';
var bad=0;for(var selector of [':has()',':has(.hit,:unknown)',':has(:has(.hit))',':has(::before)']){try{scope.querySelector(selector);}catch(e){if(e.name!=='SyntaxError')throw e;bad++;}}if(bad!==4||scope.querySelector(':has(.hit)')!==b)throw 'strict syntax errors and recovery';
var touched=0;try{Element.prototype.matches.call({}, {toString:function(){touched++;return ':scope';}});}catch(e){if(e.name!=='TypeError')throw e;}if(touched!==0)throw 'receiver authority before conversion';
"#);
}
