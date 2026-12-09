//! Author Event chains preserve concrete native interfaces and dispatch state.
use super::*;
fn fixture()->(Document,Forms,Page) {
    fixture_with_startup(&[])
}
fn fixture_with_startup(scripts: &[Script]) -> (Document, Forms, Page) {
    let mut doc=crate::html::parse("<html><body><input id=field><button id=button type=button>Run</button></body></html>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);
    let mut page=Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_location(&crate::navigation::address("https://event-prototype.test/source",&crate::navigation::Location::home()).unwrap());
    let outcome = page.start(&mut doc, &mut forms, scripts);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc,forms,page)
}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str) {
    assert_eq!(page.console_eval(doc,forms,source).errors,0,"{source}\n{}",page.report());
}

#[test]
fn beforeunload_event_keeps_brand_exact_return_value_and_activation_separate() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var C=BeforeUnloadEvent, P=C.prototype, saved, calls=0, coerce=0;
var field=Object.getOwnPropertyDescriptor(P,'returnValue');
var base=Object.getOwnPropertyDescriptor(Event.prototype,'returnValue').get;
if(C.length!==0 || P.constructor!==C || Object.getPrototypeOf(P)!==Event.prototype ||
   typeof field.get!=='function' || typeof field.set!=='function')throw 'interface';
try{new C();throw 'constructor exists';}catch(e){if(!(e instanceof TypeError))throw e;}
try{field.set.call(new Event('beforeunload'),{toString:function(){coerce++;return 'wrong';}});
    throw 'setter accepted base event';}catch(e){if(!(e instanceof TypeError))throw e;}
window.onbeforeunload=function(e){
  if(this!==window || e.target!==window || e.currentTarget!==window || e.bubbles || !e.cancelable ||
     !e.isTrusted || !(e instanceof C) || !(e instanceof Event) || e.returnValue!=='' || !base.call(e))
    throw 'wrong native event';
  calls++;
  saved=e;
  return {toString:function(){coerce++;return '\ud800';}};
};
"#);
    assert!(!page.dispatch_beforeunload(&mut doc, &mut forms).unwrap());
    run(&mut doc, &mut forms, &mut page, r#"
if(calls!==1 || coerce!==1 || saved.returnValue.charCodeAt(0)!==0xd800 ||
   !saved.defaultPrevented || base.call(saved) || saved.currentTarget!==null)throw 'legacy return';
saved.returnValue={toString:function(){coerce++;return '\udfff';}};
if(saved.returnValue.charCodeAt(0)!==0xdfff || coerce!==2)throw 'exact setter';
window.onbeforeunload=null;
window.addEventListener('beforeunload',function(e){e.returnValue='leave';return false;});
"#);
    page.notify_user_activation();
    assert!(page.dispatch_beforeunload(&mut doc, &mut forms).unwrap());
}
#[test]
fn event_author_prototype_concrete_families_keep_native_brand_trust_dispatch_and_overrides() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.getElementById('button'),calls=0,getType=Object.getOwnPropertyDescriptor(Event.prototype,'type').get,getTarget=Object.getOwnPropertyDescriptor(Event.prototype,'target').get;
button.addEventListener('family',function(e){calls++;if(e.alias!=='family'||e.isTrusted||e.currentTarget!==button||getTarget.call(e)!==button)throw 'real author dispatch';e.preventDefault();});
var cases=[[new Event('family',{cancelable:true}),Event],[new UIEvent('family',{cancelable:true,detail:7,view:window}),UIEvent],[new CustomEvent('family',{cancelable:true,detail:17}),CustomEvent],[new MouseEvent('family',{cancelable:true,clientX:23}),MouseEvent],[new WheelEvent('family',{cancelable:true,deltaY:3}),WheelEvent],[new KeyboardEvent('family',{cancelable:true,key:'A'}),KeyboardEvent],[new FocusEvent('family',{cancelable:true,relatedTarget:button}),FocusEvent],[new ProgressEvent('family',{cancelable:true,loaded:2,total:3}),ProgressEvent],[new AnimationEvent('family',{cancelable:true,animationName:'original'}),AnimationEvent],[new ErrorEvent('family',{cancelable:true,message:'original'}),ErrorEvent],[new PageTransitionEvent('family',{cancelable:true,persisted:true}),PageTransitionEvent]];
for(var pair of cases){var e=pair[0],C=pair[1],native=Object.getPrototypeOf(e),P=Object.create(native,{alias:{get:function(){return this.type;}}});e.state={node:e};e.__proto__=P;if(Object.getPrototypeOf(e)!==P||e.__proto__!==P||!(e instanceof C)||!(e instanceof Event)||e.alias!=='family'||e.state.node!==e||getType.call(e)!=='family')throw 'concrete author chain';var trust=Object.getOwnPropertyDescriptor(e,'isTrusted');if(!trust||trust.configurable||trust.set!==undefined||e.isTrusted)throw 'real unforgeable trust';if(e instanceof MouseEvent){var refused=false;try{button.dispatchEvent(e);}catch(error){refused=error.name==='NotSupportedError';}if(!refused||getTarget.call(e)!==null||e.defaultPrevented)throw 'real mouse activation refusal';e.preventDefault();}else if(button.dispatchEvent(e)!==false||!e.defaultPrevented||e.currentTarget!==null||e.eventPhase!==0||e.composedPath().length)throw 'native cleanup';Object.defineProperty(P,'target',{configurable:true,get:function(){return 'author target';}});if(e.target!=='author target'||getTarget.call(e)!==(e instanceof MouseEvent?null:button))throw 'ordinary retargeting versus native fact';Object.setPrototypeOf(e,native);if(e.alias!==undefined||e.target!==(e instanceof MouseEvent?null:button)||e.state.node!==e||!(e instanceof C))throw 'restore native chain';}
if(calls!==cases.length-2||cases[1][0].detail!==7||cases[1][0].view!==window||cases[2][0].detail!==17||cases[3][0].clientX!==23||cases[4][0].deltaY!==3||cases[5][0].key!=='A'||cases[6][0].relatedTarget!==button||cases[7][0].loaded!==2||cases[8][0].animationName!=='original'||cases[9][0].message!=='original'||cases[10][0].persisted!==true)throw 'real subclass slots';
"#);
}
#[test]
fn page_transition_event_exposes_a_readonly_branded_persisted_attribute() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var C=PageTransitionEvent, P=C.prototype, d=Object.getOwnPropertyDescriptor(P,'persisted');
var e=new C('pageshow',{persisted:{}, bubbles:true, cancelable:true, composed:true});
if(Object.getPrototypeOf(C)!==Event||Object.getPrototypeOf(P)!==Event.prototype||
   P.constructor!==C||window.PageTransitionEvent!==C||C.length!==1||
   Object.prototype.toString.call(e)!=='[object PageTransitionEvent]'||!(e instanceof Event)||
   !e.persisted||!e.bubbles||!e.cancelable||!e.composed||e.isTrusted||
   new C('pageshow').persisted!==false||Object.hasOwn(e,'persisted')||
   d.set!==undefined||!d.enumerable||!d.configurable)throw 'transition interface';
