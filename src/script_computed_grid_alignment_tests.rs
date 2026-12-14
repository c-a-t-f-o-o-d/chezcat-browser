//! Live computed grid inline-alignment values.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<html><head><style>#parent{justify-items:right;justify-self:left;--Side:unsafe flex-end}#target{justify-items:safe self-start;justify-self:var(--Side)}</style></head><body><div id=parent><div id=target></div><div id=other></div></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_grid_alignment_original_membership(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var computed=getComputedStyle(document.getElementById('target'));if(!('justifyItems' in computed)||!('justifySelf' in computed)||!('justify-items' in computed)||!('justify-self' in computed))throw 'missing computed alignment attributes';");}
#[test]
fn computed_grid_alignment_original_cascade_values(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var computed=getComputedStyle(document.getElementById('target'));if(computed.getPropertyValue('justify-items')!=='safe self-start'||computed.getPropertyValue('justify-self')!=='unsafe flex-end')throw 'missing actual computed alignment';");}

#[test]
fn computed_grid_alignment_supported_keyword_distinctions_and_strict_aliases(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,computed=getComputedStyle(target);
if(computed===getComputedStyle(target)||'JustifySelf' in computed||'justifyself' in computed||'JUSTIFY-SELF' in computed)throw 'native computed identity or strict attributes';
for(var property of ['justify-items','justify-self']){
 for(var word of ['normal','stretch','start','center','end','left','right','self-start','self-end','flex-start','flex-end']){
  style.setProperty(property,word.toUpperCase());if(computed[property]!==word||computed.getPropertyValue(property.toUpperCase())!==word)throw 'computed word '+property+'/'+word;
 }
 for(var mode of ['safe','unsafe'])for(var word of ['start','center','end','left','right','self-start','self-end','flex-start','flex-end']){
  style.setProperty(property,mode+' '+word.toUpperCase());if(computed[property]!==mode+' '+word)throw 'explicit policy '+property+'/'+word;
 }
}
style.justifySelf='auto';if(computed.justifySelf!=='auto')throw 'auto resolved to used parent';
for(var mode of ['safe','unsafe']){style.justifySelf=mode+' normal';if(computed.justifySelf!==mode+' normal')throw 'self normal policy';}
if(Object.hasOwn(computed,'justifyItems')||Object.hasOwn(computed,'justify-self'))throw 'computed attribute own property';
"#);
}

#[test]
fn computed_grid_alignment_live_defaulting_inheritance_rollback_and_variables(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),style=target.style,computed=getComputedStyle(target),other=getComputedStyle(document.getElementById('other'));
if(other.justifyItems!=='normal'||other.justifySelf!=='auto')throw 'not inherited defaults';
style.justifyItems='inherit';style.justifySelf='inherit';if(computed.justifyItems!=='right'||computed.justifySelf!=='left')throw 'explicit inheritance';
for(var keyword of ['initial','unset','revert']){style.justifyItems=keyword;style.justifySelf=keyword;if(computed.justifyItems!=='normal'||computed.justifySelf!=='auto')throw 'reset '+keyword;}
style.justifyItems='revert-layer';style.justifySelf='revert-layer';if(computed.justifyItems!=='safe self-start'||computed.justifySelf!=='unsafe flex-end')throw 'inline rollback';
parent.style.setProperty('--Side','safe right');if(computed.justifySelf!=='safe right')throw 'live custom variable';
style.justifyItems='var(--missing)';style.justifySelf='var(--missing)';if(computed.justifyItems!=='normal'||computed.justifySelf!=='auto')throw 'invalid substitution reset';
style.setProperty('justify-self','left','important');style.setProperty('justify-self','right','bad');if(computed.justifySelf!=='left')throw 'invalid priority mutation';
style.removeProperty('justify-self');if(computed.justifySelf!=='safe right')throw 'live removal';
target.className='changed';parent.style.setProperty('--Side','flex-start');if(computed.justifySelf!=='flex-start')throw 'current cascade';
"#);
}

