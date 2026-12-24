//! Raw style priorities remain distinct from ordinary property values.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_raw_priority_original_width(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','7px','important');if(s.getPropertyPriority('width')!=='important')throw 'native priority positive';t.setAttribute('style','width:7px');if(s.getPropertyValue('width').trim()!=='7px'||s.getPropertyPriority('width')!=='')throw 'plain raw style positive';");let out=p.console_eval(&mut d,&mut f,"t.setAttribute('style','width:7px !important');if(s.getPropertyValue('width').trim()!=='7px'||s.getPropertyPriority('width')!=='important')throw 'raw priority result';");assert_eq!(out.errors,0,"raw width important rejected: {}",p.report());}
#[test]
fn css_raw_priority_original_color(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('color','red','important');if(s.getPropertyPriority('color')!=='important')throw 'native priority positive';t.setAttribute('style','color:red');if(s.getPropertyValue('color').trim()!=='red'||s.getPropertyPriority('color')!=='')throw 'plain raw style positive';");let out=p.console_eval(&mut d,&mut f,"t.setAttribute('style','color:red !important');if(s.getPropertyValue('color').trim()!=='red'||s.getPropertyPriority('color')!=='important')throw 'raw priority result';");assert_eq!(out.errors,0,"raw color important rejected: {}",p.report());}
#[test]
fn css_raw_priority_height_supported_regression(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('height','9px','important');if(s.getPropertyPriority('height')!=='important')throw 'native priority positive';t.setAttribute('style','height:9px');if(s.getPropertyValue('height').trim()!=='9px'||s.getPropertyPriority('height')!=='')throw 'plain raw style positive';");let out=p.console_eval(&mut d,&mut f,"t.setAttribute('style','height:9px !important');if(s.getPropertyValue('height').trim()!=='9px'||s.getPropertyPriority('height')!=='important')throw 'raw priority result';");assert_eq!(out.errors,0,"raw height important rejected: {}",p.report());}

#[test]
fn css_raw_priority_matrix_preserves_exact_attribute_case_priority_and_observation(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,observer=new MutationObserver(function(){});observer.observe(t,{attributes:true,attributeOldValue:true});
for(var pair of [['width','7px'],['height','9px'],['color','red'],['background-color','blue'],['position','relative'],['gap','3px']]){var raw=pair[0]+':'+pair[1]+' ! ImPoRtAnT',before=t.getAttribute('style');t.setAttribute('style',raw);var records=observer.takeRecords();if(t.getAttribute('style')!==raw||s.getPropertyValue(pair[0]).trim()!==pair[1]||s.getPropertyPriority(pair[0])!=='important'||records.length!==1||records[0].oldValue!==before)throw 'raw priority exact transaction';}
"#);
}
#[test]
fn css_raw_priority_null_namespace_and_retained_attr_values_follow_native_conversion(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttributeNS(null,'style','width:7px');if(s.width!=='7px')throw 'null namespace positive';
var raw='width:9px!important;color:red!important';t.setAttributeNS(null,'style',raw);if(t.getAttribute('style')!==raw||s.width!=='9px'||s.getPropertyPriority('width')!=='important')throw 'null namespace raw priority';
var held=t.getAttributeNode('style'),observer=new MutationObserver(function(){});observer.observe(t,{attributes:true,attributeOldValue:true});var calls=0,next='width:11px!important',value={toString:function(){calls++;return next;}};held.value=value;var records=observer.takeRecords();if(calls!==1||held!==t.getAttributeNode('style')||held.value!==next||s.width!=='11px'||s.getPropertyPriority('width')!=='important'||records.length!==1||records[0].oldValue!==raw)throw 'retained Attr priority transaction';
"#);
}
#[test]
fn css_raw_priority_inner_html_and_clone_import_keep_supported_raw_declarations(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var host=document.createElement('div');document.body.appendChild(host);host.innerHTML='<span style="width:7px;color:red"></span>';var first=host.firstElementChild;if(first.style.width!=='7px'||first.cloneNode(true).style.color!=='red'||document.importNode(first,true).style.width!=='7px')throw 'native innerHTML clone import positives';
var raw='width:9px!important;color:blue!important';host.innerHTML='<span style="'+raw+'"></span>';first=host.firstElementChild;for(var node of [first,first.cloneNode(true),document.importNode(first,true)])if(node.getAttribute('style')!==raw||node.style.width!=='9px'||node.style.color!=='blue'||node.style.getPropertyPriority('width')!=='important'||node.style.getPropertyPriority('color')!=='important')throw 'raw priority clone import or fragment';
"#);
}
#[test]
fn css_raw_priority_malformed_markers_value_guards_and_resource_refusal_remain_atomic(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target');t.setAttribute('style','width:7px!important');if(t.style.width!=='7px'||t.style.getPropertyPriority('width')!=='important')throw 'raw guard positive';");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for (value,expected) in [("width:9px!important trailing",Some("")),("width:9px!important!important",Some("")),("width:9px;color:url(never)",Some("9px")),("width:9\\70x!important",None),("width:\0!important",Some(""))]{
  // The attribute keeps its text and CSS leaves the invalid declaration out.
  let operation=format!("t.setAttribute('style',{value:?});");let out=p.console_eval(&mut d,&mut f,&operation);assert_eq!(out.errors,0,"{operation}\n{}",p.report());assert_eq!(d.attr(n,"style"),Some(value));
  if let Some(expected)=expected{run(&mut d,&mut f,&mut p,&format!("if(t.style.width!=={expected:?})throw 'kept declarations '+t.style.width;"));}
 }
 run(&mut d,&mut f,&mut p,&format!("t.setAttribute('style',{before:?});"));let commits=p.state.dom_commits;
 for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.public_attribute(n,crate::html::AttributeName::unqualified("style".into()),Some("width:9px!important".into())).is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
 run(&mut d,&mut f,&mut p,"t.setAttribute('style','width:11px!important');if(t.style.width!=='11px'||t.style.getPropertyPriority('width')!=='important')throw 'raw priority funded recovery';");
}