var refused=0;
try{d.get.call(new Event('pageshow'));}catch(e){if(e instanceof TypeError)refused++;}
try{C('pageshow');}catch(e){if(e instanceof TypeError)refused++;}
try{new C();}catch(e){if(e instanceof TypeError)refused++;}
if(refused!==3)throw 'transition refusal';
"#);
}

#[test]
fn history_event_interfaces_preserve_brand_and_argument_conversion() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var type='x\ud800', state={value:7}, pop=new PopStateEvent(type,{
    state:state, hasUAVisualTransition:1, bubbles:true, cancelable:true, composed:true
});
var order='', hash=new HashChangeEvent(type,{
    get newURL(){order+='n';return '\ud800#new';},
    get oldURL(){order+='o';return {toString:function(){order+='s';return '\udc00#old';}};}
});
if(pop.type!==type||hash.type!==type||pop.state!==state||!pop.hasUAVisualTransition||
   !pop.bubbles||!pop.cancelable||!pop.composed||pop.isTrusted||hash.isTrusted||
   order!=='nos'||hash.oldURL!=='\ufffd#old'||hash.newURL!=='\ufffd#new')throw 'history event values';
var d=Object.getOwnPropertyDescriptor(PopStateEvent.prototype,'state');
var h=Object.getOwnPropertyDescriptor(HashChangeEvent.prototype,'oldURL');
if(d.set!==undefined||h.set!==undefined||!d.enumerable||!h.configurable||
   Object.hasOwn(pop,'state')||d.get.call(pop)!==state||h.get.call(hash)!=='\ufffd#old'||
   new PopStateEvent('x').state!==null||new PopStateEvent('x').hasUAVisualTransition||
   new HashChangeEvent('x').newURL!==''||new HashChangeEvent('x').oldURL!=='')throw 'defaults or descriptors';
