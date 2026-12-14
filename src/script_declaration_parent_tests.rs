//! Genuine computed declaration missing-name behavior.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn declaration_parent_original_inline(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;if(style.opacity!=='0.5'||style.getPropertyValue('--Tone').trim()!=='red'||style.length!==4)throw 'genuine inline positives';if(style.parentRule!==null)throw 'inline declaration null parent';");}
#[test]
fn declaration_parent_original_computed(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var computed=getComputedStyle(document.getElementById('target'));if(computed.opacity!=='0.5'||computed.fontSize!=='20px')throw 'genuine computed positives';if(computed.parentRule!==null)throw 'computed declaration null parent';");}

#[test]
fn declaration_parent_inherited_inline_and_readonly_no_conversion(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=target.style,before=target.getAttribute('style'),hits=0;
var value={toString:function(){hits++;return 'bad';}},observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});
if(!('parentRule' in s)||Object.hasOwn(s,'parentRule')||Object.getOwnPropertyDescriptor(s,'parentRule')!==undefined)throw 'inherited inline parent';
var keys=[];for(var key in s)keys.push(key);if(keys.indexOf('parentRule')<0||Object.keys(s).join(',')!=='0,1,2,3')throw 'enumeration parent';
s.parentRule=value;if(s.parentRule!==null||hits!==0)throw 'sloppy readonly parent';
var failed=false;try{(function(){'use strict';s.parentRule=value;})();}catch(e){failed=e instanceof TypeError;}if(!failed||hits!==0||s.parentRule!==null)throw 'strict readonly parent';
if(s.getPropertyValue('parentRule')!==''||s.getPropertyValue('parent-rule')!==''||target.getAttribute('style')!==before||observer.takeRecords().length)throw 'parent is not CSS declaration';
s.opacity='0.25';if(s.parentRule!==null||s.opacity!=='0.25'||s.length!==4)throw 'preserve ordinary live style';
"#);}
#[test]
fn declaration_parent_computed_readonly_no_conversion_or_own_descriptor(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),s=getComputedStyle(target),hits=0,before=target.getAttribute('style');
var value={toString:function(){hits++;throw 'must not coerce';}};
if(!('parentRule' in s)||Object.hasOwn(s,'parentRule')||Object.getOwnPropertyDescriptor(s,'parentRule')!==undefined)throw 'inherited computed parent';
s.parentRule=value;if(s.parentRule!==null||hits)throw 'computed sloppy readonly';
var failed=false;try{(function(){'use strict';s.parentRule=value;})();}catch(e){failed=e instanceof TypeError;}if(!failed||hits)throw 'computed strict readonly';
if(s.getPropertyValue('parentRule')!==''||s.getPropertyValue('parent-rule')!==''||s.opacity!=='0.5'||target.getAttribute('style')!==before)throw 'preserved CSS method and values';
"#);}
#[test]
fn declaration_parent_live_detached_declarations(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),inline=target.style,computed=getComputedStyle(target);
document.body.removeChild(target);if(inline.parentRule!==null||computed.parentRule!==null||inline.opacity!=='0.5'||computed.opacity!=='')throw 'detached null parent';
document.body.appendChild(target);target.style.opacity='0.75';if(inline.parentRule!==null||computed.parentRule!==null||computed.opacity!=='0.75')throw 'reconnected live value';
"#);}
#[test]
fn declaration_parent_funded_native_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();p.begin_job();
 let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let Value::Host(handle)=b.create_computed_style(&[Value::Host(node_handle(n))]).unwrap()else{panic!("native computed")};let commits=b.state.dom_commits;
 b.state.host_work=0;assert!(b.computed_style_get(handle,"parentRule").is_err());
 b.state.host_work=usize::MAX;let slot=script_computed_style::index(handle).unwrap();b.state.computed_styles[slot].owner=DOCUMENT;assert!(b.computed_style_get(handle,"parentRule").is_err());assert!(b.own_data(handle,"parentRule").is_err());b.state.computed_styles[slot].owner=WINDOW;
 assert!(matches!(b.computed_style_get(handle,"parentRule").unwrap(),Value::Null));assert_eq!(b.state.dom_commits,commits);
 p.begin_job();run(&mut d,&mut f,&mut p,"if(document.getElementById('target').style.parentRule!==null||getComputedStyle(document.getElementById('target')).parentRule!==null)throw 'native recovery';");
}
