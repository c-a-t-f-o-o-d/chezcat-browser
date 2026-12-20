//! Original consumers of live renderer-derived object-fit values.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{object-fit:cover;--Fit:scale-down contain}.variable{object-fit:var(--Fit)}.important{object-fit:scale-down cover!important}.inherit{object-fit:inherit}.invalid{object-fit:var(--missing)}</style></head><body><div id=parent><div id=target></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_object_fit_native_names_all_keywords_and_order_normalization(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('objectFit' in saved)||!('object-fit' in saved)||'ObjectFit' in saved||'objectfit' in saved||saved.ObjectFit!==undefined)throw 'native fit names';
if(saved.objectFit!=='fill'||saved.getPropertyValue('OBJECT-FIT')!=='fill'||saved.getPropertyValue('objectFit')!=='')throw 'default noninheritance and CSS names';
for(var entry of [['fill','fill'],['contain','contain'],['cover','cover'],['none','none'],['scale-down','scale-down'],['contain scale-down','contain scale-down'],['scale-down contain','contain scale-down'],['cover scale-down','cover scale-down'],['scale-down cover','cover scale-down'],['CoNtAiN ScAlE-DoWn','contain scale-down']]){
target.style.objectFit=entry[0];if(saved.objectFit!==entry[1]||saved['object-fit']!==entry[1]||saved.getPropertyValue('ObJeCt-FiT')!==entry[1])throw 'canonical fit '+entry[0];}
"#);
}
#[test]
fn computed_object_fit_native_live_cascade_and_variable_mutations(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.className='variable';if(saved.objectFit!=='contain scale-down')throw 'resolved variable';
parent.style.setProperty('--Fit','scale-down cover');if(saved.objectFit!=='cover scale-down')throw 'live variable';
target.style.objectFit='none';if(saved.objectFit!=='none')throw 'inline winner';
target.className='important';if(saved.objectFit!=='cover scale-down')throw 'important winner';
target.style.setProperty('object-fit','contain','important');if(saved.objectFit!=='contain')throw 'inline important winner';
target.style.removeProperty('object-fit');target.className='inherit';if(saved.objectFit!=='cover')throw 'explicit inheritance';
parent.style.objectFit='scale-down contain';if(saved.objectFit!=='contain scale-down')throw 'live explicit inheritance';
target.className='invalid';if(saved.objectFit!=='fill')throw 'invalid variable noninherited initial';
target.className='';target.style.objectFit='cover';target.style.objectFit='contain cover';if(saved.objectFit!=='cover')throw 'invalid setter preserves value';
"#);
}
#[test]
fn computed_object_fit_native_readonly_detach_and_reattach(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent');target.style.objectFit='scale-down cover';var saved=getComputedStyle(target),before=target.getAttribute('style');");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.objectFit='none';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(target.getAttribute('style')!==before||saved.objectFit!=='cover scale-down')throw 'readonly fit';
for(var action of [function(){saved.setProperty('object-fit','none');},function(){saved.removeProperty('object-fit');}]){var failed=false;try{action();}catch(e){failed=e.name==='NoModificationAllowedError';}if(!failed)throw 'readonly method';}
parent.removeChild(target);if(!('objectFit' in saved)||saved.objectFit!==''||saved.getPropertyValue('object-fit')!=='')throw 'detached';
parent.appendChild(target);if(saved.objectFit!=='cover scale-down')throw 'live reattach';
"#);
}
#[test]
fn computed_object_fit_native_name_conversion_and_receiver_order(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target),read=saved.getPropertyValue,hits=0;
var key={toString:function(){hits++;target.style.objectFit='scale-down cover';return 'OBJECT-FIT';}};
if(read.call(saved,key)!=='cover scale-down'||hits!==1)throw 'convert before live read';
var marker={},effect={toString:function(){hits++;throw marker;}};
try{read.call(saved,effect);throw 'lost abrupt';}catch(e){if(e!==marker)throw e;}
if(hits!==2)throw 'conversion once';
for(var action of [function(){read.call({},effect);},function(){read.call(saved,Symbol('fit'));}]){var failed=false;try{action();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'receiver and symbol guards';}
if(hits!==2||read.call(saved,'object-fit',effect)!=='cover scale-down')throw 'ignored argument effects';
"#);
}
#[test]
fn computed_object_fit_native_exact_copy_refusal_cascade_refusal_and_funded_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.objectFit='scale-down cover';var saved=getComputedStyle(target);if(saved.objectFit!=='cover scale-down')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    p.begin_job();{
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        bridge.state.copy_work="cover scale-down".len()-1;assert!(bridge.get(handle,"objectFit").is_err());assert_eq!(bridge.state.copy_work,0);
        bridge.state.copy_work="cover scale-down".len();assert!(matches!(bridge.get(handle,"objectFit").unwrap(),Value::String(s)if s=="cover scale-down"));assert_eq!(bridge.state.copy_work,0);
        let commits=bridge.state.dom_commits;bridge.state.geometry.as_mut().unwrap().invalidate();bridge.state.host_work=0;
        assert!(bridge.get(handle,"objectFit").is_err());assert_eq!(bridge.state.host_work,0);assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.objectFit!=='cover scale-down')throw 'funded recovery';");
}
