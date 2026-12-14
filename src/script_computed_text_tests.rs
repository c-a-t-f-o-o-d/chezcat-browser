//! Genuine computed declaration missing-name behavior.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_text_original_empty_getter(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var s=getComputedStyle(document.getElementById('target'));if(s.opacity!=='0.5'||s.fontSize!=='20px'||s.parentRule!==null)throw 'genuine computed positives';if(s.cssText!=='')throw 'computed cssText must be empty';");}
#[test]
fn computed_text_original_readonly_setter(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),s=getComputedStyle(target);if(s.opacity!=='0.5'||target.style.cssText.indexOf('opacity: 0.5;')<0)throw 'genuine computed and inline positives';var caught=false;try{s.cssText='opacity:0.25';}catch(e){caught=e.name==='NoModificationAllowedError';}if(!caught||s.opacity!=='0.5')throw 'computed cssText readonly DOM exception';");}

#[test]
fn computed_text_empty_live_and_inherited_member(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=getComputedStyle(target);
if(!('cssText' in s)||Object.hasOwn(s,'cssText')||Object.getOwnPropertyDescriptor(s,'cssText')!==undefined||s.cssText!=='')throw 'inherited empty computed cssText';
target.style.opacity='0.25';if(s.cssText!==''||s.opacity!=='0.25'||target.style.cssText.indexOf('opacity: 0.25;')<0)throw 'live value versus computed serialization';
document.body.removeChild(target);if(s.cssText!==''||s.opacity!==''||s.parentRule!==null)throw 'detached computed declaration';
document.body.appendChild(target);if(s.cssText!==''||s.opacity!=='0.25')throw 'reattached declaration';
"#);}
#[test]
fn computed_text_readonly_after_exactly_once_conversion(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=getComputedStyle(target),hits=0;
var value={toString:function(){hits++;target.style.opacity='0.25';return 'opacity:0.75';}};
var caught=false;try{s.cssText=value;}catch(e){caught=e instanceof DOMException&&e.name==='NoModificationAllowedError'&&e.code===7;}if(!caught||hits!==1||s.opacity!=='0.25'||s.cssText!=='')throw 'converted readonly native setter';
caught=false;try{(function(){'use strict';s.cssText=value;})();}catch(e){caught=e instanceof DOMException&&e.name==='NoModificationAllowedError';}if(!caught||hits!==2)throw 'strict readonly setter has conversion';
var marker={},abrupt={toString:function(){hits++;throw marker;}};
try{s.cssText=abrupt;throw 'lost abrupt conversion';}catch(e){if(e!==marker)throw e;}if(hits!==3)throw 'abrupt converted once';
caught=false;try{s.cssText=Symbol('text');}catch(e){caught=e instanceof TypeError;}if(!caught||hits!==3||s.opacity!=='0.25')throw 'symbol before readonly';
"#);}
#[test]
fn computed_text_primitive_writes_and_reads_never_mutate(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=getComputedStyle(target),before=target.getAttribute('style');
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});
for(var value of ['',null,undefined,false,12,'opacity:0.25']){var caught=false;try{s.cssText=value;}catch(e){caught=e instanceof DOMException&&e.name==='NoModificationAllowedError';}if(!caught||s.cssText!=='')throw 'primitive readonly computed cssText';}
if(target.getAttribute('style')!==before||observer.takeRecords().length!==0||s.opacity!=='0.5')throw 'computed read or refused write changed DOM';
target.style.cssText='opacity:0.75;font-size:12px';if(s.cssText!==''||s.opacity!=='0.75'||s.fontSize!=='12px'||target.style.length!==2)throw 'inline serialization remains writable';
"#);}
#[test]
fn computed_text_funded_work_owner_refusal_without_renderer(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();p.begin_job();
 let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let Value::Host(handle)=b.create_computed_style(&[Value::Host(node_handle(n))]).unwrap()else{panic!("genuine computed")};let commits=b.state.dom_commits;
 b.state.host_work=0;assert!(b.computed_style_get(handle,"cssText").is_err());
 b.state.host_work=usize::MAX;let slot=index(handle).unwrap();b.state.computed_styles[slot].owner=DOCUMENT;assert!(b.computed_style_get(handle,"cssText").is_err());assert!(b.own_data(handle,"cssText").is_err());assert_eq!(b.validate_set(handle,"cssText",&Value::String("x".into())).unwrap_err().0,"TypeError");b.state.computed_styles[slot].owner=WINDOW;
 b.state.geometry=None;assert!(matches!(b.computed_style_get(handle,"cssText").unwrap(),Value::String(ref s)if s.is_empty()));assert_eq!(b.validate_set(handle,"cssText",&Value::String("x".into())).unwrap_err().0,"NoModificationAllowedError");assert_eq!(b.state.dom_commits,commits);
}
