//! Overflow priority uses existing genuine native declarations.
use super::*;
fn fixture(style:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<html><head></head><body><div id=target style='{style}'></div></body></html>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn overflow_priority_original_shorthand(){let(mut d,mut f,mut p)=fixture("margin:1px!important;overflow:hidden auto!important");run(&mut d,&mut f,&mut p,"var style=document.getElementById('target').style;if(typeof style.getPropertyPriority!=='function'||style.getPropertyPriority('margin')!=='important')throw 'genuine existing method and shorthand positive';if(style.getPropertyPriority('overflow')!=='important')throw 'overflow shorthand priority';");}
#[test]
fn overflow_priority_original_all_axes(){let(mut d,mut f,mut p)=fixture("color:blue!important;overflow-x:hidden!important;overflow-y:scroll!important");run(&mut d,&mut f,&mut p,"var style=document.getElementById('target').style;if(style.getPropertyPriority('color')!=='important'||style.color!=='blue')throw 'genuine existing priority positive';if(style.getPropertyPriority('OVERFLOW')!=='important'||style.getPropertyPriority('overflow-x')!=='important'||style.getPropertyPriority('OVERFLOW-Y')!=='important')throw 'all axis priorities';");}

#[test]
fn overflow_priority_matrix_live_order_and_invalid_candidates(){
 for (source,expected) in [
("overflow:hidden auto!important","important"),("overflow:clip scroll",""),
("overflow-x:hidden!important;overflow-y:scroll!important","important"),
("overflow-x:hidden!important;overflow-y:scroll",""),("overflow-y:auto!important",""),
("overflow:hidden!important;overflow-x:clip","important"),
("overflow:hidden;overflow-x:clip!important;overflow-y:scroll!important","important"),
("overflow:hidden!important;overflow:invalid!important","important"),
("overflow:hidden!important;overflow-x:clip scroll!important","important"),
("overflow:visible hidden scroll!important",""),("overflow-x:bogus!important;overflow-y:scroll!important",""),
("OVERFLOW:OVERLAY HIDDEN!important","important"),
("overflow:/**/hidden/**/ auto/**/!important","important")]{
  let(mut d,mut f,mut p)=fixture(&format!("background:red;{source}"));run(&mut d,&mut f,&mut p,&format!("var target=document.getElementById('target'),style=target.style,before=target.getAttribute('style');if(style.getPropertyPriority('OvErFlOw')!=='{expected}'||target.getAttribute('style')!==before)throw 'authored overflow priority';var x=style.getPropertyPriority('OVERFLOW-X'),y=style.getPropertyPriority('overflow-y');if((x==='important'&&y==='important'?'important':'')!==style.getPropertyPriority('overflow'))throw 'aggregate disagrees with constituent priority';"));
 }
}
#[test]
fn overflow_priority_csswide_variables_and_independent_component_flags(){
 for value in ["inherit","initial","unset","revert","revert-layer","var(--Missing)","var(--Missing,hidden auto)"]{
  let(mut d,mut f,mut p)=fixture(&format!("overflow-x:{value}!important;overflow-y:{value}!important"));
  run(&mut d,&mut f,&mut p,"if(document.getElementById('target').style.getPropertyPriority('overflow')!=='important')throw 'authored axis priority';");
 }
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
for(var value of ['inherit','initial','unset','revert','revert-layer','var(--Missing)','var(--Missing,hidden auto)']){
 style.setProperty('overflow',value,'important');if(style.getPropertyPriority('overflow')!=='important')throw 'live specified priority '+value;
}
style.setProperty('overflow','hidden auto');if(style.getPropertyPriority('overflow')!=='')throw 'live normal replacement';
style.setProperty('overflow','hidden','important');if(style.getPropertyPriority('overflow')!=='important')throw 'live important replacement';
style.setProperty('overflow','');if(style.getPropertyPriority('overflow')!=='')throw 'live removal';
"#);
}
#[test]
fn overflow_priority_native_conversion_observation_and_computed_empty(){let(mut d,mut f,mut p)=fixture("overflow:hidden auto!important");run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,computed=getComputedStyle(target),calls=0;
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});var before=target.getAttribute('style');
var name={toString:function(){calls++;return 'OVERFLOW';}},extra={toString:function(){throw 'ignored';}};
if(style.getPropertyPriority(name,extra)!=='important'||calls!==1||computed.getPropertyPriority('overflow')!=='')throw 'genuine converted query';
for(var operation of [function(){style.getPropertyPriority(Symbol('name'));},function(){style.getPropertyPriority();},function(){style.getPropertyPriority.call({},'overflow');}]){var failed=false;try{operation();}catch(error){failed=error instanceof TypeError;}if(!failed)throw 'native type guard';}
if(target.getAttribute('style')!==before||observer.takeRecords().length!==0)throw 'read mutated declaration';
"#);}
#[test]
fn overflow_priority_shared_scanner_budgets_and_unrelated_guards(){
 let source="overflow-x:hidden!important;overflow-y:scroll!important";
 assert!(crate::css::inline_declaration_priority(source,PROPERTIES,"overflow",None).unwrap());
 for copies in [false,true]{let(mut work,mut copy)=if copies{(usize::MAX,0)}else{(0,usize::MAX)};let mut meter=crate::css::CssBudget::new(&mut work,&mut copy);assert!(crate::css::inline_declaration_priority(source,PROPERTIES,"overflow",Some(&mut meter)).is_err());}
 assert_eq!(crate::css::inline_declaration_names("overflow:hidden auto",PROPERTIES,None).unwrap(),["overflow-x","overflow-y"]);
 assert!(!crate::css::inline_declaration_priority("background:red",PROPERTIES,"background",None).unwrap());for (source,important) in [("white-space:pre",false),("white-space:pre!important",true),("white-space:pre!important;white-space-trim:none",true),("white-space-collapse:preserve!important;text-wrap-mode:wrap!important",false)]{assert_eq!(crate::css::inline_declaration_priority(source,PROPERTIES,"white-space",None),Ok(important),"{source}");}
 assert!(crate::css::inline_declaration_priority("white-space:pre;overflow:hidden!important",PROPERTIES,"overflow",None).unwrap());
 let(mut d,mut f,mut p)=fixture(source);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.inline_priority(n,"overflow").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
 p.begin_job();run(&mut d,&mut f,&mut p,"if(document.getElementById('target').style.getPropertyPriority('overflow')!=='important')throw 'funded recovery';");
}

