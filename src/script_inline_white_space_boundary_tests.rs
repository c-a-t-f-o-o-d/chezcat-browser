//! Original witnesses for the native white-space declaration bridge.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<html><head><style>body{font-size:16px;line-height:24px}#parent{white-space:pre;--Space:pre-wrap}</style></head><body><div id=parent><div id=target>a  b</div></div></body></html>");d.scripting_enabled=true;
 let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
 p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
 assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());}
#[test]
fn inline_white_space_css_boundaries_invalid_literals_preserve_native_source(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;style.whiteSpace='nowrap';var before=target.getAttribute('style');
for(var bad of ['pre\u00a0','\u2003pre','preserve\u00a0nowrap','invalid','pre pre','var(--bad']){style.whiteSpace=bad;if(target.getAttribute('style')!==before)throw 'invalid literal '+bad;}
style.setProperty('white-space','pre','invalid');if(target.getAttribute('style')!==before)throw 'invalid priority';
style.whiteSpace=' \t PrE-WrAp \n';if(style.whiteSpace!=='pre-wrap'||style.getPropertyValue('WHITE-SPACE')!=='pre-wrap'||getComputedStyle(target).whiteSpaceCollapse!=='preserve'||getComputedStyle(target).textWrapMode!=='wrap')throw 'CSS whitespace literal';
if(style.length!==1||style.item(0)!=='white-space')throw 'native declaration key';
"#);
}
#[test]
fn inline_white_space_css_text_names_priority_and_removal_use_native_winners(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.cssText='color:red;WHITE-SPACE:pre-wrap !important;white-space:nowrap;white-space:invalid';
if(style.whiteSpace!=='pre-wrap'||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='wrap'||style.length!==2)throw 'important native winner';
for(var source of ['white-space:pre\u00a0','white-space:\u2003pre','\u2003white-space:pre','white-space\u00a0:pre','whiteSpace:pre','white-space:pre!\u00a0important','white-space:pre!important\u2003']){
style.cssText='white-space:nowrap;'+source;if(style.whiteSpace!=='nowrap'||saved.whiteSpaceCollapse!=='collapse'||saved.textWrapMode!=='nowrap'||style.length!==1)throw 'raw boundary '+source;
}
style.setProperty('white-space','pre-wrap','important');if(target.getAttribute('style').indexOf('!important')<0||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='wrap')throw 'priority mutation';
if(style.removeProperty('WHITE-SPACE')!=='pre-wrap'||style.whiteSpace!==''||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'removal inheritance';
style.whiteSpace='normal';style.whiteSpace='';if(style.whiteSpace!==''||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'empty removal';
"#);
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for source in ["\u{2003}white-space:pre","white-space\u{00a0}:pre","whiteSpace:pre","white-space:pre!\u{00a0}important","white-space:pre!important\u{2003}"] {
  p.begin_job();let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.public_attribute(n,crate::html::AttributeName::unqualified("style".into()),Some(source.to_owned())).is_err(),"raw attribute {source:?}");assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);
 }

}
#[test]
fn inline_white_space_css_boundaries_variables_keep_case_and_contamination(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.whiteSpace='var(--Space)';if(style.whiteSpace!=='var(--Space)'||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='wrap')throw 'variable case';
for(var edge of ['\u00a0','\u2003'])for(var leading of [false,true]){
var value=leading?edge+' var(--Space)':'var(--Space)'+edge;style.whiteSpace=value;
if(style.whiteSpace!==value||target.getAttribute('style').indexOf(value)<0||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'variable contamination';
}
style.whiteSpace='initial';if(saved.whiteSpaceCollapse!=='collapse'||saved.textWrapMode!=='wrap')throw 'initial';style.whiteSpace='inherit';if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'inherit';
style.whiteSpace='none preserve nowrap';if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'admitted components';
"#);
 let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());assert!(layout.runs.iter().any(|r|r.text=="a  b"));
}
#[test]
fn inline_white_space_css_boundaries_real_refusals_preserve_dom_and_recover(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.whiteSpace='nowrap';");
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for kind in 0..3 {
  p.begin_job();let commits=p.state.dom_commits;if kind==0{p.state.host_work=0}else if kind==1{p.state.copy_work=0};
  let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let value=if kind==2{"pre\u{000b}"}else{"preserve nowrap"};assert!(b.set_style(n,"white-space",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);
 }
 run(&mut d,&mut f,&mut p,"target.style.whiteSpace='pre-wrap';if(getComputedStyle(target).whiteSpaceCollapse!=='preserve'||getComputedStyle(target).textWrapMode!=='wrap')throw 'fresh job recovery';");
}
