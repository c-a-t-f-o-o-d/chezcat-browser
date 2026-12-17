//! Same-SELECT choice reclassification with genuine native state and physical hooks.
use super::*;
fn fixture(markup:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<!doctype html><body><form id=f>{markup}<input id=neighbor value=seed></form>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(*n,c.value.text(),c.caption.clone(),c.owner,c.disabled,c.dirty_value,format!("{:?}",c.select))).collect::<Vec<_>>())}
const SELECT:&str="<select id=s name=choice><optgroup id=g label=Primary><option id=a value=a>Alpha</option><option id=b value=b selected>Beta</option></optgroup><optgroup id=h label=Unavailable disabled><option id=z value=z>Zed</option></optgroup></select>";
const SETUP:&str="var s=document.getElementById('s'),g=document.getElementById('g'),h=document.getElementById('h'),a=document.getElementById('a'),b=document.getElementById('b'),z=document.getElementById('z'),options=s.options,selected=s.selectedOptions;";
#[test]
fn reclassification_complete_category_management_keeps_live_native_identity(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"if(h.insertBefore(b,z)!==b||b.parentNode!==h||s.value!=='b'||s.selectedIndex!==1||selected[0]!==b)throw 'group transfer';h.appendChild(a);if(s.selectedIndex!==0||options[0]!==b||options[2]!==a)throw 'other group';s.insertBefore(b,g);if(options[0]!==b||b.parentNode!==s||s.value!=='b'||s.selectedIndex!==0)throw 'promote';g.appendChild(b);g.insertBefore(a,b);if(options[0]!==a||options[1]!==b||options[2]!==z||s.selectedIndex!==1||options!==s.options||selected!==s.selectedOptions||selected[0]!==b||!a.isConnected||!b.defaultSelected||b.getAttribute('selected')!=='')throw 'restore';s.value='a';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b||s.selectedIndex!==1||document.getElementById('neighbor').value!=='seed')throw 'reset';");
 let s=id(&d,"s");let g=id(&d,"g");let h=id(&d,"h");let c=&f.controls[&s];let state=c.select.as_ref().unwrap();assert_eq!(c.owner,Some(id(&d,"f")));assert_eq!(c.caption,"Beta");assert_eq!(state.options.len(),3);assert_eq!(state.options[0].group,Some(g));assert_eq!(state.options[1].group,Some(g));assert_eq!(state.options[2].group,Some(h));assert!(!state.options[1].disabled);assert!(state.options[2].disabled);
}
#[test]
fn reclassification_preserves_dirty_defaults_empty_selection_and_recomputes_disabledness(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"a.selected=true;h.appendChild(a);if(s.value!=='a'||selected[0]!==a||s.selectedIndex!==2||!a.selected||!b.defaultSelected||b.selected)throw 'dirty choice';");let s=id(&d,"s");let state=f.controls[&s].select.as_ref().unwrap();assert!(state.options[2].disabled&&state.options[2].dirty_selected);assert_eq!(state.options[2].group,Some(id(&d,"h")));
 run(&mut d,&mut f,&mut p,"s.selectedIndex=-1;s.appendChild(a);g.insertBefore(a,b);if(s.selectedIndex!==-1||s.value!==''||selected.length||a.selected||b.selected)throw 'empty transfer';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b||s.selectedIndex!==1)throw 'authored reset';");assert!(!f.controls[&s].select.as_ref().unwrap().options[0].disabled);
}
#[test]
fn reclassification_detached_native_groups_connect_with_their_real_owner(){
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,"var s=document.createElement('select'),g=document.createElement('optgroup'),h=document.createElement('optgroup'),a=document.createElement('option'),b=document.createElement('option');a.textContent='Alpha';b.textContent='Beta';g.appendChild(a);s.appendChild(g);s.appendChild(h);s.appendChild(b);var selected=s.selectedOptions,options=s.options;b.selected=true;h.appendChild(b);g.insertBefore(b,a);s.appendChild(a);if(s.value!=='Beta'||selected[0]!==b||options[0]!==b||options[1]!==a||s.isConnected||a.isConnected)throw 'detached transfer';document.getElementById('f').appendChild(s);if(!a.isConnected||!b.isConnected||s.form!==document.getElementById('f')||selected!==s.selectedOptions||options!==s.options)throw 'native connection';");assert_eq!(f.controls.values().filter(|c|c.select.is_some()).count(),1);
}
#[test]
fn reclassification_observers_ranges_and_silent_selection_follow_both_edges(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});var r=new Range();r.selectNodeContents(b);h.insertBefore(b,z);var records=watch.takeRecords();if(records.length!==2||records[0].target!==g||records[0].removedNodes[0]!==b||records[1].target!==h||records[1].addedNodes[0]!==b||records[1].nextSibling!==z||r.startContainer!==g||r.endContainer!==g||r.startOffset!==1||r.endOffset!==1||events||selected[0]!==b)throw 'physical transfer hooks';");assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
}
#[test]
fn reclassification_budget_refusal_is_atomic_and_funded_retry_recovers(){
 for (setup,operation)in [("","h.appendChild(b);"),("","s.insertBefore(b,g);"),("s.insertBefore(b,g);","h.insertBefore(b,z);")]{for mode in 0..4{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);if !setup.is_empty(){run(&mut d,&mut f,&mut p,setup);}run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});");p.state.rebuild(&d).unwrap();let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{setup}/{operation}/{mode}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=limit;p.state.execution_deadline=None;run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length)throw 'refusal silence';");run(&mut d,&mut f,&mut p,operation);
 }}
}
#[test]
fn reclassification_cross_select_complex_foreign_and_model_guards_remain_atomic(){
 for (markup,setup,operation)in [
  (format!("{SELECT}<select id=other><optgroup id=foreign><option>X</option></optgroup></select>"),"","document.getElementById('foreign').appendChild(b);"),
  (SELECT.to_string(),"","document.getElementById('f').appendChild(b);"),
  (SELECT.to_string(),"var x=document.createElement('optgroup');","g.appendChild(x);"),
  (SELECT.to_string(),"var x=document.createElementNS('urn:foreign','option');","h.appendChild(x);"),
  (SELECT.replace(">Beta</option>",">Beta<!--complex--></option>"),"","h.appendChild(b);"),
  (SELECT.replace("id=s name=choice","id=s name=choice multiple"),"","h.appendChild(b);"),
  (SELECT.replace("id=s name=choice","id=s name=choice size=3"),"","s.appendChild(b);")
 ]{let(mut d,mut f,mut p)=fixture(&markup);run(&mut d,&mut f,&mut p,if markup.contains("multiple")||markup.contains("size=3"){"var s=document.getElementById('s'),g=document.getElementById('g'),h=document.getElementById('h'),b=document.getElementById('b');"}else{SETUP});if !setup.is_empty(){run(&mut d,&mut f,&mut p,setup);}let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);}
}
#[test]
fn reclassification_native_identity_and_invalid_joint_projections_refuse(){
 let(mut d,mut f,mut p)=fixture(SELECT);let s=id(&d,"s");let g=id(&d,"g");let h=id(&d,"h");let b=id(&d,"b");let a=id(&d,"a");let z=id(&d,"z");assert!(f.prepare_select_option_reparent(&d,s,h,g,b,&[b,z,b]).is_err());assert!(f.prepare_select_option_reparent(&d,s,h,h,b,&[b,z]).is_err());assert!(f.prepare_select_option_reparent(&d,s,g,h,b,&[a,b]).is_err());run(&mut d,&mut f,&mut p,SETUP);f.controls.get_mut(&s).unwrap().select.as_mut().unwrap().options[1].group=None;let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("h.appendChild(b);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
}
#[test]
fn reclassification_at_native_capacity_moves_without_duplicate_or_option_growth(){
 let markup=format!("<select id=s><optgroup id=g label=Full>{}</optgroup><optgroup id=h label=Empty disabled></optgroup></select>","<option value=x>X</option><!--anchor-->".repeat(forms::MAX_SELECT_OPTIONS));let(mut d,mut f,mut p)=fixture(&markup);let s=id(&d,"s");let g=id(&d,"g");let h=id(&d,"h");let child=d.nodes[g].children[0];let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let plan=bridge.prepare_select_option_change(h,child,"appendChild",None).unwrap().unwrap();let state=plan.additions[&s].select.as_ref().unwrap();assert_eq!(state.options.len(),forms::MAX_SELECT_OPTIONS);assert_eq!(state.options.last().unwrap().group,Some(h));assert!(state.options.last().unwrap().disabled);assert_eq!(bridge.doc.nodes[g].children[0],child);assert_eq!(bridge.forms.controls[&s].select.as_ref().unwrap().options.len(),forms::MAX_SELECT_OPTIONS);
}
