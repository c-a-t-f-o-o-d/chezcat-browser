//! Category lifecycle transactions keep the native model on the physical DOM.
use super::*;
fn fixture(markup:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<!doctype html><body><form id=f>{markup}<input id=neighbor value=seed></form>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(*n,c.value.text(),c.caption.clone(),c.owner,c.disabled,c.dirty_value,format!("{:?}",c.select))).collect::<Vec<_>>())}
const SELECT:&str="<select id=s name=choice><optgroup id=g label=Primary><option id=a value=a>Alpha</option><option id=b value=b selected>Beta</option></optgroup><!--anchor--><optgroup id=h label=Other><option id=z value=z>Zed</option></optgroup></select>";
const SETUP:&str="var s=document.getElementById('s'),g=document.getElementById('g'),h=document.getElementById('h'),a=document.getElementById('a'),b=document.getElementById('b'),z=document.getElementById('z'),options=s.options,selected=s.selectedOptions,c=document.createElement('optgroup');c.setAttribute('label','Loading');";

#[test]
fn group_structure_empty_admission_population_reorder_and_removal_use_live_native_state(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"s.insertBefore(c,h);if(options.length!==3||s.children.length!==3||selected[0]!==b||s.selectedIndex!==1||!c.isConnected)throw 'empty admission';var x=document.createElement('option');x.textContent='Loaded';x.value='x';c.appendChild(x);s.insertBefore(c,g);if(options[0]!==x||s.selectedIndex!==2||selected[0]!==b||options!==s.options||selected!==s.selectedOptions)throw 'category move';s.value='x';s.removeChild(g);if(options.length!==2||selected[0]!==x||s.selectedIndex!==0||a.isConnected||b.parentNode!==g||g.parentNode!==null)throw 'category removal';s.removeChild(c);if(options.length!==1||selected[0]!==z||s.value!=='z'||s.selectedIndex!==0||x.isConnected||document.getElementById('neighbor').value!=='seed')throw 'selected category removal';");
 let s=id(&d,"s");let control=&f.controls[&s];let state=control.select.as_ref().unwrap();assert_eq!(control.owner,Some(id(&d,"f")));assert_eq!(control.caption,"Zed");assert_eq!(state.options[0].group,Some(id(&d,"h")));assert_eq!(state.rows.len(),2);
}

#[test]
fn group_structure_empty_detached_owner_retains_rows_and_connects_then_empties(){
 let(mut d,mut f,mut p)=fixture("");let before=f.controls.len();run(&mut d,&mut f,&mut p,"var s=document.createElement('select'),g=document.createElement('optgroup');g.setAttribute('label','Waiting');g.setAttribute('disabled','');s.appendChild(g);var options=s.options,selected=s.selectedOptions;if(options.length||selected.length||s.selectedIndex!==-1||g.isConnected)throw 'empty native';document.getElementById('f').appendChild(s);if(!g.isConnected||s.form!==document.getElementById('f'))throw 'connect';");
 let control=f.controls.values().find(|c|c.select.is_some()).unwrap();let state=control.select.as_ref().unwrap();assert_eq!(state.rows.len(),1);assert!(matches!(&state.rows[0],forms::SelectRow::Group{label,..}if label=="Waiting"));assert_eq!(f.controls.len(),before+1);
 run(&mut d,&mut f,&mut p,"var x=document.createElement('option');x.textContent='Disabled';g.appendChild(x);if(s.selectedIndex!==-1||selected.length||options.length!==1||!x.isConnected)throw 'populate disabled';s.removeChild(g);if(options.length||selected.length||s.selectedIndex!==-1||g.isConnected||x.isConnected||options!==s.options||selected!==s.selectedOptions)throw 'remove last';");let control=f.controls.values().find(|c|c.select.is_some()).unwrap();assert!(control.select.as_ref().unwrap().rows.is_empty());assert_eq!(control.owner,Some(id(&d,"f")));
}

#[test]
fn group_structure_move_preserves_dirty_defaults_and_reset_and_fills_an_empty_selection(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"a.selected=true;s.appendChild(g);if(selected[0]!==a||s.value!=='a'||s.selectedIndex!==1||!b.defaultSelected||b.selected)throw 'dirty identity';s.selectedIndex=-1;s.insertBefore(g,h);if(selected[0]!==z||s.selectedIndex!==2||a.selected||b.selected)throw 'a list without a choice takes the first option that stays';document.getElementById('f').reset();if(selected[0]!==b||s.selectedIndex!==1)throw 'reset moved default';s.insertBefore(g,g);if(selected[0]!==b||g.parentNode!==s)throw 'self no-op';s.removeChild(h);if(selected[0]!==b||options.length!==2)throw 'unselected removal';s.removeChild(g);if(s.selectedIndex!==-1||options.length||selected.length||s.value!=='')throw 'empty control';");
}

