//! Existing native OPTION leaf Text edits retain identity and selection.
use super::*;
fn fixture(markup:&str)->(Document,Forms,Page){
 let mut d=crate::html::parse(&format!("<!doctype html><body><form id=f>{markup}<input id=neighbor value=seed></form>"));d.scripting_enabled=true;
 let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
const SELECT:&str="<select id=s name=choice><option id=a>Alpha</option><option id=b value=b selected>Beta</option></select>";
const SETUP:&str="var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),t=b.firstChild,selected=s.selectedOptions,options=s.options;";
fn snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(*n,c.value.text(),c.caption.clone(),c.owner,c.dirty_value,format!("{:?}",c.select))).collect::<Vec<_>>())}

#[test]
fn option_character_data_setters_and_splices_update_existing_native_caption(){
 for (operation,expected)in [("t.data='Changed'","Changed"),("t.nodeValue='Changed'","Changed"),("t.textContent='Changed'","Changed"),("t.replaceData(0,4,'Changed')","Changed"),("t.appendData(' now')","Beta now"),("t.insertData(0,'New ')","New Beta"),("t.deleteData(0,1)","eta")]{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,&format!("{operation};if(t!==b.firstChild||t.parentNode!==b||b.textContent!=='{expected}'||b.value!=='b'||s.value!=='b'||s.selectedIndex!==1||!b.selected||!b.defaultSelected||selected!==s.selectedOptions||selected[0]!==b||options!==s.options||document.getElementById('neighbor').value!=='seed')throw 'real option text identity';"));
  let c=&f.controls[&id(&d,"s")];assert_eq!(c.caption,expected);assert_eq!(c.select.as_ref().unwrap().options[1].label,expected);
 }
}

#[test]
fn option_character_data_fallback_dirty_empty_selection_and_reset_are_independent(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,r"a.selected=true;a.firstChild.data='  New\n choice  ';if(a.value!=='New choice'||a.textContent!=='  New\n choice  '||s.value!=='New choice'||selected[0]!==a||b.selected||!b.defaultSelected)throw 'fallback dirty selection';");
 let s=id(&d,"s");assert_eq!(f.controls[&s].caption,"New choice");assert!(f.controls[&s].select.as_ref().unwrap().options[0].dirty_selected);
 run(&mut d,&mut f,&mut p,"s.selectedIndex=-1;a.firstChild.data='';if(s.value!==''||s.selectedIndex!==-1||selected.length!==0||a.value!==''||a.selected)throw 'empty selection preserved';document.getElementById('f').reset();if(s.value!=='b'||!b.selected||selected[0]!==b||a.selected)throw 'authored defaults preserved';");
 run(&mut d,&mut f,&mut p,"b.label='Explicit';t.data='Hidden native fallback';if(s.value!=='b'||b.label!=='Explicit'||b.text!=='Hidden native fallback')throw 'explicit metadata';");assert_eq!(f.controls[&s].caption,"Explicit");
}

#[test]
fn option_character_data_reuses_observers_utf16_ranges_and_silent_programmatic_updates(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
 run(&mut d,&mut f,&mut p,r#"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});t.data='A\ud83d\ude00Z';var r=new Range();r.setStart(t,3);r.setEnd(t,4);var watch=new MutationObserver(function(){});watch.observe(b,{characterData:true,characterDataOldValue:true,childList:true,subtree:true});t.replaceData(1,2,'X');var records=watch.takeRecords();if(t.data!=='AXZ'||b.firstChild!==t||r.startContainer!==t||r.endContainer!==t||r.startOffset!==1||r.endOffset!==3||records.length!==1||records[0].type!=='characterData'||records[0].target!==t||records[0].oldValue!=='A\ud83d\ude00Z'||events)throw 'real character hooks';"#);
 assert_eq!(f.controls[&id(&d,"s")].caption,"AXZ");assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());assert!(!p.has_navigation_request());
}

#[test]
fn option_character_data_detached_native_select_connects_without_losing_state(){
 let(mut d,mut f,mut p)=fixture("");run(&mut d,&mut f,&mut p,"var s=document.createElement('select'),a=document.createElement('option');a.textContent='Before';s.appendChild(a);var t=a.firstChild,held=s.selectedOptions;t.data='After';if(s.value!=='After'||a.value!=='After'||a.text!=='After'||t!==a.firstChild||s.isConnected||a.isConnected||held[0]!==a)throw 'detached native edit';document.getElementById('f').appendChild(s);if(!s.isConnected||!a.isConnected||s.value!=='After'||s.selectedOptions!==held||s.form!==document.getElementById('f'))throw 'connection preserves text model';");
}

#[test]
fn option_character_data_unsupported_topologies_keep_atomic_guards(){
 for markup in [SELECT.replace("id=s name=choice","id=s name=choice multiple"),SELECT.replace("id=s name=choice","id=s name=choice size=3"),SELECT.replace("<option id=b","<optgroup label=Group><option id=b").replace("Beta</option>","Beta</option></optgroup>")]{
  let(mut d,mut f,mut p)=fixture(&markup);run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),t=b.firstChild;");let before=format!("{:?}",d.nodes);let native=snapshot(&f);let commits=p.state.dom_commits;p.begin_job();assert!(p.runtime.execute("t.data='Refused';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(snapshot(&f),native);assert_eq!(p.state.dom_commits,commits);
 }
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);let b=id(&d,"b");let extra=d.nodes.len();d.nodes.push(Node{kind:NodeKind::Text(DomString::from("Extra")),children:Vec::new(),namespace:crate::html::Namespace::None});d.nodes[b].children.push(extra);p.state.rebuild(&d).unwrap();let before=format!("{:?}",d.nodes);let native=snapshot(&f);p.begin_job();assert!(p.runtime.execute("t.data='Refused';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(snapshot(&f),native);
}

#[test]
fn option_character_data_budget_refusals_preserve_tree_native_state_and_observers(){
 for operation in ["t.data='Replacement';","t.replaceData(0,4,'Replacement');"]{for mode in 0..5{
  let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(b,{characterData:true,subtree:true});");let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let retained=p.state.retained_limit;let strings=p.state.limits.host.string_bytes;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,3=>p.state.limits.host.string_bytes=1,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation}/{mode}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=retained;p.state.limits.host.string_bytes=strings;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||t.data!=='Beta')throw 'refusal silence';");run(&mut d,&mut f,&mut p,operation);assert_eq!(f.controls[&id(&d,"s")].caption,"Replacement");
 }}
}

#[test]
fn option_character_data_native_value_and_caption_bounds_refuse_and_recover(){
 let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);run(&mut d,&mut f,&mut p,"a.selected=true;var edge='';for(var i=0;i<4096;i++)edge+='a';a.firstChild.data=edge;");let s=id(&d,"s");assert_eq!(f.controls[&s].value.chars.len(),4096);assert_eq!(f.controls[&s].caption,"a".repeat(256));let tree=format!("{:?}",d.nodes);let native=snapshot(&f);let before=(p.state.retained,p.state.dom_commits);p.begin_job();let error=p.runtime.execute("a.firstChild.data=edge+'b';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("4096"),"{error}");assert_eq!(format!("{:?}",d.nodes),tree);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);run(&mut d,&mut f,&mut p,r"a.firstChild.data=' A\ud800 Z ';if(a.text!=='A\ud800 Z'||a.textContent!==' A\ud800 Z ')throw 'raw UTF16 remains native';");
}
