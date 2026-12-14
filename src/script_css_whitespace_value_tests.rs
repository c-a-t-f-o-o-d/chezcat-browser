//! Native ordinary declaration whitespace values.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_whitespace_value_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','');if(s.width!=='10px')throw 'supported width';var before=t.getAttribute('style');s.setProperty('width',' \t','');if(t.getAttribute('style')!==before||s.width!=='10px')throw 'nonempty whitespace removed width';");}
#[test]
fn css_whitespace_value_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.fontSize!=='20px')throw 'supported font size';var before=t.getAttribute('style');s.fontSize=' ';if(t.getAttribute('style')!==before||s.fontSize!=='20px')throw 'nonempty whitespace removed font size';");}
#[test]
fn css_whitespace_value_original_important(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'supported important width';var before=t.getAttribute('style');s.setProperty('width',' ','important');if(t.getAttribute('style')!==before||s.width!=='10px')throw 'nonempty whitespace removed important width';");}

#[test]
fn css_whitespace_value_preserves_priority_indices_and_observation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var value of [' ','\t','\n','\r','\f',' \t\r\n\f']){for(var name of ['width','font-size','color','opacity','white-space','order','z-index']){s.setProperty(name,value,'');s.setProperty(name,value,'important');}s.width=value;s.fontSize=value;}
if(t.getAttribute('style')!==before||s.width!=='10px'||s.getPropertyPriority('width')!=='important'||s.fontSize!=='20px'||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'whitespace changed declarations';
s.setProperty('width','','urgent');if(s.width!==''||s.length!==length-1||observer.takeRecords().length!==1)throw 'exact empty still removes';
s.fontSize='';if(s.fontSize!==''||observer.takeRecords().length!==1)throw 'attribute exact empty removes';
s.setProperty('opacity',' 0.25 ','important');if(s.opacity!=='0.25'||s.getPropertyPriority('opacity')!=='important'||observer.takeRecords().length!==1)throw 'nonempty supported value unaffected';
"#);}
#[test]
fn css_whitespace_value_conversions_native_guards_and_abrupt_completion(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,before=t.getAttribute('style'),events=[];var name={toString:function(){events.push('name');return 'font-size';}},value={toString:function(){events.push('value');return ' ';}},priority={toString:function(){events.push('priority');return 'important';}};
if(s.setProperty(name,value,priority)!==undefined||events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'declared conversion order';
events=[];s.fontSize=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.setProperty('font-size',abrupt,'important');throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}
for(var op of [function(){s.setProperty('font-size',Symbol('value'),'');},function(){s.setProperty('font-size',' ',Symbol('priority'));},function(){s.setProperty.call({},name,value,priority);},function(){s.setProperty('font-size');}]){var failed=false;try{op();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'native guard';}
if(t.getAttribute('style')!==before)throw 'guard mutation';
"#);}
#[test]
fn css_whitespace_value_metered_scan_and_valid_write_refusal_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
p.begin_job();p.state.host_work=0;let commits=p.state.dom_commits;{let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"font-size"," ","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"width","10px","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
p.begin_job();let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"width","\u{b}","").is_err());assert!(bridge.set_style(n,"width","bad;value","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.setProperty('width','10px','');if(s.width!=='10px')throw 'valid write recovery';");}
