//! Real native category list transactions, identity and atomic refusals.
use super::*;
fn fixture(markup:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<!doctype html><body><form id=f>{markup}<input id=neighbor value=seed></form>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(*n,c.value.text(),c.caption.clone(),c.owner,c.disabled,c.dirty_value,format!("{:?}",c.select))).collect::<Vec<_>>())}
const SELECT:&str="<select id=s name=choice><optgroup id=g label=Primary><option id=a value=a>Alpha</option><option id=b value=b selected>Beta</option></optgroup><optgroup id=h label=Other disabled><option id=z value=z>Zed</option></optgroup></select>";
const SETUP:&str="var s=document.getElementById('s'),g=document.getElementById('g'),h=document.getElementById('h'),a=document.getElementById('a'),b=document.getElementById('b'),options=s.options,selected=s.selectedOptions,c=document.createElement('option');c.textContent='Gamma';c.value='c';";

#[test]
fn group_update_add_reorder_remove_retains_native_identity_and_live_views(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"g.appendChild(c);if(options.length!==4||options[2]!==c||s.value!=='b'||s.selectedIndex!==1||selected[0]!==b||!c.isConnected||c.parentNode!==g)throw 'group add';g.insertBefore(c,a);if(options[0]!==c||s.selectedIndex!==2||selected[0]!==b)throw 'group reorder';g.removeChild(a);if(options.length!==3||s.selectedIndex!==1||c.nextSibling!==b||a.isConnected||a.parentNode!==null||options!==s.options||selected!==s.selectedOptions)throw 'group remove';s.value='c';c.firstChild.data='Renamed';if(s.value!=='c'||selected[0]!==c||s.selectedIndex!==0||document.getElementById('neighbor').value!=='seed')throw 'after list';");
 let s=id(&d,"s");let g=id(&d,"g");let h=id(&d,"h");let control=&f.controls[&s];let state=control.select.as_ref().unwrap();assert_eq!(control.caption,"Renamed");assert_eq!(control.owner,Some(id(&d,"f")));assert_eq!(state.options.len(),3);assert_eq!(state.options[0].group,Some(g));assert_eq!(state.options[1].group,Some(g));assert_eq!(state.options[2].group,Some(h));assert!(state.options[2].disabled);assert!(matches!(&state.rows[0],forms::SelectRow::Group{node,label}if *node==g&&label=="Primary"));
}

#[test]
fn group_update_dirty_defaults_empty_selection_and_reset_survive_moves(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"a.selected=true;g.appendChild(a);if(s.value!=='a'||s.selectedIndex!==1||selected[0]!==a||!b.defaultSelected||b.selected)throw 'dirty move';s.selectedIndex=-1;g.insertBefore(a,b);if(s.selectedIndex!==-1||selected.length||a.selected||b.selected)throw 'empty move';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b||s.selectedIndex!==1)throw 'reset';c.defaultSelected=true;g.insertBefore(c,a);if(s.value!=='b'||selected[0]!==b||s.selectedIndex!==2||!c.defaultSelected)throw 'existing later selection';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b)throw 'last authored default';");
}

#[test]
fn group_update_removal_normalizes_selection_and_preserves_empty_group_row(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"g.removeChild(b);if(s.value!=='a'||selected[0]!==a||s.selectedIndex!==0||options.length!==2)throw 'remove selected';g.removeChild(a);if(s.selectedIndex!==-1||s.value!==''||selected.length||options.length!==1||g.firstChild!==null)throw 'empty category';g.appendChild(c);if(s.value!=='c'||selected[0]!==c||s.selectedIndex!==0||!c.isConnected)throw 'refill category';");assert_eq!(f.controls[&id(&d,"s")].caption,"Gamma");
}

#[test]
fn group_update_observers_ranges_and_script_events_follow_physical_edges(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});var r=new Range();r.selectNodeContents(b);g.appendChild(b);var records=watch.takeRecords();if(records.length!==2||records[0].target!==g||records[0].removedNodes[0]!==b||records[1].target!==g||records[1].addedNodes[0]!==b||r.startContainer!==g||r.endContainer!==g||r.startOffset!==1||r.endOffset!==1||events||selected[0]!==b)throw 'group move hooks';g.insertBefore(c,a);records=watch.takeRecords();if(records.length!==1||records[0].addedNodes[0]!==c||records[0].nextSibling!==a)throw 'group insert hook';g.removeChild(c);records=watch.takeRecords();if(records.length!==1||records[0].removedNodes[0]!==c||events)throw 'group remove hook';");assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
}

