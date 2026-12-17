//! Genuine computed declaration missing-name behavior.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_unknown_original_missing_name(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),computed=getComputedStyle(target);if(typeof computed.getPropertyValue!=='function'||computed.getPropertyValue('OPACITY')!=='0.5'||computed.getPropertyValue('--Tone').trim()!=='red')throw 'genuine computed positives';if(computed.getPropertyValue('made-up-property')!=='')throw 'missing computed method value';");}
#[test]
fn computed_unknown_original_camel_method_name(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var computed=getComputedStyle(document.getElementById('target'));if(computed.fontSize!=='20px'||computed.getPropertyValue('FONT-SIZE')!=='20px')throw 'genuine computed CSS and attribute positives';if(computed.getPropertyValue('fontSize')!=='')throw 'method CSS name only';");}

#[test]
fn computed_unknown_matrix_preserves_native_members_and_observation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),computed=getComputedStyle(target),before=target.getAttribute('style');
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});
if(computed.absentStyleKey!==undefined || typeof computed['absent-style-key']!=='undefined' ||
   'absentStyleKey' in computed || computed.getPropertyValue('absent-style-key')!=='')throw 'unknown attributes';
for(var name of ['','made-up-property','fontSize','opacity ',' opacity','!invalid',null,undefined,'x'.repeat(1024),'not-\u00e9-property'])if(computed.getPropertyValue(name)!=='')throw 'unknown computed result';
if(computed.getPropertyValue('OpAcItY')!=='0.5'||computed.getPropertyValue('--Tone').trim()!=='red'||computed.getPropertyValue('--tone').trim()!=='blue'||computed.getPropertyValue('--TONE')!=='')throw 'live CSS or custom identity';
if(computed.fontSize!=='20px'||computed.getPropertyValue('FONT-SIZE')!=='20px')throw 'native attribute and CSS name';
if(target.getAttribute('style')!==before||observer.takeRecords().length!==0)throw 'read changed declaration';
"#);}
#[test]
fn computed_unknown_conversion_order_receiver_and_abrupt_guards(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),computed=getComputedStyle(target),read=computed.getPropertyValue,hits=0;
var key={toString:function(){hits++;target.style.opacity='0.25';return 'OPACITY';}};
if(read.call(computed,key)!=='0.25'||hits!==1)throw 'supported conversion before live value';
key={toString:function(){hits++;target.style.opacity='0.75';return 'unknown-property';}};
if(read.call(computed,key)!==''||hits!==2||computed.opacity!=='0.75')throw 'unknown converted once';
var marker={},effect={toString:function(){hits++;throw marker;}};
try{read.call(computed,effect);throw 'abrupt conversion lost';}catch(error){if(error!==marker)throw error;}
if(hits!==3)throw 'abrupt count';
for(var operation of [function(){read.call({},effect);},function(){read.call(computed,Symbol('name'));},function(){read.call(computed);}]){var failed=false;try{operation();}catch(error){failed=error instanceof TypeError;}if(!failed)throw 'native type guard';}
if(hits!==3||read.call(computed,'unknown-property',effect)!=='')throw 'receiver or ignored extra effects';
"#);}
#[test]
fn computed_unknown_readonly_and_detached_live_handle(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),computed=getComputedStyle(target),before=target.getAttribute('style');
for(var operation of [function(){computed.setProperty('unknown-property','red');},function(){computed.removeProperty('unknown-property');}]){var failed=false;try{operation();}catch(error){failed=error.name==='NoModificationAllowedError';}if(!failed)throw 'read-only before name absence';}
if(target.getAttribute('style')!==before)throw 'read-only changed attribute';
document.body.removeChild(target);if(computed.absentStyleKey!==undefined||computed.getPropertyValue('unknown-property')!==''||computed.getPropertyValue('opacity')!=='')throw 'detached declaration';
document.body.appendChild(target);if(computed.absentStyleKey!==undefined||computed.getPropertyValue('OPACITY')!=='0.5'||computed.getPropertyValue('unknown-property')!=='')throw 'live retained declaration';
"#);}
#[test]
fn computed_unknown_funded_name_work_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();p.begin_job();
 let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let Value::Host(handle)=bridge.create_computed_style(&[Value::Host(node_handle(n))]).unwrap()else{panic!("genuine computed declaration")};let commits=bridge.state.dom_commits;
 bridge.state.host_work=0;
 assert!(bridge.computed_style_get(handle,"absentStyleKey").is_err());
 assert!(bridge.computed_property_value(handle,&[Value::String("unknown-property".into())]).is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);
 bridge.state.host_work=usize::MAX;let slot=index(handle).unwrap();bridge.state.computed_styles[slot].owner=DOCUMENT;
 assert!(bridge.computed_style_get(handle,"absentStyleKey").is_err());
 assert!(bridge.computed_property_value(handle,&[Value::String("unknown-property".into())]).is_err());bridge.state.computed_styles[slot].owner=WINDOW;
 p.begin_job();run(&mut d,&mut f,&mut p,"if(getComputedStyle(document.getElementById('target')).getPropertyValue('unknown-property')!=='')throw 'funded recovery';");
}
