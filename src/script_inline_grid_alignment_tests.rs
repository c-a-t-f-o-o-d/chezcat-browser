
//! Native grid inline-alignment declarations and live mutation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<html><head><style>html,body{margin:0;padding:0}#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;align-items:start;justify-items:start}#target{width:20px;height:20px}</style></head><body><div id=grid><div id=target>Ao</div></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn native_grid_alignment_original_membership(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var style=document.getElementById('target').style;if(!('justifyItems' in style)||!('justify-items' in style)||!('justifySelf' in style)||!('justify-self' in style)||typeof style.justifyItems!=='string'||typeof style.justifySelf!=='string')throw 'native longhand registration';"#);}
#[test]
fn native_grid_alignment_original_method_mutation_and_geometry(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var target=document.getElementById('target'),style=target.style;style.setProperty('justify-self','right');if(style.getPropertyValue('justify-self')!=='right'||target.getAttribute('style').indexOf('justify-self')<0||style.length!==1||style[0]!=='justify-self')throw 'native longhand method mutation';"#);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());assert_eq!(layout.border_rects[n].unwrap().x,80);}

#[test]
fn native_grid_alignment_literals_css_wide_and_unavailable_grammar(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
for(var property of ['justify-items','justify-self']){for(var value of ['normal','stretch','start','center','end','left','right','self-start','self-end','flex-start','flex-end','safe center','unsafe right','first baseline','baseline last','inherit','initial','unset','revert','revert-layer']){style.setProperty(property,value.toUpperCase());if(style.getPropertyValue(property)!==value)throw 'specified grammar '+property+'/'+value;}}
style.justifyItems=' LEGACY  RIGHT ';if(style.justifyItems!=='legacy right')throw 'recognized unavailable items';
style.justifySelf=' SAFE  NORMAL ';if(style.justifySelf!=='safe normal')throw 'self normal';style.justifySelf='AUTO';if(style.justifySelf!=='auto')throw 'computed auto spelling';
style.justifyItems='center';style.justifySelf='end';
"#);
}
#[test]
fn native_grid_alignment_invalid_and_priority_preserve_raw_source(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;style.justifyItems='center';style.justifySelf='right';var before=target.getAttribute('style');
for(var bad of ['auto','safe normal','unsafe normal','safe stretch','safe baseline','center extra','safe safe center','center\u00a0']){style.justifyItems=bad;if(target.getAttribute('style')!==before)throw 'invalid items '+bad;}
for(var bad of ['legacy','legacy right','safe auto','safe stretch','unsafe baseline','center extra','center\u00a0']){style.justifySelf=bad;if(target.getAttribute('style')!==before)throw 'invalid self '+bad;}
style.setProperty('justify-self','end','invalid');if(target.getAttribute('style')!==before)throw 'priority mutation';
style.setProperty('JUSTIFY-SELF','END','IMPORTANT');if(style.justifySelf!=='end'||target.getAttribute('style').indexOf('!important')<0)throw 'priority method';
"#);
}
#[test]
fn native_grid_alignment_winners_text_indices_removal_and_stale_reads(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style;
style.cssText='color:red;JUSTIFY-ITEMS: CENTER !important;justify-items:end;justify-items:auto;JUSTIFY-SELF: RIGHT;justify-self:legacy';
if(style.justifyItems!=='center'||style.justifySelf!=='right'||style.length!==3||style.item(1)!=='justify-items'||style[2]!=='justify-self'||style.cssText.indexOf('!important')<0)throw 'parsed text and index';
target.setAttribute('style','color:red;JUSTIFY-ITEMS:END!important;justify-items:auto;JUSTIFY-SELF:safe center;justify-self:bad');
if(target.getAttribute('style')!=='color:red;JUSTIFY-ITEMS:END!important;justify-items:auto;JUSTIFY-SELF:safe center;justify-self:bad')throw 'raw source must be preserved';
if(style.justifyItems!=='end'||style.justifySelf!=='safe center'||style.length!==3||style[1]!=='justify-items')throw 'raw winning read';
if(style.removeProperty('JUSTIFY-SELF')!=='safe center'||style.justifySelf!==''||style.length!==2)throw 'remove native self';
style.justifyItems='';if(style.justifyItems!==''||style.length!==1||style[0]!=='color')throw 'empty setter remove';
"#);
}
#[test]
fn native_grid_alignment_variables_inheritance_and_real_layout_mutation(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var grid=document.getElementById('grid'),target=document.getElementById('target'),style=target.style;grid.style.justifyItems='right';grid.style.setProperty('--Edge','center');style.justifySelf='var(--Edge)';
if(style.justifySelf!=='var(--Edge)'||target.getAttribute('style').indexOf('--Edge')<0)throw 'case sensitive variable specified';
"#);
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let x=|d:&Document|crate::layout::build_viewport(d,640,480,1.0,&HashMap::new(),&HashMap::new()).border_rects[n].unwrap().x;assert_eq!(x(&d),40);
 run(&mut d,&mut f,&mut p,"grid.style.setProperty('--Edge','end');");assert_eq!(x(&d),80);
 run(&mut d,&mut f,&mut p,"style.justifySelf='auto';");assert_eq!(x(&d),80);
 run(&mut d,&mut f,&mut p,"style.justifySelf='var(--edge)';if(style.justifySelf!=='var(--edge)')throw 'missing variable token';");assert_eq!(x(&d),80);
 run(&mut d,&mut f,&mut p,"grid.style.justifySelf='center';style.justifySelf='inherit';");assert_eq!(x(&d),40);
 run(&mut d,&mut f,&mut p,"style.justifySelf='initial';grid.style.justifyItems='start';");assert_eq!(x(&d),0);
}
#[test]
fn native_grid_alignment_native_alias_ownership_and_strict_setters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
'use strict';var target=document.getElementById('target'),style=target.style;
for(var name of ['justifyItems','justify-items','justifySelf','justify-self']){if(!(name in style)||Object.hasOwn(style,name))throw 'inherited native attribute '+name;}
style.justifyItems='center';style['justify-self']='right';if(style['justify-items']!=='center'||style.justifySelf!=='right'||target.getAttribute('style').indexOf('justify-self:right')<0)throw 'strict native writes';
style.justifySelf=null;if(style.justifySelf!==''||target.getAttribute('style').indexOf('justify-self')>=0)throw 'legacy null setter';
if('JustifySelf' in style||typeof style.JustifyItems!=='undefined')throw 'case sensitive member names';
"#);
}
#[test]
fn native_grid_alignment_real_budget_refusals_keep_attributes_and_recover(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.justifySelf='center';");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for operation in [0,1,2,3,4]{for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=match operation{0=>bridge.set_style(n,"justify-self","safe end",""),1=>bridge.get_style(n,"justify-self").map(|_|()),2=>bridge.set_css_text(n,"justify-items:end;justify-self:right"),3=>bridge.inline_keys(STYLE_BASE+n as u32,true).map(|_|()),_=>winner(&before,"justify-self",bridge.state).map(|_|())};assert!(result.is_err(),"operation{operation} copies{copies}");assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}}
 run(&mut d,&mut f,&mut p,"target.style.justifySelf='right';if(target.style.justifySelf!=='right')throw 'fresh job recovery';");
}
#[test]
fn native_grid_alignment_links_controls_and_detached_native_values(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var grid=document.getElementById('grid');grid.innerHTML='<a id="link" href="native-grid-link" style="width:20px;height:20px">Ao</a><input id="control" style="width:20px" value="kept">';
var link=document.getElementById('link'),control=document.getElementById('control');link.style.justifySelf='right';control.style.justifySelf='center';
var detached=document.createElement('div');detached.style.justifyItems='center';detached.style.justifySelf='auto';if(detached.style.justifyItems!=='center'||detached.style.justifySelf!=='auto')throw 'detached values';
"#);
 let layout=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());let link=layout.runs.iter().find(|r|r.link.is_some()).unwrap();assert!(link.x>=80);assert_eq!(layout.link_at(link.x+1,link.y+1),Some("native-grid-link"));let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("control")).unwrap();let c=layout.controls.iter().find(|c|c.node==n).unwrap();assert!(c.x>0);assert_eq!(layout.control_at(c.x+1,c.y+1),Some(n));
}

