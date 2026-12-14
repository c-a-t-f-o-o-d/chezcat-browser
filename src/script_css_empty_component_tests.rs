//! Native ordinary CSS empty component values.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_empty_component_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','');if(s.width!=='10px')throw 'supported width';var before=t.getAttribute('style');s.setProperty('width','/* only */','');if(t.getAttribute('style')!==before||s.width!=='10px')throw 'comment-only replaced width';");}
#[test]
fn css_empty_component_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.fontSize!=='20px')throw 'supported font';var before=t.getAttribute('style');s.fontSize='/* only */';if(t.getAttribute('style')!==before||s.fontSize!=='20px')throw 'comment-only replaced font';");}
#[test]
fn css_empty_component_original_delimiters(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'supported important width';var before=t.getAttribute('style');s.setProperty('width','/*;{}!@*/','important');if(t.getAttribute('style')!==before)throw 'comment-only delimiters changed style';");}

#[test]
fn css_empty_component_comments_preserve_priority_indices_and_observation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var value of ['/**/',' /* one */ ','/**//**/','/*;{}!@*/','/* unterminated','\t/**/\n']){for(var name of ['width','font-size','color','opacity','order','white-space','z-index']){s.setProperty(name,value,'');s.setProperty(name,value,'important');}s.width=value;s.fontSize=value;}
if(t.getAttribute('style')!==before||s.width!=='10px'||s.fontSize!=='20px'||s.getPropertyPriority('width')!=='important'||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'comment-only changed declaration';
s.setProperty('width','','urgent');if(s.width!==''||s.length!==length-1||observer.takeRecords().length!==1)throw 'exact empty still removes';
"#);}
#[test]
fn css_empty_component_quoted_markers_conversions_and_custom_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,events=[];s.fontFamily='"Page Face", serif';if(s.fontFamily!=='"Page Face", serif')throw 'supported quoted family';
s.fontFamily='"/* Page Face */", serif';if(s.fontFamily!=='"/* Page Face */", serif')throw 'quoted markers removed';
s.setProperty('--Tone','blue','');if(s.getPropertyValue('--Tone').trim()!=='blue'||s.getPropertyValue('--tone').trim()!=='blue')throw 'custom controls';var before=t.getAttribute('style');
var name={toString:function(){events.push('name');return 'font-size';}},value={toString:function(){events.push('value');return '/**/';}},priority={toString:function(){events.push('priority');return 'important';}};s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'declared conversion';
events=[];s.fontSize=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.fontSize=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}
var failed=false;try{s.fontSize=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'Symbol or abrupt mutated';
"#);}
#[test]
fn css_empty_component_real_scan_copy_grammar_refusal_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"font-size","/**/","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"width","bad;value","").is_err());assert!(b.set_style(n,"width","/*;*/10px","").is_err());assert!(b.set_style(n,"width","\u{b}","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.setProperty('font-size','/**/','');if(s.fontSize!=='20px')throw 'fresh no-op recovery';s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'valid write recovery';");}
