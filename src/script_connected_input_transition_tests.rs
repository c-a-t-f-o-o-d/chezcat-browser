//! Native connected text-to-checkable state and radio group transactions.
use super::*;
fn id(d:&Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).expect(name)}
fn location()->crate::navigation::Location{crate::navigation::address("https://native-state.test/start",&crate::navigation::Location::home()).unwrap()}
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<!doctype html><body><form id=f action='/f'><input id=t name=vote value=default><input id=old name=vote type=radio checked value=old><input id=unnamed type=radio checked><input id=neighbor name=keep value=seed><div id=slot></div></form><form id=g action='/g'><input id=other name=vote type=radio checked value=other></form><input id=explicit form=f name=vote value=explicit><input id=free name=vote type=radio checked><template id=inert></template><svg id=foreign></svg></body>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::for_test();let base=location();p.set_location(&base);p.set_resource_base(&base);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var t=document.getElementById('t'),old=document.getElementById('old'),other=document.getElementById('other'),free=document.getElementById('free'),unnamed=document.getElementById('unnamed'),form=document.getElementById('f'),explicit=document.getElementById('explicit');");(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){let out=p.console_eval(d,f,s);assert_eq!(out.errors,0,"{s}\n{}",p.report());assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());}
fn query(d:&Document,f:&Forms)->String{let base=location();f.submit_request(d,id(d,"f"),None,&base,&base).unwrap().location.url.unwrap().query.unwrap_or_default()}

#[test]
fn connected_input_transition_native_radio_peers_attrs_submission_and_reset(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 explicit.name='separate';t.value='live';t.checked=true;
 var alias=t.getAttributeNode('value'),watch=new MutationObserver(function(){});watch.observe(form,{attributes:true,attributeOldValue:true,subtree:true});
 t.type='radio';var records=watch.takeRecords();
 if(t.value!=='live'||t.defaultValue!=='live'||t.getAttributeNode('value')!==alias||alias.value!=='live'||t.form!==form||!t.checked||old.checked||!old.hasAttribute('checked')||!other.checked||!free.checked||!unnamed.checked)throw 'native group/value identity';
 if(records.length!==2||records[0].target!==t||records[0].attributeName!=='type'||records[1].target!==t||records[1].attributeName!=='value'||records[1].oldValue!=='default')throw 'native peer is not attribute mutation';
 "#);let n=id(&d,"t");assert_eq!(f.controls[&n].kind,Kind::Radio);assert!(f.controls[&n].dirty_value&&f.controls[&n].dirty_checked);assert!(!f.controls[&id(&d,"old")].dirty_checked);assert_eq!(f.controls[&n].owner,Some(id(&d,"f")));assert_eq!(f.controls[&n].group_root,f.controls[&id(&d,"old")].group_root);assert_eq!(query(&d,&f),"vote=live&keep=seed&separate=explicit");
 let form=id(&d,"f");f.reset_in_document(&d,form).unwrap();run(&mut d,&mut f,&mut p,"if(t.checked||!old.checked||t.value!=='live'||!other.checked||!free.checked)throw 'reset defaults after transition';");assert!(!f.controls[&n].dirty_value&&!f.controls[&n].dirty_checked);
 run(&mut d,&mut f,&mut p,"t.checked=true;form.reset();if(t.checked||!old.checked||t.value!=='live')throw 'script reset after transition';");assert!(!f.controls[&n].dirty_value&&!f.controls[&n].dirty_checked);
}

#[test]
fn connected_input_transition_explicit_form_owner_and_disabled_peer(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 old.disabled=true;explicit.value='explicit live';explicit.checked=true;explicit.setAttributeNS(null,'type','radio');
 if(explicit.form!==form||!explicit.checked||old.checked||!old.disabled||!other.checked||!free.checked||explicit.value!=='explicit live')throw 'explicit owner/disabled peer';
 "#);assert_eq!(f.controls[&id(&d,"explicit")].owner,Some(id(&d,"f")));assert!(!f.controls[&id(&d,"old")].checked);
}

