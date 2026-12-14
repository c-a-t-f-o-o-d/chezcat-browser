//! Native inline declaration fixed-argument behavior.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_extra_original_read(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.opacity!=='0.5'||s.getPropertyValue('--Tone').trim()!=='red')throw 'genuine inline positives';if(s.getPropertyValue('opacity','ignored')!=='0.5')throw 'read ignores extra';");}
#[test]
fn css_extra_original_remove(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.opacity!=='0.5'||s.length!==4)throw 'genuine inline positives';if(s.removeProperty('opacity','ignored')!=='0.5'||s.opacity!=='')throw 'remove ignores extra';");}
#[test]
fn css_extra_original_set(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.opacity!=='0.5'||s.fontSize!=='20px')throw 'genuine inline positives';s.setProperty('opacity','0.25','','ignored');if(s.opacity!=='0.25')throw 'set ignores extra';");}

#[test]
fn css_extra_evaluation_and_declared_conversion_order(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=target.style,events=[];
var ignored={toString:function(){throw 'extra converted';}},name={toString:function(){events.push('name');return 'opacity';}};
function extra(){events.push('extra');s.opacity='0.75';return ignored;}
if(s.getPropertyValue(name,extra(),Symbol('extra'))!=='0.75'||events.join(',')!=='extra,name')throw 'read extra expression before conversion';
events=[];var value={toString:function(){events.push('value');return '0.25';}},priority={toString:function(){events.push('priority');return 'important';}};
s.setProperty(name,value,priority,extra(),Symbol('extra'));if(events.join(',')!=='extra,name,value,priority'||s.opacity!=='0.25'||s.getPropertyPriority('opacity',ignored,Symbol('extra'))!=='important')throw 'set only declared arguments converted';
events=[];if(s.removeProperty(name,extra(),Symbol('extra'))!=='0.75'||events.join(',')!=='extra,name'||s.opacity!=='')throw 'remove after extra expression';
"#);}
#[test]
fn css_extra_methods_native_guards_and_abrupt_completion(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=target.style,hits=0,before=target.getAttribute('style');
var effect={toString:function(){hits++;return 'opacity';}},ignored={toString:function(){hits++;throw 'ignored converted';}};
for(var operation of [function(){s.getPropertyValue.call({},effect,ignored);},function(){s.removeProperty.call({},effect,ignored);},function(){s.setProperty.call({},effect,'0.25','',ignored);},function(){s.getPropertyValue();},function(){s.removeProperty();},function(){s.setProperty('opacity');}]){var failed=false;try{operation();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'native guard';}
if(hits!==0||target.getAttribute('style')!==before)throw 'guard converted or mutated';
for(var operation of [function(){s.getPropertyValue(Symbol('name'),ignored);},function(){s.removeProperty(Symbol('name'),ignored);},function(){s.setProperty('opacity',Symbol('value'),'',ignored);},function(){s.setProperty('opacity','0.25',Symbol('priority'),ignored);}]){var failed=false;try{operation();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'declared Symbol guard';}
var marker={},abrupt={toString:function(){hits++;throw marker;}};
try{s.setProperty('opacity',abrupt,'',ignored);throw 'abrupt conversion lost';}catch(e){if(e!==marker)throw e;}
if(hits!==1||target.getAttribute('style')!==before)throw 'abrupt changed declaration';
"#);}
#[test]
fn css_extra_live_indices_priority_and_mutation_observation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=target.style,ignored={toString:function(){throw 'extra converted';}},observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});
if(s.item(0,ignored,Symbol('extra'))!=='opacity'||s.getPropertyValue('opacity',ignored)!=='0.5'||s.getPropertyPriority('opacity',ignored)!==''||observer.takeRecords().length)throw 'read methods unchanged';
s.setProperty('opacity','0.25','important',ignored);if(s.opacity!=='0.25'||s.getPropertyPriority('opacity',ignored)!=='important'||s.length!==4||s[0]!=='opacity'||observer.takeRecords().length!==1)throw 'one actual write';
var before=target.getAttribute('style');s.setProperty('opacity','0.75','invalid',ignored);if(target.getAttribute('style')!==before||observer.takeRecords().length)throw 'invalid priority no-op';
if(s.removeProperty('opacity',ignored)!=='0.25'||s.opacity!==''||s.length!==3||s[0]!=='font-size'||observer.takeRecords().length!==1)throw 'one remove and live indices';
before=target.getAttribute('style');if(s.getPropertyValue('unknown-property',ignored)!==''||s.removeProperty('unknown-property',ignored)!=='')throw 'unknown methods';s.setProperty('unknown-property','x','',ignored);if(target.getAttribute('style')!==before||observer.takeRecords().length)throw 'unknown no-op';
"#);}