if(!(pop instanceof Event)||!(hash instanceof Event)||PopStateEvent.length!==1||HashChangeEvent.length!==1||
   Object.prototype.toString.call(pop)!=='[object PopStateEvent]'||
   Object.prototype.toString.call(hash)!=='[object HashChangeEvent]')throw 'event ancestry';
var refused=0;
try{d.get.call(hash);}catch(e){if(e instanceof TypeError)refused++;}
try{h.get.call(pop);}catch(e){if(e instanceof TypeError)refused++;}
try{HashChangeEvent('x');}catch(e){if(e instanceof TypeError)refused++;}
try{new PopStateEvent();}catch(e){if(e instanceof TypeError)refused++;}
if(refused!==4)throw 'history event refusal';
"#);
}

#[test]
fn native_pageshow_exposure_cannot_mutate_the_pending_global_constructor() {
    for mutation in ["delete P.constructor;", "P.constructor=replacement;"] {
        let source = format!(r#"
var seen=false, replacement=function(){{}};
window.addEventListener('pageshow',function(e){{
  var P=Object.getPrototypeOf(e);
  {mutation}
  var before=Object.getOwnPropertyDescriptor(P,'constructor');
  var C=PageTransitionEvent;
  var after=Object.getOwnPropertyDescriptor(P,'constructor');
  if(C===replacement||C.prototype!==P||!(e instanceof C)||!e.isTrusted||
     (new C('authored')).persisted||Boolean(before)!==Boolean(after)||
     (after&&after.value!==replacement))throw 'prototype mutation corrupted the Window binding';
  seen=true;
}});
"#);
        let scripts = [Script { node: 0, label: "native pageshow prototype mutation".into(), source }];
        let (mut doc, mut forms, mut page) = fixture_with_startup(&scripts);
        run(&mut doc, &mut forms, &mut page, "if(!seen)throw 'native pageshow did not run';");
    }
}

#[test]
fn event_author_prototype_invalid_interface_and_proxy_chains_preserve_native_state() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var e=new FocusEvent('native',{relatedTarget:document.getElementById('button')}),P=Object.create(FocusEvent.prototype),traps=0,proxy=new Proxy(P,{getPrototypeOf:function(){traps++;return FocusEvent.prototype;}}),refused=0;Object.setPrototypeOf(e,P);
for(var invalid of [null,Object.prototype,Event.prototype,UIEvent.prototype,MouseEvent.prototype,proxy,Object.create(proxy)]){try{Object.setPrototypeOf(e,invalid);}catch(error){if(error instanceof TypeError)refused++;else throw error;}}
if(refused!==7||traps||Object.getPrototypeOf(e)!==P||e.type!=='native'||e.relatedTarget!==document.getElementById('button')||e.isTrusted)throw 'concrete native anchor guard';var bad=0;try{Object.defineProperty(e,'isTrusted',{value:true});}catch(error){if(error instanceof TypeError)bad++;else throw error;}if(bad!==1||e.isTrusted)throw 'author chain forged trust';var getter=Object.getOwnPropertyDescriptor(FocusEvent.prototype,'relatedTarget').get;try{getter.call(new Event('wrong'));}catch(error){if(error instanceof TypeError)bad++;else throw error;}if(bad!==2)throw 'native subclass brand';
"#);
}
#[test]
fn event_author_prototype_foreign_saved_operations_validate_before_author_getters() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var e=new FocusEvent('native'),hits=0,state={},P=Object.create(FocusEvent.prototype,{binding:{get:function(){hits++;return state;}}});Object.setPrototypeOf(e,P);var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('e','return e.binding;'),set=w.Function('e','p','return Object.setPrototypeOf(e,p);'),inspect=w.Function('e','return Object.getPrototypeOf(e);');if(read(e)!==state||hits!==1||set(e,P)!==e||inspect(e)!==P)throw 'same origin event operations';
"#);
    page.set_location(&crate::navigation::address("https://other-event-prototype.test/",&crate::navigation::Location::home()).unwrap());
    for source in ["read(e);","set(e,P);","inspect(e);"] {
        assert_eq!(page.console_eval(&mut doc,&mut forms,source).errors,1,"{source}: {}",page.report());
        assert!(page.report().contains("origin")||page.report().contains("Security"));
    }
    run(&mut doc,&mut forms,&mut page,"if(hits!==1||Object.getPrototypeOf(e)!==P||e.type!=='native'||e.isTrusted)throw 'denied foreign event effects';");
}