#[test]
fn connected_input_transition_unchecked_checkbox_and_unnamed_do_not_close_peers(){
 for source in ["t.type='radio';if(t.checked||!old.checked)throw 'unchecked radio';","t.checked=true;t.type='checkbox';if(!t.checked||!old.checked)throw 'checkbox independent';","t.name='';t.checked=true;t.type='radio';if(!t.checked||!unnamed.checked||!old.checked)throw 'unnamed independent';"]{
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,source);run(&mut d,&mut f,&mut p,"if(!other.checked||!free.checked)throw 'cross owner';");}
}

#[test]
fn connected_input_transition_parented_detached_root_and_reconnection(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var root=document.createElement('div'),a=document.createElement('input'),x=document.createElement('input');
 a.type='radio';a.name='vote';a.checked=true;root.appendChild(a);x.value='detached';x.name='vote';x.checked=true;root.appendChild(x);x.type='radio';
 if(a.checked||!x.checked||x.form!==null||x.getRootNode()!==root||!old.checked||!free.checked)throw 'detached root radio group';
 document.getElementById('slot').appendChild(root);
 if(old.checked||a.checked||!x.checked||x.form!==form||!other.checked||!free.checked)throw 'connected native radio identity';
 "#);
}

#[test]
fn connected_input_transition_native_focus_and_neighbor_editor_are_preserved(){
 let(mut d,mut f,mut p)=fixture();let neighbor=id(&d,"neighbor");f.script_set_value(neighbor,"neighbor edited").unwrap();let editor=&mut f.controls.get_mut(&neighbor).unwrap().value;editor.cursor=2;editor.anchor=5;editor.offset=1;let before=(editor.text(),editor.cursor,editor.anchor,editor.offset);let n=id(&d,"t");p.begin_job();assert_eq!(p.focus_transition(&mut d,&mut f,None,Some(n)).errors,0);
 run(&mut d,&mut f,&mut p,"var focusEvents=0;t.addEventListener('blur',function(){focusEvents++;});t.value='focused';t.type='checkbox';if(!t.matches(':focus')||focusEvents!==0||t.value!=='focused')throw 'native focus transition';");assert_eq!(d.native_focus.get(),Some(n));let editor=&f.controls[&neighbor].value;assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),before);
}

fn snapshot(f:&Forms)->Vec<(usize,Kind,String,String,Option<usize>,usize,bool,bool,bool)>{f.controls.iter().map(|(&n,c)|(n,c.kind,c.name.clone(),c.value.text(),c.owner,c.group_root,c.checked,c.dirty_value,c.dirty_checked)).collect()}
#[test]
fn connected_input_transition_peer_attribute_atomic_budget_refusal_and_recovery(){
 for mode in 0..4 {
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"t.value='longer live replacement';t.checked=true;var alias=t.getAttributeNode('value'),watch=new MutationObserver(function(){});watch.observe(form,{attributes:true,attributeOldValue:true,subtree:true});");p.state.rebuild(&d).unwrap();let before=format!("{:?}",d.nodes);let native=snapshot(&f);let state=(p.state.retained,p.state.dom_commits,p.state.attributes.len(),p.state.attached_attributes.len());let limit=p.state.retained_limit;p.begin_job();match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())};assert!(p.runtime.execute("t.type='radio';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"{mode}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(snapshot(&f),native);assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len(),p.state.attached_attributes.len()),state);p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||!old.checked||alias.value!=='default')throw 'atomic refused peers';t.type='radio';if(old.checked||!t.checked||alias.value!=='longer live replacement'||watch.takeRecords().length!==2)throw 'atomic recovery';");
 }
}

#[test]
fn connected_input_transition_created_checkbox_in_connected_and_detached_parent(){
 for connected in [true,false]{let(mut d,mut f,mut p)=fixture();let setup=if connected{"document.getElementById('slot').appendChild(x);"}else{"var parent=document.createElement('div');parent.appendChild(x);"};run(&mut d,&mut f,&mut p,&format!("var x=document.createElement('input');x.value='created live';x.checked=true;{setup}x.type='checkbox';if(x.value!=='created live'||!x.checked||!old.checked||!other.checked||!free.checked)throw 'created checkbox transition';"));}
}
