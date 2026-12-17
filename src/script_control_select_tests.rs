#[test]
fn control_direction_canonical_descriptors_string_hooks_and_windows_conventions() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var row of [[HTMLInputElement,x,a],[HTMLTextAreaElement,a,x]]){
 var C=row[0],target=row[1],wrong=row[2],D=Object.getOwnPropertyDescriptor(C.prototype,'selectionDirection'),calls=0;
 if(!D.enumerable||!D.configurable||D.get.length!==0||D.set.length!==1||D.get.name!=='get selectionDirection'||D.set.name!=='set selectionDirection'||Object.getOwnPropertyDescriptor(target,'selectionDirection')!==undefined)throw 'direction descriptor';
 if(target.selectionDirection!=='forward')throw 'Windows initial';target.setSelectionRange(1,3,'backward');if(D.get.call(target)!=='backward')throw 'native backward';
 D.get.call(target,{toString:function(){throw 'getter converted argument';}});
 D.set.call(target,{toString:function(){calls++;return 'forward';},valueOf:function(){throw 'wrong string hint';}});if(calls!==1||target.selectionDirection!=='forward'||target.selectionStart!==1||target.selectionEnd!==3)throw 'native forward extent';
 for(var v of ['none','BACKWARD','unknown',null,undefined,1n,'\uD800']){target.selectionDirection='backward';D.set.call(target,v);if(target.selectionDirection!=='forward')throw 'Windows none normalization';}
 try{D.set.call(target,Symbol('direction'));throw 'symbol allowed';}catch(e){if(!(e instanceof TypeError))throw e;}if(target.selectionDirection!=='forward')throw 'conversion mutated';
 for(var bad of [null,{},document,wrong,Object.create(C.prototype)]){try{D.set.call(bad,{toString:function(){calls++;return 'backward';}});throw 'brand allowed';}catch(e){if(!(e instanceof TypeError))throw e;}try{D.get.call(bad);throw 'getter brand';}catch(e){if(!(e instanceof TypeError))throw e;}}if(calls!==1)throw 'brand converted';
 Object.defineProperty(target,'selectionDirection',{value:'own',writable:true,configurable:true});D.set.call(target,'backward');if(target.selectionDirection!=='own'||D.get.call(target)!=='backward')throw 'saved setter own shadow';delete target.selectionDirection;
 Object.defineProperty(C.prototype,'selectionDirection',{get:function(){return 'author';},set:function(v){this.setAttribute('data-direction',v);},configurable:true});target.selectionDirection='custom';if(target.getAttribute('data-direction')!=='custom'||D.get.call(target)!=='backward')throw 'author override';Object.defineProperty(C.prototype,'selectionDirection',D);
 D.set.call(target,{toString:function(){target.value='AB';target.setSelectionRange(0,2);return 'backward';}});if(target.value!=='AB'||target.selectionStart!==0||target.selectionEnd!==2||target.selectionDirection!=='backward')throw 'live converted extent';
}
for(var id of ['hidden','box','email']){var target=document.getElementById(id);if(target.selectionDirection!==null)throw 'inapplicable getter';try{target.selectionDirection='backward';throw 'inapplicable write';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}}
"#);
}
#[test]
fn control_direction_queued_events_detached_and_collapsed_refusal() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"x.setSelectionRange(1,3,'backward');a.setSelectionRange(1,3,'backward');");drain(&mut d,&mut f,&mut p);
 run(&mut d,&mut f,&mut p,r#"
seen=[];var order=[];x.addEventListener('select',function(){order.push('select');});x.selectionDirection='forward';x.selectionDirection='backward';x.selectionDirection='backward';order.push('sync');Promise.resolve().then(function(){order.push('microtask');});if(order.join(',')!=='sync')throw 'synchronous direction event';
"#);assert_eq!(p.state.control_selects.0.len(),2);drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"
if(order.join(',')!=='sync,microtask,select,select'||seen.join(',')!=='x,x')throw 'direction event order';a.remove();a.selectionDirection='forward';if(a.isConnected||a.selectionStart!==1||a.selectionEnd!==3||a.selectionDirection!=='forward')throw 'detached direction';
x.value='A\uD83D\uDE00B';x.setSelectionRange(1,3,'backward');x.selectionDirection='forward';if(x.selectionStart!==1||x.selectionEnd!==3||x.selectionDirection!=='forward')throw 'UTF16 extent';x.setSelectionRange(1,1);try{x.selectionDirection='backward';throw 'collapsed backward allowed';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}if(x.selectionStart!==1||x.selectionEnd!==1||x.selectionDirection!=='forward')throw 'collapsed changed';
"#);
}
#[test]
fn control_direction_saved_child_accessors_origin_refusal_and_recovery() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var childDirection=Object.getOwnPropertyDescriptor(frame.contentWindow.HTMLInputElement.prototype,'selectionDirection');x.setSelectionRange(1,3,'backward');if(childDirection.get.call(x)!=='backward')throw 'child direction getter';childDirection.set.call(x,'forward');");let n=id(&d,"x");let before=(f.controls[&n].value.anchor,f.controls[&n].value.cursor);
 p.set_location(&crate::navigation::address("https://foreign-control-select.test/",&crate::navigation::Location::home()).unwrap());
 for code in ["childDirection.get.call(x);","childDirection.set.call(x,{toString:function(){throw 'origin converted';}});"] {
  p.begin_job();let e=p.runtime.execute(code,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(e.contains("origin")||e.contains("Security"),"{e}");assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),before);
 }
 p.set_location(&crate::navigation::address("https://control-select.test/start",&crate::navigation::Location::home()).unwrap());run(&mut d,&mut f,&mut p,"childDirection.set.call(x,'backward');if(childDirection.get.call(x)!=='backward')throw 'direction origin recovery';");
}
#[test]
fn control_direction_native_resource_refusal_is_atomic_and_fresh_job_recovers() {
 for name in ["x","a"] {for mode in 0..4 {
  let(mut d,mut f,mut p)=fixture();let n=id(&d,name);let object=node_handle(n);f.controls.get_mut(&n).unwrap().value.anchor=1;f.controls.get_mut(&n).unwrap().value.cursor=3;let method=if name=="x"{"\0HTMLInputElement.set.selectionDirection"}else{"\0HTMLTextAreaElement.set.selectionDirection"};let before=(f.controls[&n].value.text(),f.controls[&n].dirty_value,f.controls[&n].value.anchor,f.controls[&n].value.cursor);let limit=p.state.retained_limit;
  p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_direction(object,method,&[Value::String("backward".into())]).is_err());assert_eq!((f.controls[&n].value.text(),f.controls[&n].dirty_value,f.controls[&n].value.anchor,f.controls[&n].value.cursor),before);assert_eq!(p.state.control_selects.bytes(),0);
  p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_direction(object,method,&[Value::String("backward".into())]).unwrap();assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),(3,1));
 }}
}
#[test]
fn control_endpoint_canonical_numeric_hooks_descriptors_overrides_and_applicability() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var row of [[HTMLInputElement,x,a],[HTMLTextAreaElement,a,x]]){
 var C=row[0],target=row[1],wrong=row[2],sd=Object.getOwnPropertyDescriptor(C.prototype,'selectionStart'),ed=Object.getOwnPropertyDescriptor(C.prototype,'selectionEnd'),calls=0;
 if(sd.set.length!==1||sd.set.name!=='set selectionStart'||!sd.enumerable||!sd.configurable||Object.getOwnPropertyDescriptor(target,'selectionStart')!==undefined)throw 'endpoint descriptors';
 target.setSelectionRange(0,4);var numeric={valueOf:function(){calls++;return 1.9;},toString:function(){throw 'wrong hint';}};sd.set.call(target,numeric);ed.set.call(target,3.9);if(calls!==1||target.selectionStart!==1||target.selectionEnd!==3)throw 'numeric endpoints';
 sd.set.call(target,4);if(target.selectionStart!==4||target.selectionEnd!==4)throw 'start expands';ed.set.call(target,2);if(target.selectionStart!==2||target.selectionEnd!==2)throw 'end collapses';
 sd.set.call(target,-1);if(target.selectionStart!==4||target.selectionEnd!==4)throw 'unsigned wrap';ed.set.call(target,4294967297);if(target.selectionStart!==1||target.selectionEnd!==1)throw 'modulo endpoint';sd.set.call(target,null);ed.set.call(target,undefined);if(target.selectionStart!==0||target.selectionEnd!==0)throw 'null undefined';
 for(var bad of [{},document,wrong,Object.create(C.prototype)]){try{sd.set.call(bad,numeric);throw 'brand allowed';}catch(e){if(!(e instanceof TypeError))throw e;}}if(calls!==1)throw 'brand ran hooks';
 for(var badValue of [Symbol('offset'),1n]){try{ed.set.call(target,badValue);throw 'invalid number allowed';}catch(e){if(!(e instanceof TypeError))throw e;}}if(target.selectionEnd!==0)throw 'conversion mutated';
 Object.defineProperty(target,'selectionStart',{value:99,writable:true,configurable:true});sd.set.call(target,1);ed.set.call(target,3);if(target.selectionStart!==99||sd.get.call(target)!==1)throw 'saved setter shadow';delete target.selectionStart;
 Object.defineProperty(C.prototype,'selectionEnd',{get:function(){return 88;},set:function(value){this.setAttribute('data-probe',value);},configurable:true});target.selectionEnd=2;if(target.getAttribute('data-probe')!=='2'||ed.get.call(target)!==3)throw 'author setter';ed.set.call(target,2);Object.defineProperty(C.prototype,'selectionEnd',ed);if(target.selectionEnd!==2)throw 'restored setter';
 sd.set.call(target,{valueOf:function(){target.value='AB';return 1;}});ed.set.call(target,99);if(target.value!=='AB'||target.selectionStart!==1||target.selectionEnd!==2)throw 'current reentrant state';
}
for(var name of ['hidden','box','email']){var target=document.getElementById(name);if(target.selectionStart!==null)throw 'nullable getter';try{target.selectionStart=1;throw 'inapplicable write';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}}
"#);
}
#[test]
fn control_endpoint_queued_events_direction_detached_and_atomic_refusal() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
x.setSelectionRange(0,4);a.setSelectionRange(0,4);"#);drain(&mut d,&mut f,&mut p);
 run(&mut d,&mut f,&mut p,r#"
seen=[];var order=[];x.addEventListener('select',function(){order.push('select');});x.selectionStart=1;x.selectionEnd=3;x.selectionEnd=3;order.push('sync');Promise.resolve().then(function(){order.push('microtask');});if(order.join(',')!=='sync')throw 'synchronous select';
"#);assert_eq!(p.state.control_selects.0.len(),2);drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"
if(order.join(',')!=='sync,microtask,select,select'||seen.join(',')!=='x,x')throw 'endpoint task ordering';a.remove();a.selectionStart=1;a.selectionEnd=3;if(a.isConnected||a.selectionStart!==1||a.selectionEnd!==3)throw 'detached state';
x.value='A\uD83D\uDE00B';x.setSelectionRange(1,3,'backward');try{x.selectionEnd=2;throw 'split allowed';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}if(x.selectionStart!==1||x.selectionEnd!==3)throw 'split mutated';
"#);let n=id(&d,"x");assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),(2,1));
 run(&mut d,&mut f,&mut p,"x.selectionEnd=4;");assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),(3,1));
}
#[test]
fn control_endpoint_saved_child_setter_origin_refusal_and_recovery() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var childStart=Object.getOwnPropertyDescriptor(frame.contentWindow.HTMLInputElement.prototype,'selectionStart').set;childStart.call(x,1);x.selectionEnd=3;");let n=id(&d,"x");let before=(f.controls[&n].value.anchor,f.controls[&n].value.cursor);
 p.set_location(&crate::navigation::address("https://foreign-control-select.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();let err=p.runtime.execute("childStart.call(x,{valueOf:function(){throw 'origin converted';}});",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(err.contains("origin")||err.contains("Security"),"{err}");assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),before);
 p.set_location(&crate::navigation::address("https://control-select.test/start",&crate::navigation::Location::home()).unwrap());run(&mut d,&mut f,&mut p,"childStart.call(x,2);if(x.selectionStart!==2||x.selectionEnd!==3)throw 'origin recovery';");
}
#[test]
fn control_endpoint_native_bounds_expand_collapse_and_utf16_refusal() {
 let(mut d,mut f,mut p)=fixture();
 for name in ["x","a"] {
  let n=id(&d,name);let object=node_handle(n);f.controls.get_mut(&n).unwrap().value.anchor=0;f.controls.get_mut(&n).unwrap().value.cursor=4;let before_text=f.controls[&n].value.text();let dirty=f.controls[&n].dirty_value;
  for (key,value,expected) in [("selectionStart",1.0,1..4),("selectionEnd",3.0,1..3),("selectionStart",4.0,4..4),("selectionEnd",2.0,2..2)] {
   p.begin_job();Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_endpoint(object,key,&Value::Number(value)).unwrap();assert_eq!(f.controls[&n].value.range(),expected);
  }
  assert_eq!(f.controls[&n].value.text(),before_text);assert_eq!(f.controls[&n].dirty_value,dirty);
 }
 run(&mut d,&mut f,&mut p,"x.value='A\\uD83D\\uDE00B';x.setSelectionRange(1,3,'backward');");
 let n=id(&d,"x");let object=node_handle(n);let before=(f.controls[&n].value.anchor,f.controls[&n].value.cursor);let queued=p.state.control_selects.0.len();p.begin_job();
 let e=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_endpoint(object,"selectionEnd",&Value::Number(2.0)).unwrap_err();assert_eq!(e.0,Some("NotSupportedError"));assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),before);assert_eq!(p.state.control_selects.0.len(),queued);
}
#[test]
fn control_endpoint_native_resource_refusals_and_recovery() {
 for mode in 0..4 {
  let(mut d,mut f,mut p)=fixture();let n=id(&d,"x");let object=node_handle(n);f.controls.get_mut(&n).unwrap().value.anchor=0;f.controls.get_mut(&n).unwrap().value.cursor=4;let before=(f.controls[&n].value.anchor,f.controls[&n].value.cursor);let saved=(p.state.retained_limit,p.state.limits.copy_bytes);
  p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_endpoint(object,"selectionStart",&Value::Number(1.0)).is_err());assert_eq!((f.controls[&n].value.anchor,f.controls[&n].value.cursor),before);assert_eq!(p.state.control_selects.bytes(),0);
  p.state.retained_limit=saved.0;p.state.limits.copy_bytes=saved.1;p.state.execution_deadline=None;p.begin_job();Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_endpoint(object,"selectionStart",&Value::Number(1.0)).unwrap();assert_eq!(f.controls[&n].value.range(),1..4);
 }
}
use super::*;
#[test]
fn control_range_saved_child_method_origin_recovery_and_nonmutating_selection() {
 let(mut d,mut f,mut p)=fixture();let node=id(&d,"x");f.controls.get_mut(&node).unwrap().dirty_value=false;
 let focus=d.native_focus.get();let nodes=format!("{:?}",d.nodes);
 run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var childRange=frame.contentWindow.HTMLInputElement.prototype.setSelectionRange;if(childRange===HTMLInputElement.prototype.setSelectionRange)throw 'realm identity';childRange.call(x,1,3,'backward');");
 assert_eq!((f.controls[&node].value.anchor,f.controls[&node].value.cursor),(3,1));assert!(!f.controls[&node].dirty_value);assert_eq!(f.controls[&node].value.text(),"seed");assert_eq!(d.native_focus.get(),focus);
 // The frame creation is the only deliberate DOM mutation; selection itself
 // must not change its stable snapshot or the default/content value.
 let after_frame=format!("{:?}",d.nodes);assert_ne!(after_frame,nodes);
 run(&mut d,&mut f,&mut p,"childRange.call(x,0,2);if(x.defaultValue!=='seed'||x.getAttribute('value')!=='seed')throw 'content/default mutation';");assert_eq!(format!("{:?}",d.nodes),after_frame);
 let before=(f.controls[&node].value.anchor,f.controls[&node].value.cursor);
 p.set_location(&crate::navigation::address("https://foreign-control-select.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();
 let error=p.runtime.execute("childRange.call(x,{valueOf:function(){throw 'conversion before origin';}},3);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((f.controls[&node].value.anchor,f.controls[&node].value.cursor),before);
 p.set_location(&crate::navigation::address("https://control-select.test/start",&crate::navigation::Location::home()).unwrap());run(&mut d,&mut f,&mut p,"childRange.call(x,1,3);if(x.selectionStart!==1||x.selectionEnd!==3)throw 'origin recovery';");
}
#[test]
fn control_range_canonical_descriptors_ordered_conversions_brands_and_overrides() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var RI=HTMLInputElement.prototype.setSelectionRange,RA=HTMLTextAreaElement.prototype.setSelectionRange;
for(var row of [[HTMLInputElement,RI,x,a],[HTMLTextAreaElement,RA,a,x]]){
 var C=row[0],method=row[1],target=row[2],wrong=row[3],desc=Object.getOwnPropertyDescriptor(C.prototype,'setSelectionRange');
 if(!desc.writable||!desc.enumerable||!desc.configurable||method.length!==2||method.name!=='setSelectionRange'||Object.getOwnPropertyDescriptor(target,'setSelectionRange')!==undefined)throw 'range descriptor';
 var order=[],start={valueOf:function(){order.push('start');return 1.9;}},end={valueOf:function(){order.push('end');return 3.9;}},direction={toString:function(){order.push('direction');return 'backward';}};
 if(method.call(target,start,end,direction)!==undefined||target.selectionStart!==1||target.selectionEnd!==3||order.join(',')!=='start,end,direction')throw 'range conversions';
 order=[];try{method.call(wrong,start,end,direction);throw 'wrong brand';}catch(e){if(!(e instanceof TypeError))throw e;}if(order.length)throw 'brand ran hooks';
 try{method.call(target,1);throw 'missing end';}catch(e){if(!(e instanceof TypeError))throw e;}
 try{method.call(target,Symbol('offset'),3);throw 'symbol offset';}catch(e){if(!(e instanceof TypeError))throw e;}
 try{method.call(target,1n,3);throw 'BigInt offset';}catch(e){if(!(e instanceof TypeError))throw e;}
 method.call(target,null,undefined);if(target.selectionStart!==0||target.selectionEnd!==0)throw 'nullable numeric conversion';
 method.call(target,-1,4294967297);if(target.selectionStart!==1||target.selectionEnd!==1)throw 'unsigned wrapping';
 method.call(target,0,Infinity);if(target.selectionEnd!==0)throw 'infinity to zero';
 method.call(target,1,3,'\uD800');if(target.selectionStart!==1||target.selectionEnd!==3)throw 'raw direction default';
 try{method.call(target,2,2,'backward');throw 'collapsed backward silently lost';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}if(target.selectionStart!==1||target.selectionEnd!==3)throw 'collapsed direction refusal mutated selection';
 target.setSelectionRange=function(){return 'own';};if(target.setSelectionRange()!=='own'||method.call(target,0,2)!==undefined)throw 'saved method';delete target.setSelectionRange;
 Object.defineProperty(C.prototype,'setSelectionRange',{value:function(){return 'author';},configurable:true});if(target.setSelectionRange()!=='author')throw 'prototype override';method.call(target,1,2);Object.defineProperty(C.prototype,'setSelectionRange',desc);
}
for(var name of ['hidden','box','email']){var control=document.getElementById(name);try{RI.call(control,0,1);throw 'inapplicable input';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}}
var inert=document.implementation.createHTMLDocument('inert').createElement('textarea');try{RA.call(inert,0,1);throw 'inert backend';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}
"#);
}
#[test]
fn control_range_queued_events_reentry_detached_and_conversion_mutation() {
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var RI=HTMLInputElement.prototype.setSelectionRange,order=[];
x.addEventListener('select',function(){order.push('select');x.setSelectionRange(1,3);});
x.setSelectionRange(1,3);x.setSelectionRange(1,3);order.push('sync');Promise.resolve().then(function(){order.push('microtask');});setTimeout(function(){order.push('timer');},0);
if(order.join(',')!=='sync')throw 'synchronous event';
"#);assert_eq!(p.state.control_selects.0.len(),1);drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"
if(order.join(',')!=='sync,microtask,select,timer')throw 'range task order';
a.remove();a.setSelectionRange(1,3,'backward');if(a.isConnected||a.selectionStart!==1||a.selectionEnd!==3)throw 'detached native range';
var converted=0;RI.call(x,{valueOf:function(){converted++;x.value='AB';return 1;}},{valueOf:function(){converted++;return 99;}},{toString:function(){converted++;return 'forward';}});if(converted!==3||x.value!=='AB'||x.selectionStart!==1||x.selectionEnd!==2)throw 'conversion current native state';
var fresh=document.createElement('input');fresh.setSelectionRange(1,99);fresh.value='ready';fresh.setSelectionRange(1,3);if(fresh.selectionStart!==1||fresh.selectionEnd!==3)throw 'fresh editor recovery';
"#);
}
#[test]
fn control_range_native_utf16_boundaries_direction_and_atomic_split_refusal() {
 let(mut d,mut f,mut p)=fixture();
 run(&mut d,&mut f,&mut p,"x.value='A\\uD83D\\uDE00BC';a.value='A\\uD83D\\uDE00BC';");
 for (name,method) in [("x",INPUT_RANGE),("a",AREA_RANGE)] {
  let node=id(&d,name);let object=node_handle(node);
  p.begin_job();
  Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_range(object,method,&[Value::Number(1.0),Value::Number(3.0),Value::String("backward".into())]).unwrap();
  assert_eq!((f.controls[&node].value.anchor,f.controls[&node].value.cursor),(2,1));
  let pending=p.state.control_selects.0.len();
  p.begin_job();
  let error=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_range(object,method,&[Value::Number(1.0),Value::Number(2.0)]).unwrap_err();
  assert_eq!(error.0,Some("NotSupportedError"));
  assert_eq!((f.controls[&node].value.anchor,f.controls[&node].value.cursor),(2,1));
  assert_eq!(p.state.control_selects.0.len(),pending);
  p.begin_job();
  Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_range(object,method,&[Value::Number(99.0),Value::Number(4.0)]).unwrap();
  assert_eq!(f.controls[&node].value.range(),3..3);
 }
}
#[test]
fn control_range_native_resource_refusal_and_fresh_job_recovery() {
 for mode in 0..4 {
  let(mut d,mut f,mut p)=fixture();let node=id(&d,"x");let object=node_handle(node);
  let saved=(p.state.retained_limit,p.state.limits.copy_bytes);let before=(f.controls[&node].value.anchor,f.controls[&node].value.cursor);
  p.begin_job();match mode {0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_range(object,INPUT_RANGE,&[Value::Number(1.0),Value::Number(3.0)]).is_err());
  assert_eq!((f.controls[&node].value.anchor,f.controls[&node].value.cursor),before);assert_eq!(p.state.control_selects.bytes(),0);
  p.state.retained_limit=saved.0;p.state.limits.copy_bytes=saved.1;p.state.execution_deadline=None;p.begin_job();
  Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.control_range(object,INPUT_RANGE,&[Value::Number(1.0),Value::Number(3.0)]).unwrap();
  assert_eq!(f.controls[&node].value.range(),1..3);
 }
}
fn fixture() -> (Document, Forms, Page) {
 let mut d=crate::html::parse("<!doctype html><body><form id=f><input id=x value=seed><textarea id=a>area</textarea><input id=hidden type=hidden value=secret><input id=email type=email value=a@b.test><input id=box type=checkbox checked><div id=other></div></form></body>");d.scripting_enabled=true;
 let mut f=Forms::new(&d);let mut p=Page::for_test();let at=crate::navigation::address("https://control-select.test/start",&crate::navigation::Location::home()).unwrap();p.set_location(&at);p.set_resource_base(&at);
 assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var x=document.getElementById('x'),a=document.getElementById('a'),I=HTMLInputElement.prototype.select,A=HTMLTextAreaElement.prototype.select,seen=[];document.addEventListener('select',function(e){if(!e.isTrusted||!e.bubbles||e.cancelable)throw 'event flags';seen.push(e.target.id);});");(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,src:&str){assert_eq!(p.console_eval(d,f,src).errors,0,"{src}\n{}",p.report());}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn drain(d:&mut Document,f:&mut Forms,p:&mut Page){for _ in 0..16{if p.poll_timer(d,f).is_none(){return;}}panic!("queue did not drain");}
#[test]
fn control_select_descriptors_genuine_brands_and_author_overrides(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var row of [[HTMLInputElement,I,x,a],[HTMLTextAreaElement,A,a,x]]){var C=row[0],method=row[1],target=row[2],wrong=row[3],desc=Object.getOwnPropertyDescriptor(C.prototype,'select');if(typeof method!=='function'||method.name!=='select'||method.length!==0||!desc.writable||!desc.enumerable||!desc.configurable||Object.getOwnPropertyDescriptor(method,'prototype')!==undefined||Object.getOwnPropertyDescriptor(target,'select')!==undefined)throw 'descriptor';for(var bad of [null,{},document,document.getElementById('other'),wrong,Object.create(C.prototype)]){try{method.call(bad);throw 'missing brand';}catch(e){if(!(e instanceof TypeError))throw e;}}Object.defineProperty(target,'select',{value:function(){return 'own';},configurable:true});if(target.select()!=='own'||method.call(target)!==undefined)throw 'saved method';delete target.select;Object.defineProperty(C.prototype,'select',{value:function(){return 'author';},configurable:true});if(target.select()!=='author'||method.call(target)!==undefined)throw 'prototype';delete C.prototype.select;if(target.select!==undefined)throw 'canonical deletion';Object.defineProperty(C.prototype,'select',desc);}
"#);}
#[test]
fn control_select_native_utf16_whole_extent_and_no_value_dirty_or_focus_change(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"x.value='A\\uD83D\\uDE00B';a.value='A\\r\\n\\uD83D\\uDE00';");let x=id(&d,"x");let a=id(&d,"a");f.controls.get_mut(&x).unwrap().dirty_value=false;f.controls.get_mut(&a).unwrap().dirty_value=false;let dom=format!("{:?}",d.nodes);let focus=d.native_focus.get();run(&mut d,&mut f,&mut p,"if(x.select()!==undefined||a.select()!==undefined||x.selectionStart!==0||x.selectionEnd!==4||a.selectionStart!==0||a.selectionEnd!==4||seen.length)throw 'whole native extent';");for node in [x,a]{let c=&f.controls[&node];assert_eq!(c.value.range(),0..c.value.chars.len());assert!(!c.dirty_value);}assert_eq!(d.native_focus.get(),focus);assert_eq!(format!("{:?}",d.nodes),dom);drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"if(seen.join(',')!=='x,a')throw 'queued trusted events';");}
#[test]
fn control_select_input_applicability_and_empty_detached_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var name of ['hidden','box']){var n=document.getElementById(name);if(I.call(n)!==undefined||n.selectionStart!==null)throw 'inapplicable no-op';}
var fresh=document.createElement('input'),area=document.createElement('textarea');fresh.select();area.select();if(fresh.isConnected||area.isConnected)throw 'fresh connected';
var email=document.getElementById('email');email.select();if(email.selectionStart!==null||email.value!=='a@b.test')throw 'email selection differs from nullable API';
x.remove();x.select();if(x.selectionStart!==0||x.selectionEnd!==4||x.isConnected)throw 'detached editor';document.getElementById('f').appendChild(x);if(x.selectionStart!==0)throw 'move lost extent';
var xml=(new Document()).createElement('textarea');if(xml instanceof HTMLTextAreaElement)throw 'XML element acquired HTML brand';try{A.call(xml);throw 'XML brand admitted';}catch(e){if(!(e instanceof TypeError))throw e;}var inert=document.implementation.createHTMLDocument('inert').createElement('textarea');if(!(inert instanceof HTMLTextAreaElement))throw 'missing genuine inert HTML brand';try{A.call(inert);throw 'fake inert selection';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}
"#);let email=id(&d,"email");assert_eq!(f.controls[&email].value.range(),0..8);run(&mut d,&mut f,&mut p,"a.remove();var detached=0;a.addEventListener('select',function(){detached++;});a.select();");drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"if(detached!==1)throw 'detached select event';");}
#[test]
fn control_select_event_order_reentry_unchanged_extent_and_stop_cleanup(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var order=[];x.addEventListener('select',function(){order.push('select');x.select();});x.select();x.select();order.push('sync');Promise.resolve().then(function(){order.push('microtask');});setTimeout(function(){order.push('timer');},0);");assert_eq!(p.state.control_selects.0.len(),1);run(&mut d,&mut f,&mut p,"if(order.join(',')!=='sync,microtask')throw 'synchronous select event';");drain(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"if(order.join(',')!=='sync,microtask,select,timer')throw 'task order';a.select();");assert_eq!(p.state.control_selects.0.len(),1);p.stop_timers("selection queue cancellation test");assert_eq!(p.state.control_selects.bytes(),0);assert!(p.poll_timer(&mut d,&mut f).is_none());}
#[test]
fn control_select_refusal_is_atomic_and_fresh_job_recovers(){for mode in 0..4{let(mut d,mut f,mut p)=fixture();let node=id(&d,"x");let object=node_handle(node);let saved=(p.state.retained_limit,p.state.limits.copy_bytes);let before=(f.controls[&node].value.cursor,f.controls[&node].value.anchor);p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.select_control(object,INPUT).is_err(),"mode {mode}");assert_eq!((f.controls[&node].value.cursor,f.controls[&node].value.anchor),before);assert_eq!(p.state.control_selects.bytes(),0);p.state.retained_limit=saved.0;p.state.limits.copy_bytes=saved.1;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"x.select();if(x.selectionStart!==0||x.selectionEnd!==4)throw 'recovery';");}}
#[test]
fn control_select_saved_child_method_origin_gate_and_recovery(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var child=frame.contentWindow.HTMLInputElement.prototype.select;if(child===I)throw 'realm identity';child.call(x);");let node=id(&d,"x");f.controls.get_mut(&node).unwrap().value.anchor=4;let before=(f.controls[&node].value.cursor,f.controls[&node].value.anchor);p.set_location(&crate::navigation::address("https://foreign-control-select.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();let error=p.runtime.execute("child.call(x);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((f.controls[&node].value.cursor,f.controls[&node].value.anchor),before);p.set_location(&crate::navigation::address("https://control-select.test/start",&crate::navigation::Location::home()).unwrap());run(&mut d,&mut f,&mut p,"child.call(x);if(x.selectionStart!==0||x.selectionEnd!==4)throw 'origin recovery';");}
