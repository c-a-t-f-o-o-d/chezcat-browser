//! Native computed aliases reuse actual resolved values.
use super::*;
const PAIRS:&str=r#"[["contentVisibility","content-visibility"],["pointerEvents","pointer-events"],["zIndex","z-index"],["tabSize","tab-size"],["whiteSpace","white-space"],["whiteSpaceCollapse","white-space-collapse"],["textWrapMode","text-wrap-mode"],["fontSize","font-size"],["touchAction","touch-action"],["overflowX","overflow-x"],["overflowY","overflow-y"]]"#;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<html><head><style>#target{font-size:20px;position:relative;content-visibility:hidden;pointer-events:none;z-index:7;tab-size:3;white-space:pre-wrap;touch-action:none;overflow-x:hidden;overflow-y:scroll}.changed#target{font-size:30px;content-visibility:visible;pointer-events:auto;z-index:9;tab-size:5;white-space:pre;touch-action:auto;overflow-x:visible;overflow-y:visible}</style></head><body><div id=target>Ao</div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_alias_original_membership(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,&format!(r#"var pairs={PAIRS},target=document.getElementById('target'),computed=getComputedStyle(target);
for(var pair of pairs){{if(!(pair[0] in computed)||typeof computed[pair[0]]!=='string'||computed[pair[0]]===''||computed[pair[0]]!==computed.getPropertyValue(pair[1]))throw 'existing camel and method positive '+pair[0];}}
for(var pair of pairs){{if(!(pair[1] in computed))throw 'missing computed dashed attribute '+pair[1];}}"#));
}
#[test]
fn computed_alias_original_readback(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var computed=getComputedStyle(document.getElementById('target'));if(computed.fontSize!=='20px'||computed.getPropertyValue('font-size')!=='20px')throw 'existing actual font positive';if(computed['font-size']!=='20px')throw 'missing computed dashed read';");
}

#[test]
fn computed_alias_exact_case_and_all_resolved_values(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,&format!("var pairs={PAIRS},target=document.getElementById('target'),computed=getComputedStyle(target);"));
 run(&mut d,&mut f,&mut p,r#"
for(var pair of pairs){
 if(!(pair[1] in computed)||computed[pair[1]]!==computed[pair[0]]||computed[pair[1]]!==computed.getPropertyValue(pair[1].toUpperCase()))throw 'alias value '+pair[1];
 if(pair[1].toUpperCase() in computed||pair[0].toLowerCase() in computed)throw 'ordinary attribute case '+pair[1];
}
if(computed[{toString:function(){return 'font-size';}}]!=='20px')throw 'property key conversion';
"#);
}
#[test]
fn computed_alias_live_cascade_disconnect_and_reconnect(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,&format!("var pairs={PAIRS},target=document.getElementById('target'),computed=getComputedStyle(target);"));
 run(&mut d,&mut f,&mut p,r#"
target.className='changed';if(computed['font-size']!=='30px'||computed['tab-size']!=='5'||computed['pointer-events']!=='auto')throw 'live class cascade';
for(var pair of pairs){if(computed[pair[1]]!==computed.getPropertyValue(pair[1]))throw 'live alias '+pair[1];}
target.style.fontSize='40px';if(computed['font-size']!=='40px')throw 'live inline mutation';
document.body.removeChild(target);
for(var pair of pairs){if(!(pair[1] in computed)||computed[pair[1]]!==''||computed[pair[0]]!=='')throw 'disconnected alias '+pair[1];}
document.body.appendChild(target);if(computed['font-size']!=='40px')throw 'reconnected live alias';
for(var pair of pairs){if(computed[pair[1]]!==computed[pair[0]])throw 'reconnected alias '+pair[1];}
"#);
}
#[test]
fn computed_alias_reads_and_readonly_refusals_preserve_attribute_observation(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,&format!("var pairs={PAIRS},target=document.getElementById('target'),computed=getComputedStyle(target),second=getComputedStyle(target),observer=new MutationObserver(function(){{}});observer.observe(target,{{attributes:true}});var before=target.getAttribute('style');if(computed===second)throw 'NewObject';"));
 run(&mut d,&mut f,&mut p,"for(var pair of pairs){if(computed[pair[1]]!==second[pair[0]])throw 'independent native declaration';}");
 for name in ["content-visibility","pointer-events","z-index","tab-size","white-space","white-space-collapse","text-wrap-mode","font-size","touch-action","overflow-x","overflow-y"]{
  assert_eq!(p.console_eval(&mut d,&mut f,&format!("computed['{name}']='initial';")).errors,1,"readonly {name}");
 }
 run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||observer.takeRecords().length!==0||computed['font-size']!=='20px')throw 'alias query/refusal mutation';");
}
#[test]
fn computed_alias_existing_copy_budget_and_native_owner_guard(){
 let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();p.begin_job();let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
 let Value::Host(handle)=bridge.create_computed_style(&[Value::Host(node_handle(n))]).unwrap()else{panic!("genuine computed declaration")};
 assert!(matches!(bridge.computed_style_get(handle,"whiteSpaceCollapse").unwrap(),Value::String(v)if v=="preserve"));let before=bridge.doc.attr(n,"style").map(str::to_owned);let commits=bridge.state.dom_commits;
 for name in ["whiteSpaceCollapse","white-space-collapse"]{
  bridge.state.copy_work="preserve".len()-1;assert!(bridge.computed_style_get(handle,name).is_err());
  bridge.state.copy_work="preserve".len();assert!(matches!(bridge.computed_style_get(handle,name).unwrap(),Value::String(v)if v=="preserve"));assert_eq!(bridge.state.copy_work,0);
 }
 bridge.state.copy_work=10000;let index=script_computed_style::index(handle).unwrap();bridge.state.computed_styles[index].owner=WINDOW+1;assert!(bridge.computed_style_get(handle,"font-size").is_err());bridge.state.computed_styles[index].owner=WINDOW;
 assert!(matches!(bridge.computed_style_get(handle,"font-size").unwrap(),Value::String(v)if v=="20px"));bridge.state.host_work=0;assert!(bridge.computed_style_get(handle,"font-size").is_err());assert_eq!(bridge.doc.attr(n,"style"),before.as_deref());assert_eq!(bridge.state.dom_commits,commits);
}
