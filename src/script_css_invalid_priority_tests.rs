//! Native inline declaration invalid priority ordering.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_invalid_priority_original_generic(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','');if(s.getPropertyValue('width')!=='10px')throw 'supported width';var before=t.getAttribute('style');s.setProperty('width','20px','urgent');if(t.getAttribute('style')!==before)throw 'invalid priority mutation';");}
#[test]
fn css_invalid_priority_original_custom(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.getPropertyValue('--Tone').trim()!=='red')throw 'supported custom';var before=t.getAttribute('style');s.setProperty('--Tone','green','urgent');if(t.getAttribute('style')!==before)throw 'invalid custom priority mutation';");}
#[test]
fn css_invalid_priority_original_before_parse(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.opacity!=='0.5')throw 'supported opacity';var before=t.getAttribute('style');s.setProperty('opacity','bad;value','urgent');if(t.getAttribute('style')!==before)throw 'invalid priority parsed value';");}

#[test]
fn css_invalid_priority_conversion_native_guards_and_no_mutation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,events=[],observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style');
var name={toString:function(){events.push('name');return 'width';}},value={toString:function(){events.push('value');return 'bad;value';}},priority={toString:function(){events.push('priority');return 'urgent';}};
if(s.setProperty(name,value,priority)!==undefined||events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before||observer.takeRecords().length)throw 'converted no-op';
var marker={},abrupt={toString:function(){throw marker;}};try{s.setProperty('width',abrupt,'urgent');throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}
for(var op of [function(){s.setProperty('width',Symbol('value'),'urgent');},function(){s.setProperty('width','20px',Symbol('priority'));},function(){s.setProperty.call({},name,value,priority);},function(){s.setProperty('width');}]){var failed=false;try{op();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'native conversion guard';}
if(t.getAttribute('style')!==before||observer.takeRecords().length)throw 'guard mutation';
"#);}
#[test]
fn css_invalid_priority_uniform_names_and_empty_removal(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style');
for(var name of ['width','color','opacity','transform','order','white-space','z-index','pointer-events','grid-template-columns','align-self','animation-timing-function','--Tone','unknown-property']){for(var priority of ['urgent',' important','important ','IMPORTANT!','\timportant']){s.setProperty(name,'bad;value',priority);}}
if(t.getAttribute('style')!==before||observer.takeRecords().length)throw 'uniform invalid priority no-op';
s.setProperty('width','10px','ImPoRtAnT');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important'||observer.takeRecords().length!==1)throw 'valid important';
s.setProperty('width','','urgent');if(s.width!==''||s.getPropertyPriority('width')!==''||observer.takeRecords().length!==1)throw 'empty removes before priority';
s.setProperty('--Tone','','urgent');if(s.getPropertyValue('--Tone')!==''||observer.takeRecords().length!==1)throw 'empty custom removes';
"#);}
#[test]
fn css_invalid_priority_preserves_real_refusal_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"width","10px","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
p.begin_job();let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"opacity","bad;value","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'valid write recovery';");}