#[test]
fn style_lists_the_longhands_of_background_font_and_text_decoration() {
    let (mut d, mut f, mut p) = fixture("background:linear-gradient(red,blue);font:italic 12px/2 serif!important;text-decoration:underline");
    run(&mut d, &mut f, &mut p, r#"
var style=document.getElementById('target').style,seen=[];
for(var i=0;i<style.length;i++)seen.push(style[i]);
if(style.length!==31||seen.length!==31)throw 'length '+style.length;
if(seen[0]!=='background-image'||seen[7]!=='background-color'||seen[8]!=='font-style'||seen[19]!=='line-height'||seen[27]!=='text-decoration-line'||seen[30]!=='text-decoration-color')throw 'order '+seen;
if(style.item(20)!=='font-family'||style.item(31)!=='')throw 'item '+style.item(20);
for(var name of seen){if(typeof style.getPropertyValue(name)!=='string'||typeof style.getPropertyPriority(name)!=='string')throw 'read '+name;}
if(style.getPropertyPriority('font')!=='important'||style.getPropertyPriority('background')!==''||style.getPropertyPriority('text-decoration')!=='')throw 'priority';
if(Object.keys(style).filter(function(key){return key>=0;}).length!==31)throw 'keys';
style.background='';style.removeProperty('font');
if(style.length!==4||style[0]!=='text-decoration-line')throw 'removal '+style.length;
"#);
}
