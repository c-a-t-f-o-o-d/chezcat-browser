//! Original inline whitespace declarations and native cascade consumers.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<html><head><style>body{font-size:16px;line-height:24px}#parent{white-space:pre;--Tone:preserve-breaks;--Wrap:wrap}</style></head><body><div id=parent><div id=target>aa bb cc</div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());}
#[test]
fn inline_whitespace_components_have_native_names_indices_and_specified_values(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
if(!('whiteSpaceCollapse' in style)||!('textWrapMode' in style)||!('white-space-collapse' in style)||!('text-wrap-mode' in style))throw 'missing member';
if('WhiteSpaceCollapse' in style||'TextWrapMode' in style)throw 'attribute case';
style.whiteSpaceCollapse='PRESERVE';style.textWrapMode='WRAP';
if(style.whiteSpaceCollapse!=='preserve'||style['text-wrap-mode']!=='wrap'||style.getPropertyValue('WHITE-SPACE-COLLAPSE')!=='preserve'||style.getPropertyValue('TEXT-WRAP-MODE')!=='wrap')throw 'specified values';
if(style.length!==2||style.item(0)!=='white-space-collapse'||style[1]!=='text-wrap-mode')throw 'declaration indices';
"#);
}
#[test]
fn inline_whitespace_components_preserve_independent_native_states_and_geometry(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.width='40px';
for(var collapse of ['collapse','preserve','preserve-breaks','break-spaces'])for(var wrap of ['wrap','nowrap']){
style.whiteSpaceCollapse=collapse;style.textWrapMode=wrap;
if(saved.whiteSpaceCollapse!==collapse||saved.textWrapMode!==wrap)throw 'native combination';
}
style.whiteSpaceCollapse='preserve';style.textWrapMode='nowrap';
if(target.getBoundingClientRect().height!==24)throw 'nowrap geometry';
style.textWrapMode='wrap';if(target.getBoundingClientRect().height<=24||saved.whiteSpaceCollapse!=='preserve')throw 'wrap geometry';
"#);
}
#[test]
fn inline_whitespace_components_invalid_assignments_preserve_declarations(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
style.whiteSpaceCollapse='preserve';style.textWrapMode='nowrap';var before=target.getAttribute('style');
for(var bad of ['discard','preserve-spaces','normal','preserve nowrap','preserve-breaks wrap','var(--x;','preserve x']){style.whiteSpaceCollapse=bad;if(target.getAttribute('style')!==before)throw 'invalid collapse changed source';}
for(var bad of ['normal','balance','pretty','stable','avoid-short-last-line','wrap nowrap','var(--x;']){style.textWrapMode=bad;if(target.getAttribute('style')!==before)throw 'invalid wrap changed source';}
style.setProperty('white-space-collapse','collapse','invalid');style.setProperty('text-wrap-mode','wrap','invalid');if(target.getAttribute('style')!==before)throw 'invalid priority';
"#);
    for(name,bad)in[("white-space-collapse","preserve\u{a0}"),("text-wrap-mode","\u{a0}wrap")]{
        p.begin_job();let bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert!(normalize_whitespace(name,bad,bridge.state).unwrap().is_none());
    }
}
#[test]
fn inline_whitespace_components_raw_priority_invalid_winners_and_index_agree(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
target.setAttribute('style','white-space-collapse:preserve!important;white-space-collapse:collapse;text-wrap-mode:nowrap;text-wrap-mode:pretty');
if(style.whiteSpaceCollapse!=='preserve'||style.textWrapMode!=='nowrap'||style.length!==2||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'raw winners';
style.setProperty('white-space-collapse','break-spaces','important');
if(style.whiteSpaceCollapse!=='break-spaces'||saved.whiteSpaceCollapse!=='break-spaces'||target.getAttribute('style').indexOf('!important')<0)throw 'priority replacement';
if(style.removeProperty('text-wrap-mode')!=='nowrap'||style.textWrapMode!==''||style.length!==1)throw 'removal';
style.whiteSpaceCollapse=null;if(style.whiteSpaceCollapse!==''||style.length!==0)throw 'legacy null';
"#);
}
#[test]
fn inline_whitespace_components_variables_defaulting_and_detached_mutation_are_live(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.whiteSpaceCollapse='var(--Tone)';style.textWrapMode='var(--Wrap)';
if(style.whiteSpaceCollapse!=='var(--Tone)'||style.textWrapMode!=='var(--Wrap)'||saved.whiteSpaceCollapse!=='preserve-breaks'||saved.textWrapMode!=='wrap')throw 'variable identity';
parent.style.setProperty('--Tone','break-spaces');parent.style.setProperty('--Wrap','nowrap');
if(saved.whiteSpaceCollapse!=='break-spaces'||saved.textWrapMode!=='nowrap')throw 'variable mutation';
style.whiteSpaceCollapse='initial';style.textWrapMode='initial';if(saved.whiteSpaceCollapse!=='collapse'||saved.textWrapMode!=='wrap')throw 'initial';
style.whiteSpaceCollapse='unset';style.textWrapMode='inherit';if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'inherit';
style.whiteSpaceCollapse='var(--missing)';style.textWrapMode='var(--missing)';if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'invalid computed default';
parent.removeChild(target);style.whiteSpaceCollapse='collapse';style.textWrapMode='wrap';
if(style.whiteSpaceCollapse!=='collapse'||saved.whiteSpaceCollapse!=='')throw 'detached specified';
parent.appendChild(target);if(saved.whiteSpaceCollapse!=='collapse'||saved.textWrapMode!=='wrap')throw 'reattached native state';
"#);
}
#[test]
fn inline_whitespace_components_resource_refusals_preserve_dom_and_recover(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.whiteSpaceCollapse='preserve';target.style.textWrapMode='nowrap';");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let before=d.attr(n,"style").unwrap().to_owned();
    for copies in [false,true]{
        p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert!(bridge.set_style(n,"white-space-collapse","collapse","").is_err());
        assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"target.style.whiteSpaceCollapse='collapse';if(getComputedStyle(target).whiteSpaceCollapse!=='collapse'||getComputedStyle(target).textWrapMode!=='nowrap')throw 'resource recovery';");
}

#[test]
fn inline_whitespace_components_variable_nbsp_survives_specified_storage_and_defaults(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
for(var edge of ['\u00a0','\u2003'])for(var leading of [false,true]){
var collapse=leading?edge+' var(--Tone)':'var(--Tone)'+edge;
var wrap=leading?edge+' var(--Wrap)':'var(--Wrap)'+edge;
style.whiteSpaceCollapse=collapse;style.textWrapMode=wrap;
if(style.whiteSpaceCollapse!==collapse||style.textWrapMode!==wrap||target.getAttribute('style').indexOf(collapse)<0)throw 'attribute variable token loss';
if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'attribute invalid computed default';
style.setProperty('white-space-collapse',collapse,'important');style.setProperty('text-wrap-mode',wrap,'important');
if(style.getPropertyValue('white-space-collapse')!==collapse||style.getPropertyValue('text-wrap-mode')!==wrap||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'method variable token loss/default';
}
var before=target.getAttribute('style');
for(var prefix of ['\u00e9','\u4e2d']){style.whiteSpaceCollapse=prefix+'var(--Tone)';style.textWrapMode=prefix+'var(--Wrap)';if(target.getAttribute('style')!==before)throw 'different function assignment must be rejected';}
// These are no characters of a name, so the function behind them is var().
for(var prefix of ['\u00a0','\u2003']){style.whiteSpaceCollapse=prefix+'var(--Tone)';style.textWrapMode=prefix+'var(--Wrap)';if(style.whiteSpaceCollapse!==prefix+'var(--Tone)'||style.textWrapMode!==prefix+'var(--Wrap)'||saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'variable behind a sign';}
style.whiteSpaceCollapse='var(--Tone)';style.textWrapMode='var(--Wrap)';
if(saved.whiteSpaceCollapse!=='preserve-breaks'||saved.textWrapMode!=='wrap')throw 'uncontaminated variable control';
"#);
}
