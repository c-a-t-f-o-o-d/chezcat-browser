//! Original detached SELECT construction, state continuity and atomic refusal.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><form id=form><input id=neighbor value=seed><select id=existing><option value=old>Old</option></select></form></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn native_snapshot(f:&Forms)->String{format!("{:?}",f.controls.iter().map(|(n,c)|(n,&c.select,&c.caption,c.value.text(),(c.value.cursor,c.value.anchor,c.value.offset),(&c.name,c.owner,c.group_root,c.disabled),(c.dirty_value,c.checked,c.dirty_checked,c.last_value_change_user))).collect::<Vec<_>>())}
fn setup(d:&mut Document,f:&mut Forms,p:&mut Page)->usize{let node=d.nodes.len();run(d,f,p,"var s=document.createElement('select'),a=document.createElement('option'),b=document.createElement('option');s.name='choice';a.value='amber';a.textContent='Amber choice';b.value='blue';b.textContent='Blue choice';");node}
#[test]
fn select_option_construction_populated_append_and_connection_use_native_state(){for method in ["appendChild(b)","insertBefore(b,null)"]{let(mut d,mut f,mut p)=fixture();let n=setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,&format!("s.appendChild(a);s.{method};if(s.childNodes.length!==2||s.firstChild!==a||s.lastChild!==b||a.textContent!=='Amber choice'||b.textContent!=='Blue choice'||s.selectedIndex!==0||s.value!=='amber')throw 'constructed';document.getElementById('form').appendChild(s);if(!s.isConnected||!a.firstChild.isConnected||!b.firstChild.isConnected||s.form!==document.getElementById('form')||document.getElementById('neighbor').value!=='seed'||document.getElementById('existing').value!=='old')throw 'connection';"));let c=&f.controls[&n];let state=c.select.as_ref().unwrap();assert_eq!(state.options.len(),2);assert_eq!(state.selected,Some(0));assert_eq!(c.caption,"Amber choice");assert_eq!(c.value.text(),"amber");assert_eq!(c.name,"choice");assert_eq!(state.options[1].label,"Blue choice");}}
#[test]
fn select_option_construction_retains_dirty_selectedness_without_replaying_defaults(){let(mut d,mut f,mut p)=fixture();let n=setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"a.defaultSelected=true;s.appendChild(a);s.appendChild(b);s.selectedIndex=1;var c=document.createElement('option');c.value='third';c.textContent='Third';s.appendChild(c);if(s.selectedIndex!==1||s.value!=='blue'||!a.defaultSelected||b.defaultSelected)throw 'dirty continuity';");let state=f.controls[&n].select.as_ref().unwrap();assert!(!state.options[0].dirty_selected);assert!(state.options[1].dirty_selected);assert!(!state.options[2].dirty_selected);assert_eq!(state.selected,Some(1));}
#[test]
fn select_option_construction_inserted_selected_disabled_and_none_fallback(){let(mut d,mut f,mut p)=fixture();let n=setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"s.appendChild(a);b.disabled=true;b.defaultSelected=true;s.appendChild(b);if(s.selectedIndex!==1||s.value!=='blue')throw 'inserted selected';s.selectedIndex=-1;var c=document.createElement('option');c.textContent='Other';s.appendChild(c);if(s.selectedIndex!==0||s.value!=='amber')throw 'first enabled fallback';");assert_eq!(f.controls[&n].select.as_ref().unwrap().selected,Some(0));}
#[test]
fn select_option_construction_observers_ranges_and_no_input_events(){let(mut d,mut f,mut p)=fixture();setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"s.appendChild(a);var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});var range=document.createRange();range.selectNodeContents(s);var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});s.appendChild(b);var records=watch.takeRecords();if(records.length!==1||records[0].target!==s||records[0].addedNodes.length!==1||records[0].addedNodes[0]!==b||range.startOffset!==0||range.endOffset!==1||events!==0)throw 'atomic native edge';");assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());}
#[test]
fn select_option_construction_refusals_preserve_native_dom_and_recover(){for mode in 0..8{let(mut d,mut f,mut p)=fixture();let n=setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"s.appendChild(a);s.selectedIndex=0;var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});");if mode>=4{run(&mut d,&mut f,&mut p,"b.value='😀'.repeat(2046)+'ab';b.defaultSelected=true;");}let dom=format!("{:?}",d.nodes);let native=native_snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();match mode%4{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute("s.appendChild(b);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(native_snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(b.parentNode!==null||watch.takeRecords().length||s.value!=='amber')throw 'silent refusal';s.appendChild(b);if(s.childNodes.length!==2||watch.takeRecords().length!==1)throw 'funded recovery';");assert!(f.controls[&n].select.as_ref().unwrap().options[0].dirty_selected);}}
#[test]
fn select_option_construction_foreign_and_optgroup_boundaries(){for setup_tail in ["b=document.createElementNS('urn:foreign','option');","b=document.createElementNS('urn:foreign','optgroup');"]{let(mut d,mut f,mut p)=fixture();setup(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"s.appendChild(a);");run(&mut d,&mut f,&mut p,setup_tail);let dom=format!("{:?}",d.nodes);let native=native_snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(b);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{setup_tail}");assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(native_snapshot(&f),native);}}


fn dynamic_options_fixture()->(Document,Forms,Page,usize){
 let mut d=crate::html::parse("<!doctype html><body><form id=form><input id=neighbor value=seed><select id=s name=choice required><option id=a value=a selected>Alpha</option><option id=b value=b>Beta</option></select></form>");d.scripting_enabled=true;
 let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("s")).unwrap();let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),view=s.options,events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var c=document.createElement('option');c.value='c';c.appendChild(document.createTextNode('Gamma'));var z=document.createElement('option');z.value='z';z.textContent='Zeta';");(d,f,p,node)
}
#[test]
fn dynamic_options_connected_insert_append_remove_live_state_and_fallback(){
 let(mut d,mut f,mut p,n)=dynamic_options_fixture();let owner=f.controls[&n].owner;let root=f.controls[&n].group_root;
 run(&mut d,&mut f,&mut p,"c.defaultSelected=true;s.insertBefore(c,b);s.appendChild(z);if(view!==s.options||view.length!==4||view[1]!==c||view[3]!==z||s.selectedIndex!==1||s.value!=='c'||!c.selected||a.selected||events)throw 'insertion';s.removeChild(c);if(s.value!=='a'||view.length!==3||c.parentNode!==null||c.isConnected)throw 'first fallback';s.removeChild(a);s.removeChild(z);if(s.value!=='b'||view.length!==1||view[0]!==b||events||s.form!==document.getElementById('form')||document.getElementById('neighbor').value!=='seed')throw 'removal';");
 let control=&f.controls[&n];assert_eq!((control.owner,control.group_root,control.required),(owner,root,true));assert_eq!(control.caption,"Beta");assert_eq!(control.value.text(),"b");assert_eq!(control.select.as_ref().unwrap().options.len(),1);
 run(&mut d,&mut f,&mut p,"s.removeChild(b);if(view.length||s.selectedIndex!==-1||s.value!=='')throw 'empty';");assert_eq!(f.controls[&n].caption,"");assert_eq!(f.controls[&n].select.as_ref().unwrap().selected,None);
}
#[test]
fn dynamic_options_preserve_dirty_selection_by_identity_and_normalize_tree_order(){
 let(mut d,mut f,mut p,n)=dynamic_options_fixture();
 run(&mut d,&mut f,&mut p,"s.selectedIndex=1;c.defaultSelected=true;s.insertBefore(c,a);if(s.value!=='c'||s.selectedIndex!==0||b.selected||!c.selected||!a.defaultSelected)throw 'a selected option that comes in deselects the others';z.defaultSelected=true;s.appendChild(z);if(s.value!=='z'||s.selectedIndex!==3||b.selected)throw 'last selected';s.removeChild(c);if(s.value!=='z'||s.selectedIndex!==2)throw 'identity';");
 let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.iter().map(|o|o.dirty_selected).collect::<Vec<_>>(),vec![false,true,false]);
 run(&mut d,&mut f,&mut p,"document.getElementById('form').reset();if(s.value!=='z'||s.selectedIndex!==2||events)throw 'updated defaults';");assert!(f.controls[&n].select.as_ref().unwrap().options.iter().all(|o|!o.dirty_selected));
}
#[test]
fn dynamic_options_mutation_records_ranges_and_inherited_disabled_metadata(){
 let(mut d,mut f,mut p,n)=dynamic_options_fixture();f.controls.get_mut(&n).unwrap().disabled=true;
 let original=f.controls[&n].owner;run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});var range=document.createRange();range.selectNodeContents(s);s.insertBefore(c,b);s.removeChild(a);var records=watch.takeRecords();if(records.length!==2||records[0].target!==s||records[0].addedNodes[0]!==c||records[0].nextSibling!==b||records[1].removedNodes[0]!==a||range.startOffset!==0||range.endOffset!==2||events)throw 'normal DOM hooks';");
 assert!(f.controls[&n].disabled);assert_eq!(f.controls[&n].owner,original);assert_eq!(f.controls[&n].value.text(),"c");
}
#[test]
fn dynamic_options_insert_remove_refusal_is_atomic_and_recovers(){
 for operation in ["s.insertBefore(c,b);","s.appendChild(c);","s.removeChild(a);"] {for mode in 0..4 {
  let(mut d,mut f,mut p,_)=dynamic_options_fixture();run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});");p.state.rebuild(&d).unwrap();let dom=format!("{:?}",d.nodes);let native=native_snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();
  match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation} mode={mode}");assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(native_snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);
  p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||s.value!=='a'||view.length!==2)throw 'refusal leaked';");run(&mut d,&mut f,&mut p,&format!("{operation}if(watch.takeRecords().length!==1||events)throw 'funded recovery';"));
 }}
}
#[test]
fn dynamic_options_fresh_text_leaf_uses_native_dom_hooks_and_refusal(){
 for mode in 0..4 {let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var o=document.createElement('option'),t=document.createTextNode('Gamma'),watch=new MutationObserver(function(){});watch.observe(o,{childList:true});");let dom=format!("{:?}",d.nodes);let before=p.state.retained;let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute("o.appendChild(t);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(p.state.retained,before);p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||o.firstChild!==null)throw 'text refusal';o.insertBefore(t,null);var r=watch.takeRecords();if(r.length!==1||r[0].addedNodes[0]!==t||t.parentNode!==o||o.textContent!=='Gamma')throw 'text recovery';");}
}
#[test]
fn dynamic_options_cross_parent_moves_and_option_text_follow(){
 {let(mut d,mut f,mut p,_)=dynamic_options_fixture();let native=native_snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(document.createElementNS('urn:foreign','option'));",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(native_snapshot(&f),native);run(&mut d,&mut f,&mut p,"if(view.length!==2||s.value!=='a'||a.parentNode!==s||b.parentNode!==s)throw 'foreign option stays out';");}
 for code in ["a.appendChild(document.createTextNode('more'));if(!/more$/.test(a.text)||view.length!==2||s.value!=='a')throw 'more text';","document.getElementById('form').appendChild(a);if(view.length!==1||s.value!=='b'||!a.selected||a.form!==null)throw 'chosen option leaves';","document.getElementById('form').insertBefore(b,s);if(view.length!==1||s.value!=='a'||b.selected||b.nextSibling!==s)throw 'other option leaves';"]{
  let(mut d,mut f,mut p,n)=dynamic_options_fixture();run(&mut d,&mut f,&mut p,code);run(&mut d,&mut f,&mut p,"if(events)throw 'no event';");let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.len(),(0..d.nodes.len()).filter(|&m|tag(&d,m)=="option"&&d.nodes.ancestors(m).any(|up|up==n)).count());
 }
}
fn formatted_options_fixture()->(Document,Forms,Page,usize){
 let mut d=crate::html::parse("<!doctype html><body><form id=form><input id=neighbor value=seed><select id=s name=choice required>\n  <option id=a value=a selected>Alpha</option>\n  <option id=b value=b>Beta</option>\n</select></form>");d.scripting_enabled=true;
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("s")).unwrap();assert_eq!(d.nodes[n].children.len(),5);let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),view=s.options,gap=s.childNodes[2],tail=s.lastChild,events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var c=document.createElement('option');c.value='c';c.appendChild(document.createTextNode('Gamma'));var z=document.createElement('option');z.value='z';z.textContent='Zeta';");(d,f,p,n)
}
#[test]
fn formatted_options_insert_append_remove_preserve_text_and_native_state(){
 let(mut d,mut f,mut p,n)=formatted_options_fixture();let texts=d.nodes[n].children.iter().copied().filter(|&x|matches!(d.nodes[x].kind,NodeKind::Text(_))).collect::<Vec<_>>();let owner=f.controls[&n].owner;
 run(&mut d,&mut f,&mut p,"c.defaultSelected=true;s.insertBefore(c,gap);s.appendChild(z);if(s.childNodes.length!==7||s.childNodes[2]!==c||s.childNodes[3]!==gap||s.childNodes[5]!==tail||view.length!==4||view[1]!==c||view[3]!==z||s.value!=='c'||s.selectedIndex!==1||events)throw 'formatted insert';s.removeChild(c);if(s.value!=='a'||view.length!==3)throw 'fallback';s.removeChild(a);s.removeChild(z);if(view.length!==1||view[0]!==b||s.value!=='b'||s.childNodes.length!==4||gap.parentNode!==s||events)throw 'formatted remove';s.removeChild(b);if(view.length||s.childNodes.length!==3||s.selectedIndex!==-1||s.value!=='')throw 'text only';");
 assert_eq!(d.nodes[n].children,texts);assert_eq!(f.controls[&n].owner,owner);assert!(f.controls[&n].required);assert_eq!(f.controls[&n].caption,"");assert!(f.controls[&n].select.as_ref().unwrap().options.is_empty());
}
#[test]
fn formatted_options_dirty_selection_reset_and_physical_mutation_records(){
 let(mut d,mut f,mut p,n)=formatted_options_fixture();
 run(&mut d,&mut f,&mut p,"s.selectedIndex=1;c.defaultSelected=true;var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});var range=document.createRange();range.selectNodeContents(s);s.insertBefore(c,gap);s.removeChild(a);var records=watch.takeRecords();if(s.value!=='c'||s.selectedIndex!==0||b.selected||!c.selected||records.length!==2||records[0].previousSibling!==a||records[0].nextSibling!==gap||records[0].addedNodes[0]!==c||records[1].removedNodes[0]!==a||records[1].nextSibling!==c||range.startOffset!==0||range.endOffset!==5||events)throw 'physical positions';");
 let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.iter().map(|o|o.dirty_selected).collect::<Vec<_>>(),vec![false,true]);assert_eq!(f.controls[&n].caption,"Gamma");
 run(&mut d,&mut f,&mut p,"document.getElementById('form').reset();if(s.value!=='c'||s.selectedIndex!==0||!c.selected||events)throw 'updated defaults';");assert_eq!(f.controls[&n].caption,"Gamma");
}
#[test]
fn formatted_options_resource_refusal_keeps_text_and_recovers(){
 for operation in ["s.insertBefore(c,gap);","s.appendChild(c);","s.removeChild(a);"]{for mode in 0..4{
  let(mut d,mut f,mut p,n)=formatted_options_fixture();run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});");p.state.rebuild(&d).unwrap();let dom=format!("{:?}",d.nodes);let native=native_snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();
  match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation} {mode}");assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(native_snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);
  p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,&format!("if(watch.takeRecords().length||s.childNodes[2]!==gap||s.childNodes.length!==5||view.length!==2||s.value!=='a')throw 'refusal';{operation}if(watch.takeRecords().length!==1||events)throw 'funded recovery';"));assert!(f.controls[&n].select.is_some());
 }}
}
#[test]
fn formatted_options_text_mutation_and_cross_parent_moves_follow(){
 {let(mut d,mut f,mut p,_)=formatted_options_fixture();let native=native_snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(document.createElementNS('urn:foreign','option'));",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(native_snapshot(&f),native);run(&mut d,&mut f,&mut p,"if(view.length!==2||s.value!=='a'||a.parentNode!==s||b.parentNode!==s)throw 'foreign option stays out';");}
 for code in ["s.removeChild(gap);if(s.childNodes.length!==4||view.length!==2||s.value!=='a')throw 'gap leaves';","s.appendChild(document.createTextNode('extra'));if(s.childNodes.length!==6||view.length!==2||s.value!=='a')throw 'text comes in';","document.getElementById('form').appendChild(a);if(view.length!==1||s.value!=='b'||!a.selected||a.form!==null)throw 'chosen option leaves';","document.getElementById('form').insertBefore(b,s);if(view.length!==1||s.value!=='a'||b.selected||b.nextSibling!==s)throw 'other option leaves';"]{
  let(mut d,mut f,mut p,n)=formatted_options_fixture();run(&mut d,&mut f,&mut p,code);run(&mut d,&mut f,&mut p,"if(events)throw 'no event';");let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.len(),(0..d.nodes.len()).filter(|&m|tag(&d,m)=="option"&&d.nodes.ancestors(m).any(|up|up==n)).count());
 }
}
fn comment_anchored_options_fixture()->(Document,Forms,Page,usize){
 let mut d=crate::html::parse("<!doctype html><body><form id=form><input id=neighbor value=seed><select id=s name=choice required><!--lead--><option id=a value=a selected>Alpha</option><!--anchor--><option id=b value=b>Beta</option>\n</select></form>");d.scripting_enabled=true;
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("s")).unwrap();assert_eq!(d.nodes[n].children.len(),5);let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),view=s.options,gap=s.childNodes[2],tail=s.lastChild,events=0;if(gap.nodeType!==8)throw 'comment fixture';s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var c=document.createElement('option');c.value='c';c.appendChild(document.createTextNode('Gamma'));var z=document.createElement('option');z.value='z';z.textContent='Zeta';");(d,f,p,n)
}
#[test]
fn comment_anchored_options_insert_append_remove_preserve_text_and_native_state(){
 let(mut d,mut f,mut p,n)=comment_anchored_options_fixture();let texts=d.nodes[n].children.iter().copied().filter(|&x|matches!(d.nodes[x].kind,NodeKind::Text(_)|NodeKind::Comment(_))).collect::<Vec<_>>();let owner=f.controls[&n].owner;
 run(&mut d,&mut f,&mut p,"c.defaultSelected=true;s.insertBefore(c,gap);s.appendChild(z);if(s.childNodes.length!==7||s.childNodes[2]!==c||s.childNodes[3]!==gap||s.childNodes[5]!==tail||view.length!==4||view[1]!==c||view[3]!==z||s.value!=='c'||s.selectedIndex!==1||events)throw 'formatted insert';s.removeChild(c);if(s.value!=='a'||view.length!==3)throw 'fallback';s.removeChild(a);s.removeChild(z);if(view.length!==1||view[0]!==b||s.value!=='b'||s.childNodes.length!==4||gap.parentNode!==s||events)throw 'formatted remove';s.removeChild(b);if(view.length||s.childNodes.length!==3||s.selectedIndex!==-1||s.value!=='')throw 'text only';");
 assert_eq!(d.nodes[n].children,texts);assert_eq!(f.controls[&n].owner,owner);assert!(f.controls[&n].required);assert_eq!(f.controls[&n].caption,"");assert!(f.controls[&n].select.as_ref().unwrap().options.is_empty());
}
#[test]
fn comment_anchored_options_dirty_selection_reset_and_physical_mutation_records(){
 let(mut d,mut f,mut p,n)=comment_anchored_options_fixture();
 run(&mut d,&mut f,&mut p,"s.selectedIndex=1;c.defaultSelected=true;var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});var range=document.createRange();range.selectNodeContents(s);s.insertBefore(c,gap);s.removeChild(a);var records=watch.takeRecords();if(s.value!=='c'||s.selectedIndex!==0||b.selected||!c.selected||records.length!==2||records[0].previousSibling!==a||records[0].nextSibling!==gap||records[0].addedNodes[0]!==c||records[1].removedNodes[0]!==a||records[1].nextSibling!==c||range.startOffset!==0||range.endOffset!==5||events)throw 'physical positions';");
 let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.iter().map(|o|o.dirty_selected).collect::<Vec<_>>(),vec![false,true]);assert_eq!(f.controls[&n].caption,"Gamma");
 run(&mut d,&mut f,&mut p,"document.getElementById('form').reset();if(s.value!=='c'||s.selectedIndex!==0||!c.selected||events)throw 'updated defaults';");assert_eq!(f.controls[&n].caption,"Gamma");
}
#[test]
fn comment_anchored_options_resource_refusal_keeps_text_and_recovers(){
 for operation in ["s.insertBefore(c,gap);","s.appendChild(c);","s.removeChild(a);"]{for mode in 0..4{
  let(mut d,mut f,mut p,n)=comment_anchored_options_fixture();run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});");p.state.rebuild(&d).unwrap();let dom=format!("{:?}",d.nodes);let native=native_snapshot(&f);let before=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();
  match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};
  assert!(p.runtime.execute(operation,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{operation} {mode}");assert_eq!(format!("{:?}",d.nodes),dom);assert_eq!(native_snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits),before);
  p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,&format!("if(watch.takeRecords().length||s.childNodes[2]!==gap||s.childNodes.length!==5||view.length!==2||s.value!=='a')throw 'refusal';{operation}if(watch.takeRecords().length!==1||events)throw 'funded recovery';"));assert!(f.controls[&n].select.is_some());
 }}
}
#[test]
fn comment_anchored_options_text_mutation_and_cross_parent_moves_follow(){
 {let(mut d,mut f,mut p,_)=comment_anchored_options_fixture();let native=native_snapshot(&f);p.begin_job();assert!(p.runtime.execute("s.appendChild(document.createElementNS('urn:foreign','option'));",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!(native_snapshot(&f),native);run(&mut d,&mut f,&mut p,"if(view.length!==2||s.value!=='a'||a.parentNode!==s||b.parentNode!==s)throw 'foreign option stays out';");}
 for code in ["s.removeChild(gap);if(s.childNodes.length!==4||view.length!==2||s.value!=='a')throw 'gap leaves';","s.appendChild(document.createTextNode('extra'));if(s.childNodes.length!==6||view.length!==2||s.value!=='a')throw 'text comes in';","s.appendChild(document.createComment('new'));if(s.childNodes.length!==6||view.length!==2||s.value!=='a')throw 'comment comes in';","document.getElementById('form').appendChild(a);if(view.length!==1||s.value!=='b'||!a.selected||a.form!==null)throw 'chosen option leaves';","document.getElementById('form').insertBefore(b,s);if(view.length!==1||s.value!=='a'||b.selected||b.nextSibling!==s)throw 'other option leaves';"]{
  let(mut d,mut f,mut p,n)=comment_anchored_options_fixture();run(&mut d,&mut f,&mut p,code);run(&mut d,&mut f,&mut p,"if(events)throw 'no event';");let state=f.controls[&n].select.as_ref().unwrap();assert_eq!(state.options.len(),(0..d.nodes.len()).filter(|&m|tag(&d,m)=="option"&&d.nodes.ancestors(m).any(|up|up==n)).count());
 }
}
