//! Native position declaration admission and actual raw winner.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div><div id=raw style='position:relative;position:nonsense!important'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_position_admission_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.position='relative';if(s.position!=='relative')throw 'native position positive';s.setProperty('position','nonsense');if(s.position!=='relative')throw 'invalid position method replaced declaration';");}
#[test]
fn css_position_admission_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.position='relative';if(s.position!=='relative')throw 'native position positive';s.position='nonsense';if(s.position!=='relative')throw 'invalid position attribute replaced declaration';");}
#[test]
fn css_position_admission_original_raw_read(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.position='relative';if(s.position!=='relative')throw 'native position positive';s=document.getElementById('raw').style;if(s.position!=='relative')throw 'invalid raw position masked valid';");}

fn raw_fixture(style:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!(r#"<html><body><div id=target style='{style}'></div></body></html>"#));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}

#[test]
fn css_position_admission_invalid_matrix_preserves_raw_attribute_priority_indices_and_observers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;s.setProperty('position','relative','important');var before=t.getAttribute('style'),length=s.length,names=Object.keys(s).join(','),observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});
for(var bad of ['nonsense','relative absolute','absolute 12px','1','calc(1px)','auto']){s.setProperty('position',bad,'');s.position=bad;if(s.position!=='relative'||s.getPropertyPriority('position')!=='important')throw 'invalid position replaced winner';}
if(t.getAttribute('style')!==before||s.length!==length||Object.keys(s).join(',')!==names||observer.takeRecords().length)throw 'invalid position observable mutation';
s.setProperty('position','','urgent');if(s.position!==''||observer.takeRecords().length!==1)throw 'position exact empty removal';
"#);}
#[test]
fn css_position_admission_existing_keywords_wide_variables_comments_and_conversion_controls(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var value of ['static','relative','absolute','fixed','sticky','ReLaTiVe','inherit','initial','unset','revert','revert-layer','var(--Position)']){s.setProperty('position',value,'important');if(s.position!==value||s.getPropertyPriority('position')!=='important')throw 'supported position value';}
s.setProperty('--Position','relative');if(s.getPropertyValue('--Position').trim()!=='relative')throw 'position custom case';s.position='/* Position */relative';if(s.position!=='relative')throw 'position comment positive';
var events=[],name={toString:function(){events.push('name');return 'position';}},value={toString:function(){events.push('value');return 'nonsense';}},priority={toString:function(){events.push('priority');return '';}};var before=t.getAttribute('style');s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'position conversion order';events=[];s.position=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'position attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.position=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.position=Symbol('position');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'position abrupt mutation';
"#);}
#[test]
fn css_position_admission_real_parsed_raw_values_keep_valid_precedence_and_invalid_only_empty_views(){
 for bad in ["nonsense","relative absolute","1","auto"]{
  let(mut d,mut f,mut p)=raw_fixture(&format!("position:relative;position:{bad}!important"));run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.position!=='relative'||s.getPropertyPriority('position')!==''||s.length!==1||s[0]!=='position')throw 'position raw precedence';if(s.removeProperty('position')!=='relative'||s.position!==''||s.length!==0)throw 'position raw removal';");
  let(mut d,mut f,mut p)=raw_fixture(&format!("position:{bad}!important"));run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style,before=t.getAttribute('style');if(s.position!==''||s.getPropertyPriority('position')!==''||s.length!==0||s.cssText!=='')throw 'position invalid only';if(s.removeProperty('position')!==''||t.getAttribute('style')!==before)throw 'position invalid removal mutation';");
 }
}
#[test]
fn css_position_admission_real_source_work_copy_refusal_and_fresh_recovery(){
 let(mut d,mut f,mut p)=raw_fixture("position:relative");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let commits=p.state.dom_commits;assert!(winner(&before,"position",&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);}
 for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=5*4}let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"position","fixed","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.position='fixed';s.position='nonsense';if(s.position!=='fixed')throw 'position fresh recovery';");
}
