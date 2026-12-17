//! Categorized native forms retain real group, option and text identities.
use super::*;
fn fixture(markup:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!("<!doctype html><body><form id=f>{markup}<input id=neighbor value=seed></form>"));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(*n,c.value.text(),c.caption.clone(),c.owner,c.dirty_value,format!("{:?}",c.select))).collect::<Vec<_>>())}
const SELECT:&str="<select id=s name=choice><optgroup id=g label=Primary><option id=a>Alpha</option><option id=b value=b selected>Beta</option></optgroup><optgroup label=Other><option value=z>Other</option></optgroup></select>";
const SETUP:&str="var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),g=document.getElementById('g'),t=b.firstChild,selected=s.selectedOptions,options=s.options;";
const CREATED:&str="var s=document.createElement('select'),g=document.createElement('optgroup'),a=document.createElement('option'),b=document.createElement('option');g.setAttribute('label','Primary');a.textContent='Alpha';a.value='a';b.textContent='Beta';b.value='b';";

#[test]
fn grouped_option_original_construction_connects_real_native_rows_and_live_views(){
 let(mut d,mut f,mut p)=fixture("");let initial=f.controls.len();run(&mut d,&mut f,&mut p,CREATED);
 run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(g,{childList:true});g.appendChild(a);g.insertBefore(b,a);var records=watch.takeRecords();if(records.length!==2||records[0].addedNodes[0]!==a||records[1].nextSibling!==a||g.firstChild!==b||g.lastChild!==a||a.isConnected)throw 'physical group construction';s.appendChild(g);var list=s.options,held=s.selectedOptions;if(list.length!==2||list[0]!==b||list[1]!==a||s.value!=='b'||held[0]!==b||b.parentNode!==g||g.parentNode!==s)throw 'native group admission';document.getElementById('f').appendChild(s);if(!s.isConnected||!g.isConnected||!a.isConnected||s.form!==document.getElementById('f')||list!==s.options||held!==s.selectedOptions||document.getElementById('neighbor').value!=='seed')throw 'group connection';");
 assert_eq!(f.controls.len(),initial+1);let c=f.controls.values().find(|c|c.select.is_some()).unwrap();let state=c.select.as_ref().unwrap();assert_eq!(state.options.len(),2);let group=state.options[0].group.unwrap();assert_eq!(state.options[1].group,Some(group));assert!(matches!(&state.rows[0],forms::SelectRow::Group{node,label}if *node==group&&label=="Primary"));assert_eq!(c.caption,"Beta");
}

#[test]
fn grouped_option_insertion_preserves_existing_dirty_selection_and_resets_defaults(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,"a.selected=true;var next=document.createElement('optgroup'),c=document.createElement('option');next.setAttribute('label','New');c.textContent='Gamma';next.appendChild(c);s.insertBefore(next,g);if(s.options!==options||options.length!==4||options[0]!==c||selected[0]!==a||s.selectedIndex!==1||s.value!=='Alpha'||!a.selected||!b.defaultSelected)throw 'group insertion preserves existing selection';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b||s.selectedIndex!==2)throw 'group reset preserves authored defaults';");
 let c=&f.controls[&id(&d,"s")];assert_eq!(c.caption,"Beta");assert_eq!(c.select.as_ref().unwrap().options[1].group,Some(id(&d,"g")));
}

#[test]
fn grouped_option_character_data_setters_and_splices_preserve_group_and_selected_identity(){
 for (operation,expected)in [("t.data='Changed'","Changed"),("t.nodeValue='Changed'","Changed"),("t.textContent='Changed'","Changed"),("t.replaceData(0,4,'Changed')","Changed"),("t.appendData(' now')","Beta now"),("t.insertData(0,'New ')","New Beta"),("t.deleteData(0,1)","eta")]{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);let rows=format!("{:?}",f.controls[&id(&d,"s")].select.as_ref().unwrap().rows);
  run(&mut d,&mut f,&mut p,&format!("{operation};if(t!==b.firstChild||t.parentNode!==b||b.parentNode!==g||g.getAttribute('label')!=='Primary'||b.textContent!=='{expected}'||s.value!=='b'||s.selectedIndex!==1||selected[0]!==b||selected!==s.selectedOptions||options!==s.options||!b.defaultSelected)throw 'grouped text identity';"));
  let c=&f.controls[&id(&d,"s")];let state=c.select.as_ref().unwrap();assert_eq!(state.options[1].group,Some(id(&d,"g")));assert_eq!(c.caption,expected);assert_eq!(format!("{:?}",state.rows),rows);
 }
}

#[test]
fn grouped_option_fallback_empty_selection_explicit_metadata_and_reset_are_independent(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,r"a.selected=true;a.firstChild.data=' New\n choice ';if(s.value!=='New choice'||a.value!=='New choice'||selected[0]!==a||b.selected)throw 'grouped fallback';s.selectedIndex=-1;a.firstChild.data='';if(s.selectedIndex!==-1||selected.length||a.selected)throw 'empty selection';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b||a.selected)throw 'group reset';b.label='Explicit';t.data='Hidden fallback';if(b.value!=='b'||b.label!=='Explicit'||b.text!=='Hidden fallback')throw 'explicit metadata';");assert_eq!(f.controls[&id(&d,"s")].caption,"Explicit");
}

