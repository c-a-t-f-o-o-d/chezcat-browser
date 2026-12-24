//! Native raw declaration-name trivia regression witnesses.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5'></div><div id=parsed style='/* Before */width/**/:7px;/* Before */color/**/:red;/* Before */height/**/:9px'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
fn original(name:&str,value:&str){let(mut d,mut f,mut p)=fixture();let control=format!("var t=document.getElementById('target'),s=t.style,parsed=document.getElementById('parsed');if(parsed.style.getPropertyValue('{name}').trim()!=='{value}')throw 'parsed HTML trivia positive';s.setProperty('{name}','{value}');if(s.getPropertyValue('{name}').trim()!=='{value}')throw 'native setter positive';t.setAttribute('style','{name}:{value}');if(s.getPropertyValue('{name}').trim()!=='{value}')throw 'plain raw attribute positive';");run(&mut d,&mut f,&mut p,&control);let source=format!("t.setAttribute('style','/* Before */{name}/**/:{value}');if(s.getPropertyValue('{name}').trim()!=='{value}')throw 'raw name trivia readback';");let out=p.console_eval(&mut d,&mut f,&source);assert_eq!(out.errors,0,"raw {name} name trivia rejected: {}",p.report());}
#[test]fn css_raw_name_trivia_original_width(){original("width","7px");}
#[test]fn css_raw_name_trivia_original_color(){original("color","red");}
#[test]fn css_raw_name_trivia_original_height(){original("height","9px");}

#[test]
fn css_raw_name_trivia_matrix_keeps_raw_spelling_priority_and_observers(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
for(var row of [['/* Before */WIDTH/**/:7px!important','width','7px','important'],['/* a:b;! */color/* end */:red','color','red',''],['/* a *//* b */height /* c */ : 9px','height','9px',''],['/* url(ignored) */background-color/**/:blue','background-color','blue','']]){var before=t.getAttribute('style');t.setAttribute('style',row[0]);var records=o.takeRecords();if(t.getAttribute('style')!==row[0]||s.getPropertyValue(row[1]).trim()!==row[2]||s.getPropertyPriority(row[1])!==row[3]||records.length!==1||records[0].oldValue!==before)throw 'name trivia raw transaction';}
"#);}
#[test]
fn css_raw_name_trivia_null_namespace_retained_attr_and_conversion(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttributeNS(null,'style','width:7px');if(s.width!=='7px')throw 'namespace positive';var raw='/* before */width/**/:9px!important';t.setAttributeNS(null,'style',raw);if(t.getAttribute('style')!==raw||s.width!=='9px'||s.getPropertyPriority('width')!=='important')throw 'namespace name trivia';
var held=t.getAttributeNode('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var calls=0,next='/* next */width/**/:11px',value={toString:function(){calls++;return next;}};held.value=value;var records=o.takeRecords();if(calls!==1||held!==t.getAttributeNode('style')||held.value!==next||s.width!=='11px'||records.length!==1||records[0].oldValue!==raw)throw 'retained Attr name trivia';
"#);}
#[test]
fn css_raw_name_trivia_inner_html_clone_import_keep_native_supported_styles(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var host=document.createElement('div');document.body.appendChild(host);host.innerHTML='<span style="width:7px;color:red"></span>';var first=host.firstElementChild;if(first.style.width!=='7px'||first.cloneNode(true).style.color!=='red'||document.importNode(first,true).style.width!=='7px')throw 'native fragment transfer positives';
var raw='/* before */width/**/:9px!important;/* between */color/**/:blue';host.innerHTML='<span style="'+raw+'"></span>';first=host.firstElementChild;for(var node of [first,first.cloneNode(true),document.importNode(first,true)])if(node.getAttribute('style')!==raw||node.style.width!=='9px'||node.style.color!=='blue'||node.style.getPropertyPriority('width')!=='important')throw 'name trivia fragment clone import';
"#);}
#[test]
fn css_raw_name_trivia_invalid_tokens_value_and_resource_guards_remain_atomic(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target');t.setAttribute('style','/* before */width/**/:7px!important');if(t.style.width!=='7px'||t.style.getPropertyPriority('width')!=='important')throw 'name trivia guard positive';");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for (value,expected) in [("/* unterminated width:9px",Some("")),("wi/**/dth:9px",Some("")),("width/**/height:9px",Some("")),("/* p */width:9px!important trailing",Some("")),("/* p */width:url(never)",Some("")),("/* p */unknown:9px",Some("")),("/* p */width:9\\70x",None),("/* p */width:\0",Some(""))]{
 // The attribute keeps its text and CSS leaves the invalid declaration out.
 let operation=format!("t.setAttribute('style',{value:?});");let out=p.console_eval(&mut d,&mut f,&operation);assert_eq!(out.errors,0,"{operation}\n{}",p.report());assert_eq!(d.attr(n,"style"),Some(value));
 if let Some(expected)=expected{run(&mut d,&mut f,&mut p,&format!("if(t.style.cssText!=={expected:?})throw 'kept declarations '+t.style.cssText;"));}
}
run(&mut d,&mut f,&mut p,&format!("t.setAttribute('style',{before:?});"));let commits=p.state.dom_commits;
for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.public_attribute(n,crate::html::AttributeName::unqualified("style".into()),Some("/* before */width/**/:9px".into())).is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
run(&mut d,&mut f,&mut p,"t.setAttribute('style','/* recovered */width/**/:11px');if(t.style.width!=='11px')throw 'funded name trivia recovery';");}