#[test]
fn group_structure_physical_observers_ranges_connection_and_no_events(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});var r=new Range();r.selectNodeContents(b);s.appendChild(g);var records=watch.takeRecords();if(records.length!==2||records[0].target!==s||records[0].removedNodes[0]!==g||records[1].addedNodes[0]!==g||r.startContainer!==s||r.endContainer!==s||r.startOffset!==0||r.endOffset!==0||events||selected[0]!==b||!b.isConnected)throw 'physical move';s.insertBefore(c,h);records=watch.takeRecords();if(records.length!==1||records[0].addedNodes[0]!==c||records[0].nextSibling!==h)throw 'insert hook';s.removeChild(g);records=watch.takeRecords();if(records.length!==1||records[0].removedNodes[0]!==g||b.isConnected||events)throw 'remove hook';");assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
}

#[test]
fn group_structure_budget_refusals_are_atomic_with_funded_retry(){
 for operation in ["s.insertBefore(c,h);","s.appendChild(g);","s.removeChild(g);"]{for mode in 0..4{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});");p.state.rebuild(&d).unwrap();let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation}/{mode}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=limit;p.state.execution_deadline=None;run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length)throw 'refusal silence';");run(&mut d,&mut f,&mut p,operation);
 }}
}

#[test]
fn group_structure_foreign_groups_stay_out_and_other_content_moves(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"var x=document.createElementNS('urn:foreign','optgroup');");let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(x);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
 for (markup,operation)in [
  (SELECT.to_string(),"var x=document.createElement('select');x.appendChild(g);if(x.options.length!==2||x.value!=='b'||s.value!=='z'||options.length!==1)throw 'group of another list';"),
  (SELECT.to_string(),"var x=document.createElement('optgroup');c.appendChild(x);s.appendChild(c);if(s.lastChild!==c||options.length!==3||s.value!=='b')throw 'nested group';"),
  (SELECT.to_string(),"var x=document.createElement('script');c.appendChild(x);s.appendChild(c);if(x.parentNode!==c||options.length!==3||s.value!=='b')throw 'script in a group';"),
  (SELECT.replace(">Alpha</option>",">Alpha<!--complex--></option>"),"s.removeChild(g);if(options.length!==1||s.value!=='z'||!b.selected)throw 'option with a comment';"),
 ]{let(mut d,mut f,mut p)=fixture(&markup);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,operation);let s=id(&d,"s");assert_eq!(f.controls[&s].select.as_ref().unwrap().rows.iter().filter(|row|matches!(row,crate::forms::SelectRow::Group{..})).count(),d.nodes[s].children.iter().filter(|&&n|tag(&d,n)=="optgroup").count());}
 for (attribute,operation) in [("multiple","s.removeChild(g);if(g.parentNode!==null||!b.selected)throw 'group leaves a list box';"),("size=3","s.appendChild(c);if(s.lastChild!==c)throw 'group of a list box';")]{let(mut d,mut f,mut p)=fixture(&SELECT.replace("id=s name=choice",&format!("id=s name=choice {attribute}")));run(&mut d,&mut f,&mut p,&SETUP.replace(",options=s.options,selected=s.selectedOptions",""));let native=snapshot(&f);run(&mut d,&mut f,&mut p,operation);assert_eq!(snapshot(&f),native);}
}

#[test]
fn group_structure_follows_the_tree_and_not_an_older_list(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);let s=id(&d,"s");let g=id(&d,"g");
 // Whatever the list said before, its options come from the tree.
 f.controls.get_mut(&s).unwrap().select.as_mut().unwrap().options[0].group=None;run(&mut d,&mut f,&mut p,"s.removeChild(g);s.insertBefore(g,s.firstChild);");
 let state=f.controls[&s].select.as_ref().unwrap();let options:Vec<_>=state.options.iter().map(|o|o.node).collect();let mut expected=Vec::new();let mut stack=vec![s];while let Some(n)=stack.pop(){if tag(&d,n)=="option"{expected.push(n);}stack.extend(d.nodes[n].children.iter().rev().copied());}
 assert_eq!(options,expected);assert!(state.options.iter().all(|o|o.group==d.nodes.parent(o.node).filter(|&n|n!=s)));assert_eq!(state.options.iter().filter(|o|o.group==Some(g)).count(),d.nodes[g].children.iter().filter(|&&n|tag(&d,n)=="option").count());
}

#[test]
fn group_structure_row_and_option_capacity_are_checked_before_commit(){
    let _small = crate::forms::limits::small();
 let markup=format!("<select id=s>{}</select>","<optgroup label=Empty></optgroup>".repeat(1024));let(mut d,mut f,mut p)=fixture(&markup);run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),g=s.firstChild,c=document.createElement('optgroup');s.appendChild(g);");let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(c);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
 let markup=format!("<select id=s><optgroup id=g>{}</optgroup><optgroup id=h></optgroup></select>","<option>X</option>".repeat(crate::forms::limits::SMALL.list_options));let(mut d,mut f,mut p)=fixture(&markup);let s=id(&d,"s");run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),g=document.getElementById('g');s.appendChild(g);");assert_eq!(f.controls[&s].select.as_ref().unwrap().options.len(),crate::forms::limits::SMALL.list_options);run(&mut d,&mut f,&mut p,"s.removeChild(g);");assert!(f.controls[&s].select.as_ref().unwrap().options.is_empty());
}