#[test]
fn computed_grid_alignment_readonly_conversion_owner_and_observation(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),style=target.style,computed=getComputedStyle(target),calls=0;
var observer=new MutationObserver(function(){});observer.observe(target,{attributes:true});var before=target.getAttribute('style');
if(computed.getPropertyValue({toString:function(){calls++;return 'JUSTIFY-SELF';}},{toString:function(){throw 'extra';}})!=='unsafe flex-end'||calls!==1)throw 'CSSOMString conversion';
if(computed.getPropertyPriority('justify-self')!=='')throw 'computed priority';
"#);
 for source in ["computed.justifySelf='right';","computed['justify-items']='left';","computed.setProperty('justify-self','right');","computed.removeProperty('justify-items');","computed.getPropertyValue.call({},'justify-self');","computed.getPropertyValue(Symbol('name'));"]{assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1,"{source}");}
 run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||observer.takeRecords().length!==0||computed.justifySelf!=='unsafe flex-end')throw 'computed query mutation';");
}

#[test]
fn computed_grid_alignment_detached_reconnected_and_hidden(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=target.parentNode,computed=getComputedStyle(target);
target.style.justifySelf='safe right';parent.removeChild(target);if(computed.justifySelf!==''||computed['justify-items']!==''||computed.getPropertyValue('JUSTIFY-SELF')!=='')throw 'detached declaration';
parent.appendChild(target);if(computed.justifySelf!=='safe right')throw 'reconnected declaration';
target.style.display='none';if(computed.justifySelf!=='safe right')throw 'computed value requires visible layout';
target.style.display='contents';if(computed.justifySelf!=='safe right')throw 'computed value requires own box';
"#);
}

#[test]
fn computed_grid_alignment_unsupported_winners_are_unavailable_then_recover(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),style=target.style,computed=getComputedStyle(target);");
 for(property,values)in[("justify-items",vec!["baseline","first baseline","last baseline","legacy","legacy right"]),("justify-self",vec!["baseline","first baseline","last baseline"]) ]{
  for value in values{
   run(&mut d,&mut f,&mut p,&format!("style.setProperty('{property}','{value}');"));
   assert_eq!(p.console_eval(&mut d,&mut f,&format!("computed.getPropertyValue('{property}');")).errors,1,"{property}:{value} must not fabricate a supported computed keyword");
   run(&mut d,&mut f,&mut p,&format!("style.setProperty('{property}','right');if(computed.getPropertyValue('{property}')!=='right')throw 'available winner recovery';"));
  }
 }
}

#[test]
fn computed_grid_alignment_snapshot_matches_renderer_and_retains_immutable_fields(){
 let mut d=crate::html::parse("<div id=target style='justify-items:safe self-start;justify-self:auto'></div>");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
 let out=crate::css::compute_with_environment_and_properties(&d,&HashMap::new(),None,None);let old=out.computed_properties.read_presentation(n).unwrap().unwrap();assert_eq!(old.justify_items,out.styles[n].justify_items);assert_eq!(old.justify_self,out.styles[n].justify_self);assert_eq!(old.justify_self.as_css(),Some("auto"));
 let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="justify-items:unsafe flex-end;justify-self:right".into();
 let fresh=crate::css::compute_with_environment_and_properties(&d,&HashMap::new(),None,None);let value=fresh.computed_properties.read_presentation(n).unwrap().unwrap();assert_eq!(value.justify_items.as_css(),Some("unsafe flex-end"));assert_eq!(value.justify_self.as_css(),Some("right"));assert_eq!(old.justify_items.as_css(),Some("safe self-start"));
}

#[test]
fn computed_grid_alignment_exact_serialization_copy_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();p.begin_job();
 let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let Value::Host(handle)=bridge.create_computed_style(&[Value::Host(node_handle(n))]).unwrap()else{panic!("genuine computed declaration")};
 assert!(matches!(bridge.computed_style_get(handle,"justifySelf").unwrap(),Value::String(v)if v=="unsafe flex-end"));let before=bridge.doc.attr(n,"style").map(str::to_owned);let commits=bridge.state.dom_commits;
 bridge.state.copy_work="unsafe flex-end".len()-1;assert!(bridge.computed_style_get(handle,"justifySelf").is_err());assert_eq!(bridge.doc.attr(n,"style"),before.as_deref());assert_eq!(bridge.state.dom_commits,commits);
 bridge.state.copy_work="unsafe flex-end".len();assert!(matches!(bridge.computed_style_get(handle,"justifySelf").unwrap(),Value::String(v)if v=="unsafe flex-end"));assert_eq!(bridge.state.copy_work,0);
 bridge.state.copy_work=10000;bridge.state.host_work=0;assert!(bridge.computed_style_get(handle,"justifySelf").is_err());assert_eq!(bridge.state.dom_commits,commits);
}
