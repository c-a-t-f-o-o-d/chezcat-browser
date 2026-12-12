//! Original inline tab declarations and native presentation consumers.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<html><head><style>body{font-size:16px;line-height:24px;white-space:pre}#parent{font-size:20px;tab-size:2em;--Tab:3}#target{font-size:16px}</style></head><body><div id=parent><div id=target><span>a</span>\t<span>b</span></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());}
#[test]
fn inline_tab_size_names_indices_and_normalized_specified_literals(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
if(!('tabSize' in style)||!('tab-size' in style)||'TabSize' in style)throw 'native member names';
style.tabSize='+02.500';if(style.tabSize!=='2.5'||style.getPropertyValue('TAB-SIZE')!=='2.5')throw 'normalized number';
if(style.length!==1||style.item(0)!=='tab-size'||style[0]!=='tab-size')throw 'native declaration index';
style['tab-size']='020PX';if(style.tabSize!=='20px'||getComputedStyle(target).tabSize!=='20px')throw 'normalized length';
style.tabSize='-0';if(style.tabSize!=='0')throw 'negative zero';
"#);
}
#[test]
fn inline_tab_size_invalid_values_and_css_boundaries_preserve_source(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;style.tabSize='4';var before=target.getAttribute('style');
for(var bad of ['-1','20%','1 px','normal','calc(2px * 3px)','calc(2px / 0)','calc(1px + 1%)','var(--x','4\u00a0','\u20034']){style.tabSize=bad;if(target.getAttribute('style')!==before)throw 'invalid assignment '+bad;}
style.setProperty('tab-size','5','invalid');if(target.getAttribute('style')!==before)throw 'invalid priority';
style.tabSize=' \t 2.5 \n';if(style.tabSize!=='2.5')throw 'CSS whitespace control';
"#);
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let before=d.attr(n,"style").unwrap().to_owned();
    for source in ["4\u{000b}","calc(1px \u{000b}+ 3px)"] {
        p.begin_job();let commits=p.state.dom_commits;let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert!(bridge.set_style(n,"tab-size",source,"").is_err());
        assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);
    }
}
#[test]
fn inline_tab_size_css_text_priority_winner_and_removal_use_native_declarations(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.cssText='color:red;TAB-SIZE:2 !important;tab-size:5;tab-size:-1';
if(style.tabSize!=='2'||target.getAttribute('style').indexOf('!important')<0||saved.tabSize!=='2'||style.length!==2)throw 'native winning declaration';
style.setProperty('tab-size','20px','important');if(target.getAttribute('style').indexOf('!important')<0||saved.tabSize!=='20px')throw 'method priority';
if(style.removeProperty('TAB-SIZE')!=='20px'||style.tabSize!==''||saved.tabSize!=='40px'||style.length!==1)throw 'removal and inheritance';
style.tabSize='3';style.tabSize='';if(style.tabSize!==''||saved.tabSize!=='40px')throw 'empty assignment removes';
"#);
}
#[test]
fn inline_tab_size_variables_defaulting_detachment_and_actual_geometry_are_live(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.tabSize='var(--Tab)';if(style.tabSize!=='var(--Tab)'||saved.tabSize!=='3')throw 'variable case';
parent.style.setProperty('--Tab','2em');if(saved.tabSize!=='32px')throw 'native font dependency';
style.fontSize='10px';if(saved.tabSize!=='20px')throw 'font mutation';
style.tabSize='initial';if(saved.tabSize!=='8')throw 'initial';style.tabSize='inherit';if(saved.tabSize!=='40px')throw 'inherit computed parent';
style.tabSize='var(--missing)';if(saved.tabSize!=='40px')throw 'invalid computed fallback';
parent.removeChild(target);style.tabSize='20px';if(style.tabSize!=='20px'||saved.tabSize!=='')throw 'detached specified state';
parent.appendChild(target);style.fontSize='16px';if(saved.tabSize!=='20px')throw 'reattachment';
"#);
    let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());
    let a=layout.runs.iter().find(|r|r.text=="a").unwrap();let b=layout.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(b.x-a.x,20);
}
#[test]
fn inline_tab_size_variable_non_css_boundaries_survive_and_default(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
for(var edge of ['\u00a0','\u2003'])for(var leading of [false,true]){
var value=leading?edge+' var(--Tab)':'var(--Tab)'+edge;style.tabSize=value;
if(style.tabSize!==value||target.getAttribute('style').indexOf(value)<0||saved.tabSize!=='40px')throw 'variable token loss or native invalid fallback';
}
style.tabSize='var(--Tab)';if(saved.tabSize!=='3')throw 'clean variable control';
"#);
}
#[test]
fn inline_tab_size_real_resource_refusals_preserve_dom_and_fresh_jobs_recover(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.tabSize='4';");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
    for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"tab-size","calc(1em + 3px)","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
    run(&mut d,&mut f,&mut p,"target.style.tabSize='calc(1em + 3px)';if(getComputedStyle(target).tabSize!=='19px')throw 'fresh recovery';");
}

#[test]
fn inline_tab_size_physical_literals_share_native_absolute_readback_and_geometry(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
for(var value of ['1IN','2.54CM','25.4MM','101.6Q']){
style.tabSize=value;if(style.tabSize!==value.toLowerCase()||Math.abs(+saved.tabSize.slice(0,-2)-96)>0.001)throw 'physical literal '+value;
style.fontSize='8px';if(Math.abs(+saved.tabSize.slice(0,-2)-96)>0.001)throw 'absolute font independence';
}
var before=target.getAttribute('style');for(var bad of ['-1in','1 in','1cm\u00a0']){style.tabSize=bad;if(target.getAttribute('style')!==before)throw 'invalid preservation';}
style.tabSize='var(--Physical)';document.getElementById('parent').style.setProperty('--Physical','0.5in');if(saved.tabSize!=='48px')throw 'physical variable';
style.tabSize='1in';style.fontSize='16px';if(saved.tabSize!=='96px')throw 'native pixel readback';
"#);
 let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());let a=layout.runs.iter().find(|r|r.text=="a").unwrap();let b=layout.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(b.x-a.x,96);
}

#[test]
fn inline_tab_size_physical_arithmetic_tracks_native_font_and_tab_geometry(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,saved=getComputedStyle(target);
style.tabSize='calc(1IN + 2px)';if(style.tabSize!=='calc(1in + 2px)'||saved.tabSize!=='98px')throw 'physical arithmetic';
style.tabSize='var(--Physical)';document.getElementById('parent').style.setProperty('--Physical','calc(1in + 1em)');
style.fontSize='16px';if(saved.tabSize!=='112px')throw 'mixed native font';style.fontSize='8px';if(saved.tabSize!=='104px')throw 'live font';
var before=target.getAttribute('style');for(var bad of ['calc(1in + 1)','calc(1in * 1cm)','calc(1in + 0%)','calc(1in / 0)']){style.tabSize=bad;if(target.getAttribute('style')!==before)throw 'invalid preservation';}
style.tabSize='calc(1in + 2px)';if(saved.tabSize!=='98px')throw 'final native pixels';
"#);
 let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());let a=layout.runs.iter().find(|r|r.text=="a").unwrap();let b=layout.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(b.x-a.x,98);
}