#[test]
fn native_grid_alignment_css_whitespace_and_vertical_tab_boundaries(){
 assert!(!'\u{b}'.is_ascii_whitespace());
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style;");
 for property in ["justify-items","justify-self"] {
  for bad in [r"'safe\u000bright'",r"'\u000bright'",r"'right\u000b'"] {
   run(&mut d,&mut f,&mut p,&format!("var property='{property}';style.cssText=property+':center';var before=target.getAttribute('style');"));
   let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;
   // A vertical tab is not CSS white space, so each value is invalid.
   for operation in [format!("style.setProperty(property,{bad});"),format!("style.{}={bad};",if property=="justify-items"{"justifyItems"}else{"justifySelf"})] {
    run(&mut d,&mut f,&mut p,&operation);assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);
   }
   run(&mut d,&mut f,&mut p,&format!("target.setAttribute('style',property+':center;'+property+':'+{bad});if(style.getPropertyValue(property)!=='center'||style.length!==1)throw 'attribute text keeps the valid declaration';"));
   run(&mut d,&mut f,&mut p,&format!("style.cssText=property+':center;'+property+':'+{bad};if(style.getPropertyValue(property)!=='center'||style.length!==1)throw 'invalid text control';"));
   // Existing authored attribute input must not turn a malformed later value into a winner.
   let raw=match bad {r"'safe\u000bright'"=>"safe\u{b}right",r"'\u000bright'"=>"\u{b}right",_=>"right\u{b}"};
   let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value=format!("{property}:center;{property}:{raw}").into();
   run(&mut d,&mut f,&mut p,"if(style.getPropertyValue(property)!=='center'||style.length!==1||style.cssText.indexOf('center')<0)throw 'authored invalid control winner';");
  }
  run(&mut d,&mut f,&mut p,r#"
style.cssText=property+':center;'+property+':right\u000b!important';if(style.getPropertyValue(property)!=='center')throw 'invalid priority value whitespace';
for(var ws of [' ','\t','\n','\r','\f']){style.setProperty(property,ws+'safe'+ws+'right'+ws,'important');if(style.getPropertyValue(property)!=='safe right'||style.cssText.indexOf('!important')<0)throw 'valid CSS whitespace';}
style.cssText=property+':center;'+property+'\u000b:right';if(style.getPropertyValue(property)!=='center')throw 'invalid property name control';
"#);
 }
}
