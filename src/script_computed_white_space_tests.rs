//! Original computed shorthand consumers of the existing native modes.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<html><head><style>body{font-size:16px;line-height:24px}#parent{white-space:pre;--Space:pre-wrap}.chosen{white-space:var(--Space)}.unwrapped{width:40px;white-space:pre-wrap;text-wrap-mode:nowrap}.wrapped{width:40px;white-space:pre;text-wrap-mode:wrap}</style></head><body><div id=parent><div id=target class=chosen>aa bb cc</div></div></body></html>");d.scripting_enabled=true;
 let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
 p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_white_space_protocol_and_eight_native_states_are_canonical(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('whiteSpace' in saved)||'WhiteSpace' in saved||'whitespace' in saved)throw 'native interface';
var modes=[['collapse wrap','normal','collapse','wrap'],['collapse nowrap','nowrap','collapse','nowrap'],['preserve nowrap','pre','preserve','nowrap'],['preserve wrap','pre-wrap','preserve','wrap'],['preserve-breaks wrap','pre-line','preserve-breaks','wrap'],['preserve-breaks nowrap','preserve-breaks nowrap','preserve-breaks','nowrap'],['break-spaces wrap','break-spaces','break-spaces','wrap'],['break-spaces nowrap','break-spaces nowrap','break-spaces','nowrap']];
for(var entry of modes){target.style.whiteSpace=entry[0];if(saved.whiteSpace!==entry[1]||saved.getPropertyValue('WHITE-SPACE')!==entry[1]||saved.whiteSpaceCollapse!==entry[2]||saved.textWrapMode!==entry[3])throw 'native composition '+entry[0];}
for(var keyword of ['normal','nowrap','pre','pre-wrap','pre-line','break-spaces']){target.style.whiteSpace=keyword;if(saved.whiteSpace!==keyword)throw 'legacy keyword '+keyword;}
target.style.whiteSpace='none nowrap preserve-breaks';if(saved.whiteSpace!=='preserve-breaks nowrap')throw 'explicit no trim';
"#);
}
#[test]
fn computed_white_space_names_what_is_trimmed(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target),style=target.style;target.className='';
if(!('whiteSpaceTrim' in saved)||saved.whiteSpaceTrim!=='none')throw 'initial';
for(var entry of [['discard-inner discard-before','discard-before discard-inner'],['none','none'],['discard-after','discard-after']]){style.whiteSpaceTrim=entry[0];if(saved.whiteSpaceTrim!==entry[1]||saved.getPropertyValue('WHITE-SPACE-TRIM')!==entry[1]||style.whiteSpaceTrim!==entry[1])throw 'value '+entry[0]+' '+style.whiteSpaceTrim;}
style.whiteSpaceTrim='discard';if(style.whiteSpaceTrim!=='discard-after')throw 'invalid value';
for(var entry of [['nowrap discard-inner','nowrap discard-inner'],['collapse discard-after wrap','discard-after'],['preserve discard-before','preserve discard-before'],['pre','pre']]){style.whiteSpace=entry[0];if(saved.whiteSpace!==entry[1])throw 'shorthand '+saved.whiteSpace;}
if(!CSS.supports('white-space-trim','discard-inner')||CSS.supports('white-space-trim','none discard-inner')||CSS.supports('white-space','pre none'))throw 'supports';
style.cssText='white-space:pre!important';if(style.getPropertyPriority('white-space')!=='important'||style.getPropertyPriority('white-space-trim')!=='important')throw 'priority';
"#);
}
#[test]
fn places_of_text_count_in_the_text_of_the_document(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target');target.className='';target.style.whiteSpace='normal';
function places(text){target.textContent=text;var node=target.firstChild,range=document.createRange();var found=[];for(var at=0;at<text.length;at++){range.setStart(node,at);range.setEnd(node,at+1);var box=range.getBoundingClientRect();found.push([Math.round(box.left),Math.round(box.width)]);}if(node.data!==text)throw 'changed text';return found;}
var joined=places('\u4e2d\n\u6587\r\u6587'),plain=places('\u4e2d\u6587 \u6587');
if(joined[0][0]!==plain[0][0]||joined[2][0]!==plain[1][0]||joined[1][1]!==0||joined[4][0]!==plain[3][0]||joined[3][1]!==plain[2][1])throw JSON.stringify([joined,plain]);
target.style.whiteSpace='preserve discard-inner';var trimmed=places('\n  ab\n'),kept=places('  ab');
for(var at=0;at<4;at++)if(trimmed[at+1][0]!==kept[at][0]||trimmed[at+1][1]!==kept[at][1])throw JSON.stringify([trimmed,kept]);
"#);
}
#[test]
fn computed_white_space_longhand_mutations_use_the_actual_native_pair(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);target.className='';
target.style.whiteSpaceCollapse='break-spaces';if(saved.whiteSpace!=='break-spaces nowrap')throw 'inherited wrap';
target.style.textWrapMode='wrap';if(saved.whiteSpace!=='break-spaces')throw 'live wrap';
target.style.whiteSpaceCollapse='collapse';if(saved.whiteSpace!=='normal')throw 'live collapse';
target.style.textWrapMode='nowrap';if(saved.whiteSpace!=='nowrap')throw 'live nowrap';
target.style.whiteSpaceCollapse='preserve-breaks';if(saved.whiteSpace!=='preserve-breaks nowrap')throw 'live preserve breaks';
target.style.textWrapMode='wrap';if(saved.whiteSpace!=='pre-line')throw 'legacy alias';
"#);
}
#[test]
fn computed_white_space_class_variables_defaults_and_inheritance_stay_live(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved.whiteSpace!=='pre-wrap')throw 'initial variable';parent.style.setProperty('--Space','break-spaces nowrap');if(saved.whiteSpace!=='break-spaces nowrap')throw 'custom mutation';
target.className='';if(saved.whiteSpace!=='pre')throw 'inherit parent';target.style.whiteSpace='initial';if(saved.whiteSpace!=='normal')throw 'initial';
target.style.whiteSpace='unset';if(saved.whiteSpace!=='pre')throw 'inherited unset';target.style.whiteSpace='var(--missing)';if(saved.whiteSpace!=='pre')throw 'invalid computed fallback';
target.style.whiteSpace='var(--Space)';if(saved.whiteSpace!=='break-spaces nowrap')throw 'native inline variable';
"#);
}
#[test]
fn computed_white_space_readback_agrees_with_actual_native_wrap_geometry(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);target.className='unwrapped';
if(saved.whiteSpace!=='pre'||target.getBoundingClientRect().height!==24)throw 'native no wrap';
target.className='wrapped';if(saved.whiteSpace!=='pre-wrap'||target.getBoundingClientRect().height<=24)throw 'native wrap';
"#);
}
#[test]
fn computed_white_space_detachment_and_readonly_guards_preserve_source(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target),before=target.getAttribute('style');
parent.removeChild(target);if(!('whiteSpace' in saved)||saved.whiteSpace!==''||saved.getPropertyValue('white-space')!=='')throw 'detached';
parent.appendChild(target);if(saved.whiteSpace!=='pre-wrap')throw 'reattached';
"#);
 assert_eq!(p.console_eval(&mut d,&mut f,"saved.whiteSpace='normal';").errors,1,"read-only native declaration");
 run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||saved.whiteSpace!=='pre-wrap')throw 'readonly changed source';");
}
#[test]
fn computed_white_space_exact_copy_and_recompute_refusals_recover(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);target.style.whiteSpace='preserve-breaks nowrap';if(saved.whiteSpace!=='preserve-breaks nowrap')throw 'warm snapshot';");
 let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};p.begin_job();
 {let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let expected="preserve-breaks nowrap";b.state.copy_work=expected.len()-1;assert!(b.get(handle,"whiteSpace").is_err());assert_eq!(b.state.copy_work,0);b.state.copy_work=expected.len();assert!(matches!(b.get(handle,"whiteSpace").unwrap(),Value::String(s) if s==expected));assert_eq!(b.state.copy_work,0);
 let commits=b.state.dom_commits;b.state.geometry.as_mut().unwrap().invalidate();b.state.host_work=0;assert!(b.get(handle,"whiteSpace").is_err());assert_eq!(b.state.host_work,0);assert_eq!(b.state.dom_commits,commits);}
 run(&mut d,&mut f,&mut p,"if(saved.whiteSpace!=='preserve-breaks nowrap')throw 'fresh job recovery';");
}