#[test]
fn group_update_detached_native_owner_and_disabled_category_remain_real(){
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,"var s=document.createElement('select'),g=document.createElement('optgroup'),a=document.createElement('option'),b=document.createElement('option');g.setAttribute('label','Disabled');g.setAttribute('disabled','');a.textContent='Alpha';g.appendChild(a);s.appendChild(g);var options=s.options,selected=s.selectedOptions;b.textContent='Beta';g.appendChild(b);g.insertBefore(b,a);if(s.selectedIndex!==-1||selected.length||options[0]!==b||b.isConnected)throw 'disabled detached';document.getElementById('f').appendChild(s);if(!b.isConnected||!g.isConnected||s.form!==document.getElementById('f')||options!==s.options||selected!==s.selectedOptions)throw 'whole connection';g.removeChild(a);if(options.length!==1||options[0]!==b)throw 'connected disabled removal';");let control=f.controls.values().find(|c|c.select.is_some()).unwrap();assert!(control.select.as_ref().unwrap().options[0].disabled);
}

#[test]
fn group_update_budget_refusals_are_atomic_and_funded_retry_recovers(){
 for operation in ["g.appendChild(c);","g.insertBefore(b,a);","g.removeChild(b);"]{for mode in 0..4{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});");p.state.rebuild(&d).unwrap();let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation}/{mode}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=limit;p.state.execution_deadline=None;run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length)throw 'refusal silence';");run(&mut d,&mut f,&mut p,operation);
 }}
}

#[test]
fn group_update_cross_parent_foreign_resource_complex_and_model_guards_are_atomic(){
 for (markup,setup,operation)in [
  (SELECT.to_string(),"","h.appendChild(b);"),
  (SELECT.to_string(),"","s.appendChild(b);"),
  (SELECT.to_string(),"var x=document.createElement('optgroup');","g.appendChild(x);"),
  (SELECT.to_string(),"var x=document.createElementNS('urn:foreign','option');","g.appendChild(x);"),
  (SELECT.replace(">Alpha</option>",">Alpha<!--complex--></option>"),"","g.appendChild(c);"),
  (SELECT.to_string(),"var x=document.createElement('script');","g.appendChild(x);"),
  (SELECT.replace("id=s name=choice","id=s name=choice multiple"),"","g.appendChild(c);"),
  (SELECT.replace("id=s name=choice","id=s name=choice size=3"),"","g.appendChild(c);")
 ]{
  let(mut d,mut f,mut p)=fixture(&markup);let setup_base=if markup.contains("multiple")||markup.contains("size=3"){SETUP.replace(",options=s.options,selected=s.selectedOptions","")}else{SETUP.into()};run(&mut d,&mut f,&mut p,&setup_base);if !setup.is_empty(){run(&mut d,&mut f,&mut p,setup);}let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
 }
}

#[test]
fn group_update_native_group_identity_mismatch_refuses_before_commit(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);let s=id(&d,"s");f.controls.get_mut(&s).unwrap().select.as_mut().unwrap().options[0].group=None;let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("g.appendChild(c);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
}

#[test]
fn group_update_capacity_move_and_projection_shape_do_not_duplicate_native_choices(){
 let markup=format!("<select id=s><optgroup id=g label=Full>{}</optgroup></select>","<option value=x>X</option><!--anchor-->".repeat(forms::MAX_SELECT_OPTIONS));
 let(mut d,mut f,mut p)=fixture(&markup);let s=id(&d,"s");let g=id(&d,"g");let child=d.nodes[g].children[0];
 let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let plan=bridge.prepare_select_option_change(g,child,"appendChild",None).unwrap().unwrap();assert_eq!(plan.additions[&s].select.as_ref().unwrap().options.len(),forms::MAX_SELECT_OPTIONS);
 let mut bad=bridge.doc.nodes[g].children.clone();bad.rotate_left(2);bad.swap(2,4);assert!(bridge.forms.prepare_select_group_option_change(bridge.doc,s,g,child,&bad).is_err());let mut duplicate=bridge.doc.nodes[g].children.clone();duplicate[2]=child;assert!(bridge.forms.prepare_select_group_option_change(bridge.doc,s,g,child,&duplicate).is_err());
 run(&mut d,&mut f,&mut p,"var g=document.getElementById('g'),c=document.createElement('option');c.textContent='extra';");let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("g.appendChild(c);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
}