#[test]
fn grouped_option_character_data_observers_ranges_and_events_use_existing_hooks(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,r"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});t.data='A\ud83d\ude00Z';var r=new Range();r.setStart(t,3);r.setEnd(t,4);var watch=new MutationObserver(function(){});watch.observe(g,{characterData:true,characterDataOldValue:true,subtree:true});t.replaceData(1,2,'X');var records=watch.takeRecords();if(t.data!=='AXZ'||r.startContainer!==t||r.startOffset!==1||r.endOffset!==3||records.length!==1||records[0].target!==t||records[0].oldValue!=='A\ud83d\ude00Z'||events||selected[0]!==b)throw 'grouped character hooks';");assert_eq!(f.controls[&id(&d,"s")].caption,"AXZ");assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());assert!(!p.has_navigation_request());
}

#[test]
fn grouped_option_construction_and_text_budget_refusals_are_atomic_and_recover(){
 for kind in 0..3{for mode in 0..4{
  let(mut d,mut f,mut p)=fixture(if kind==2{SELECT}else{""});run(&mut d,&mut f,&mut p,if kind==2{SETUP}else{CREATED});if kind==1{run(&mut d,&mut f,&mut p,"g.appendChild(a);g.appendChild(b);");}
  let operation=match kind{0=>"g.appendChild(a);",1=>"s.appendChild(g);",_=>"t.data='Recovered';"};
  run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(g,{childList:true,characterData:true,subtree:true});watch.observe(s,{childList:true});");p.state.rebuild(&d).unwrap();let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{kind}/{mode}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=limit;p.state.execution_deadline=None;run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length)throw 'group refusal silence';");run(&mut d,&mut f,&mut p,operation);
 }}
}

#[test]
fn grouped_option_value_bound_and_native_group_mismatch_preserve_atomic_guards(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"a.selected=true;var edge='';for(var i=0;i<4096;i++)edge+='a';a.firstChild.data=edge;");let s=id(&d,"s");assert_eq!(f.controls[&s].value.chars.len(),4096);assert_eq!(f.controls[&s].caption,"a".repeat(256));let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();let error=p.runtime.execute("a.firstChild.data=edge+'b';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("4096"));assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
 f.controls.get_mut(&s).unwrap().select.as_mut().unwrap().options[1].group=None;let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("t.data='Blocked';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);
}

#[test]
fn grouped_option_connected_group_edits_nested_groups_foreign_and_multiple_remain_guarded(){
 for code in ["g.appendChild(document.createElement('optgroup'));","g.appendChild(document.createElementNS('urn:foreign','option'));","s.appendChild(b);","s.removeChild(g);"]{let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute(code,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{code}");assert_eq!(snapshot(&f),native);}
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,CREATED);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("g.appendChild(document.createElementNS('urn:foreign','option'));",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(snapshot(&f),native);
 // Detached passive topology may be constructed without native admission.
 // The checked SELECT edge, not that earlier author effect, must refuse it.
 for setup in ["g.appendChild(document.createElement('optgroup'));","g.appendChild(document.createElement('span'));"]{let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,CREATED);run(&mut d,&mut f,&mut p,setup);let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(g);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{setup}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);}
 // Unsupported select models come from markup; their attribute writers have
 // separate guards and must not masquerade as insertion-test setup.
 for markup in ["<select id=s multiple></select>","<select id=s size=3></select>"]{let(mut d,mut f,mut p)=fixture(markup);run(&mut d,&mut f,&mut p,&CREATED.replace("document.createElement('select')","document.getElementById('s')"));run(&mut d,&mut f,&mut p,"g.appendChild(a);");let tree=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(g);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{markup}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);}
}

#[test]
fn grouped_option_disabled_category_and_direct_siblings_keep_native_metadata(){
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,CREATED);run(&mut d,&mut f,&mut p,"g.setAttribute('disabled','');g.appendChild(a);g.appendChild(b);s.appendChild(g);var c=document.createElement('option');c.textContent='Available';s.appendChild(c);var list=s.options;if(list.length!==3||list[0]!==a||list[2]!==c||s.value!=='Available'||s.selectedIndex!==2)throw 'disabled category fallback';c.selected=true;a.firstChild.data='Changed disabled';if(a.value!=='a'||s.value!=='Available'||list[0]!==a)throw 'disabled group text';");
 let control=f.controls.values().find(|c|c.select.is_some()).unwrap();let state=control.select.as_ref().unwrap();assert!(state.options[0].disabled&&state.options[1].disabled);assert!(!state.options[2].disabled);assert_eq!(state.options[0].group,state.options[1].group);assert!(state.options[0].group.is_some());assert_eq!(state.options[2].group,None);assert_eq!(state.options[0].label,"Changed disabled");assert_eq!(control.caption,"Available");
}
