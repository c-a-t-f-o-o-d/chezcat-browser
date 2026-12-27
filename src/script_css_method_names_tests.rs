//! Genuine CSS method names and bounded unsupported-name behavior.
use super::*;
#[path = "script_css_custom_property_tests.rs"]
mod custom_properties;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<html><head></head><body><div id=target style='color:red;font-size:20px;background-color:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_method_names_original_unknown_read(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;if(typeof style.getPropertyValue!=='function'||style.getPropertyValue('COLOR')!=='red')throw 'supported native value positive';if(style.getPropertyValue('made-up-property')!=='')throw 'unknown property must be empty';");}
#[test]
fn css_method_names_original_unknown_set(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;if(style.color!=='red'||style.getPropertyValue('font-size')!=='20px')throw 'existing native declaration positive';var before=target.getAttribute('style');if(style.setProperty('made-up-property','blue')!==undefined||target.getAttribute('style')!==before)throw 'unknown set must be no-op';");}
#[test]
fn css_method_names_original_camel_query(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var style=document.getElementById('target').style;if(style.fontSize!=='20px'||style.getPropertyValue('FONT-SIZE')!=='20px')throw 'attribute and CSS-name positives';if(style.getPropertyValue('fontSize')!=='')throw 'method must not translate IDL alias';");}

#[test]
fn css_method_names_unknown_matrix_is_mutation_free(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,before=target.getAttribute('style');
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});
for(var name of ['','made-up-property','fontSize','backgroundColor',null,undefined,'x'.repeat(65)]){
 if(style.getPropertyValue(name)!==''||style.removeProperty(name)!==''||style.setProperty(name,'blue')!==undefined)throw 'unknown method name';
}
if(style.fontSize!=='20px'||style.getPropertyValue('FoNt-SiZe')!=='20px')throw 'CSS and attribute distinction';
if(target.getAttribute('style')!==before||observer.takeRecords().length!==0)throw 'unknown operation mutated';
"#);}
#[test]
fn css_method_names_custom_case_and_supported_mutations(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var style=document.getElementById('target').style;
style.setProperty('fontSize','50px');if(style.fontSize!=='20px')throw 'camel method mutation';
style.setProperty('FONT-SIZE','30px');if(style.fontSize!=='30px'||style.removeProperty('FONT-SIZE')!=='30px'||style.fontSize!=='')throw 'CSS mutation';
style.setProperty('--Tone','red');style.setProperty('--tone','blue');
if(style.getPropertyValue('--Tone')!=='red'||style.getPropertyValue('--tone')!=='blue'||style.removeProperty('--TONE')!=='')throw 'custom case';
"#);}
#[test]
fn css_method_names_conversion_order_and_native_guards(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,before=target.getAttribute('style'),calls='';
function converted(mark,value){return {toString:function(){calls+=mark;return value;}};}
style.setProperty(converted('n','unknown-property'),converted('v','red'),converted('p','important'));
if(calls!=='nvp')throw 'conversion order';
for(var operation of [function(){style.getPropertyValue(Symbol('name'));},function(){style.setProperty('unknown-property',Symbol('value'));},function(){style.setProperty('unknown-property','red',Symbol('priority'));},function(){style.getPropertyValue();},function(){style.setProperty('color');},function(){style.getPropertyValue.call({},'color');}]){var failed=false;try{operation();}catch(error){failed=error instanceof TypeError;}if(!failed)throw 'native conversion or receiver guard';}
var reached=false;try{style.setProperty('unknown-property',{toString:function(){throw 'conversion';}});}catch(error){reached=error==='conversion';}if(!reached)throw 'throwing conversion';
if(target.getAttribute('style')!==before)throw 'conversion changed declaration';
"#);}
#[test]
fn css_method_names_actual_copy_guard_and_recovery(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 p.begin_job();let commits=p.state.dom_commits;
 let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
 let Value::Host(style)=bridge.get(node_handle(n),"style").unwrap() else {panic!("genuine style handle")};
 bridge.state.copy_work=0;
 assert!(bridge.call(style,"getPropertyValue",&[Value::String("unknown-property".into())]).is_err());
 assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);
 assert_eq!(css_declaration_name("fontSize"),None);assert_eq!(css_declaration_name(&"x".repeat(65)),None);assert_eq!(css_declaration_name("FONT-SIZE"),Some("font-size".into()));
 p.begin_job();run(&mut d,&mut f,&mut p,"if(document.getElementById('target').style.getPropertyValue('unknown-property')!=='')throw 'funded recovery';");
}
