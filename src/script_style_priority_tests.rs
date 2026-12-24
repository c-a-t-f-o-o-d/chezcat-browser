//! Native declaration priority readback.
use super::*;
fn fixture()->(Document,Forms,Page){fixture_with_style("")}
fn fixture_with_style(style:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<html><head></head><body><div id=target style='{style}'></div></body></html>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn style_priority_original_native_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var style=document.getElementById('target').style;if(typeof style.getPropertyPriority!=='function'||!('getPropertyPriority' in style)||style.getPropertyPriority.length!==1)throw 'native priority method';");}
#[test]
fn style_priority_original_important_readback(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;style.setProperty('color','red','important');var before=target.getAttribute('style');if(style.getPropertyPriority('COLOR')!=='important'||style.getPropertyPriority('width')!==''||target.getAttribute('style')!==before)throw 'important priority readback';");}

#[test]
fn style_priority_winning_flags_case_unknown_and_live_mutation(){let(mut d,mut f,mut p)=fixture_with_style("color:red!important;color:blue;justify-self:right!important;justify-self:bad");run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
if(style.getPropertyPriority('CoLoR')!=='important'||style.getPropertyPriority('JUSTIFY-SELF')!=='important'||style.getPropertyPriority('width')!==''||style.getPropertyPriority('nonsense')!==''||style.getPropertyPriority(' color')!==''||style.getPropertyPriority('')!=='')throw 'winning priorities';
style.setProperty('color','blue');if(style.getPropertyPriority('color')!=='')throw 'live replacement';
style.setProperty('color','red','IMPORTANT');if(style.getPropertyPriority('color')!=='important')throw 'canonical priority';
style.removeProperty('color');if(style.getPropertyPriority('color')!=='')throw 'live removal';
style.cssText='justify-self:right!important;justify-self:bad!important';if(style.getPropertyPriority('justify-self')!=='important'||style.justifySelf!=='right')throw 'malformed later value';
if(style.getPropertyPriority('x'.repeat(1000))!=='')throw 'unknown long property';
"#);}

#[test]
fn style_priority_custom_names_and_unresolved_values(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var style=document.getElementById('target').style;
style.setProperty('--Tone','RED','important');style.setProperty('--tone','BLUE');style.setProperty('justify-self','var(--Missing)','important');
if(style.getPropertyPriority('--Tone')!=='important'||style.getPropertyPriority('--tone')!==''||style.getPropertyPriority('--TONE')!==''||style.getPropertyPriority('justify-self')!=='important'||style.justifySelf!=='var(--Missing)')throw 'specified priorities and custom identity';
style.cssText='margin:var(--Missing)!important';if(style.getPropertyPriority('margin')!=='important'||style.getPropertyPriority('margin-left')!=='important')throw 'unresolved shorthand priority';
"#);}

#[test]
fn style_priority_supported_shorthand_components_all_important_and_mixed(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var style=document.getElementById('target').style;
for(var pair of [['margin','1px'],['padding','2px'],['inset','3px'],['flex','1 0 auto'],['gap','4px 5px']]){style.cssText=pair[0]+':'+pair[1]+'!important';if(style.getPropertyPriority(pair[0])!=='important')throw 'shorthand priority '+pair[0];}
style.cssText='margin-top:1px!important;margin-right:2px!important;margin-bottom:3px!important;margin-left:4px!important';
if(style.getPropertyPriority('margin')!=='important'||style.getPropertyPriority('MARGIN-RIGHT')!=='important')throw 'all component flags';
style.cssText='margin-top:1px!important;margin-right:2px!important;margin-bottom:3px;margin-left:4px!important';if(style.getPropertyPriority('margin')!=='')throw 'mixed component flags';
style.cssText='margin-top:1px!important;margin-right:2px!important;margin-bottom:3px!important';if(style.getPropertyPriority('margin')!=='')throw 'missing component flag';
style.cssText='margin:1px!important;margin-left:2px';if(style.getPropertyPriority('margin')!=='important')throw 'parsed important component wins';
"#);}

#[test]
fn style_priority_conversion_required_arity_receiver_and_ignored_extras(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,calls=0;style.setProperty('color','red','important');
var name={toString:function(){calls++;return 'COLOR';}},extra={toString:function(){throw 'extra conversion';}};
if(style.getPropertyPriority(name,extra)!=='important'||calls!==1||style.getPropertyPriority('color',Symbol('ignored'))!=='important')throw 'conversion order';
if(style.getPropertyPriority(null)!==''||style.getPropertyPriority(undefined)!=='')throw 'null undefined name';
for(var operation of [function(){style.getPropertyPriority();},function(){style.getPropertyPriority(Symbol('name'));},function(){style.getPropertyPriority.call({},'color');}]){var failed=false;try{operation();}catch(error){failed=error instanceof TypeError;}if(!failed)throw 'native priority type error';}
var other=document.createElement('div');other.style.color='blue';if(style.getPropertyPriority.call(other.style,'color')!=='')throw 'genuine alternate receiver';
if(!('getPropertyPriority' in style)||Object.hasOwn(style,'getPropertyPriority'))throw 'inherited native method';
"#);}

#[test]
fn style_priority_computed_declarations_are_read_only_empty_and_owned(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;style.setProperty('color','red','important');style.setProperty('--Tone','red','important');
var computed=getComputedStyle(target),calls=0;
if(typeof computed.getPropertyPriority!=='function'||computed.getPropertyPriority.length!==1||!('getPropertyPriority' in computed))throw 'computed priority method';
if(computed.getPropertyPriority('color')!==''||computed.getPropertyPriority('--Tone')!==''||computed.getPropertyPriority('unknown')!==''||computed.getPropertyPriority({toString:function(){calls++;return 'color';}})!==''||calls!==1)throw 'computed declaration flags';
var failed=false;try{computed.getPropertyPriority.call({},'color');}catch(error){failed=error instanceof TypeError;}if(!failed)throw 'computed owner receiver';
if(style.getPropertyPriority('color')!=='important')throw 'computed query changed specified flags';
"#);}

#[test]
fn style_priority_reads_do_not_mutate_attributes_or_observation(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;style.cssText='color:red!important;justify-self:right!important';
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true,attributeOldValue:true});var before=target.getAttribute('style');
for(var i=0;i<8;i++){if(style.getPropertyPriority('color')!=='important'||style.getPropertyPriority('justify-self')!=='important')throw 'stable read';}
if(target.getAttribute('style')!==before||observer.takeRecords().length!==0)throw 'priority read mutation';
"#);}

#[test]
fn style_priority_real_work_copy_refusal_and_unrelated_shorthand_guards(){let(mut d,mut f,mut p)=fixture_with_style("background:red;color:blue!important");run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;if(style.getPropertyPriority('color')!=='important')throw 'unrelated shorthand';");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.inline_priority(n,"color").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
 p.begin_job();let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.inline_priority(n,"white-space").is_err());assert!(bridge.inline_priority(n,"background").is_ok());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));
 run(&mut d,&mut f,&mut p,"if(style.getPropertyPriority('COLOR')!=='important')throw 'fresh priority query recovery';");
}

#[test]
fn style_priority_important_marker_uses_css_whitespace_only(){
 for whitespace in ["", " ", "\t", "\n", "\r", "\u{c}"] {
  let raw=format!("color:red!{whitespace}IMPORTANT{whitespace}");let(mut d,mut f,mut p)=fixture_with_style(&raw);
  run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style,before=target.getAttribute('style');if(style.getPropertyPriority('color')!=='important'||style.color!=='red'||target.getAttribute('style')!==before)throw 'valid CSS priority whitespace';");
 }
 for non_css in ['\u{b}', '\u{85}', '\u{a0}', '\u{2003}'] {
  let raw=format!("color:blue;color:red!{non_css}important");let(mut d,mut f,mut p)=fixture_with_style(&raw);
  run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style,before=target.getAttribute('style');if(style.getPropertyPriority('color')!==''||style.color!=='blue'||style.length!==1||target.getAttribute('style')!==before)throw 'non CSS priority marker whitespace';");
  let code=non_css as u32;
  run(&mut d,&mut f,&mut p,&format!("style.cssText='color:blue;color:red!'+String.fromCharCode({code})+'important';if(style.getPropertyPriority('color')!==''||style.color!=='blue')throw 'invalid marker text';"));
  run(&mut d,&mut f,&mut p,&format!("style.cssText='color:blue;color:red!important'+String.fromCharCode({code});if(style.getPropertyPriority('color')!==''||style.color!=='blue')throw 'invalid marker ending';"));
 }
}
