//! Native computed non-colon pseudo input.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_pseudo_input_original_literal(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(getComputedStyle(t).opacity!=='0.5'||getComputedStyle(t,'').fontSize!=='20px')throw 'genuine renderer positives';if(getComputedStyle(t,'ignored').opacity!=='0.5')throw 'non-colon pseudo must retain Element';");}
#[test]
fn computed_pseudo_input_original_leading_space(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(getComputedStyle(t,null).fontSize!=='20px')throw 'genuine renderer positive';if(getComputedStyle(t,' ::before').fontSize!=='20px')throw 'non-colon leading space must retain Element';");}
#[test]
fn computed_pseudo_input_original_converted(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(getComputedStyle(t).opacity!=='0.5')throw 'genuine renderer positive';var hits=0,arg={toString:function(){hits++;s.opacity='0.25';return 'ignored';}};var c=getComputedStyle(t,arg);if(hits!==1||c.opacity!=='0.25')throw 'converted non-colon target';");}

#[test]
fn computed_pseudo_input_nullable_scalars_new_objects_and_live_target(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),last=null;
for(var value of [null,undefined,'',false,true,0,1,'ignored',' before',' ::before','\t::after']){var c=getComputedStyle(t,value);if(c===last||c.opacity!=='0.5'||c.fontSize!=='20px'||c.parentRule!==null||c.cssText!=='')throw 'actual Element declaration';last=c;}
var c=getComputedStyle(t,'ignored');t.style.opacity='0.75';if(c.opacity!=='0.75')throw 'live actual Element';t.remove();if(c.opacity!=='')throw 'detached actual Element';document.body.appendChild(t);if(c.opacity!=='0.75')throw 'reconnected actual Element';
"#);}
#[test]
fn computed_pseudo_input_brand_conversion_abrupt_and_colon_boundary(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),hits=0,value={toString:function(){hits++;return 'ignored';}},before=t.getAttribute('style');
for(var bad of [null,{},document]){var failed=false;try{getComputedStyle(bad,value);}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'Element brand';}if(hits!==0)throw 'brand must precede conversion';
var failed=false;try{getComputedStyle(t,Symbol('pseudo'));}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'Symbol pseudo';
var marker={},abrupt={toString:function(){hits++;throw marker;}};try{getComputedStyle(t,abrupt);throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}if(hits!==1)throw 'abrupt converted twice';
for(var colon of [':before','::before','::after','::part(label)']){var failed=false;try{getComputedStyle(t,colon);}catch(e){failed=e.name==='NotSupportedError';}if(!failed)throw 'colon producer boundary';}
if(t.getAttribute('style')!==before)throw 'input routing mutated Element';
"#);}
#[test]
fn computed_pseudo_input_real_work_copy_owner_renderer_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let before=b.doc.attr(n,"style").unwrap().to_owned();let count=b.state.computed_styles.len();let work=b.state.host_work;let copies=b.state.copy_work;let commits=b.state.dom_commits;
b.state.host_work=0;assert!(b.create_computed_style(&[Value::Host(node_handle(n)),Value::String("ignored".into())]).is_err());assert_eq!(b.state.computed_styles.len(),count);b.state.host_work=work;
let Value::Host(handle)=b.create_computed_style(&[Value::Host(node_handle(n)),Value::String("ignored".into())]).unwrap()else{panic!("genuine computed")};b.state.host_work=0;assert!(b.computed_style_get(handle,"opacity").is_err());b.state.host_work=work;b.state.copy_work=0;assert!(b.computed_style_get(handle,"opacity").is_err());b.state.host_work=work;b.state.copy_work=copies;
let slot=index(handle).unwrap();b.state.computed_styles[slot].owner=DOCUMENT;assert!(b.computed_style_get(handle,"opacity").is_err());b.state.computed_styles[slot].owner=WINDOW;let geometry=b.state.geometry.take();assert!(b.computed_style_get(handle,"opacity").is_err());b.state.geometry=geometry;assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);drop(b);run(&mut d,&mut f,&mut p,"var recovered=getComputedStyle(document.getElementById('target'),'ignored');if(recovered.opacity!=='0.5')throw 'fresh computed job recovery';");}
