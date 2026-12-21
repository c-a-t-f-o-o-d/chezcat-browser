//! Original consumers of live renderer-derived image-rendering values.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{image-rendering:crisp-edges;--Sampling:pixelated}.variable{image-rendering:var(--Sampling)}.important{image-rendering:high-quality!important}.inherit{image-rendering:inherit}.invalid{image-rendering:var(--missing)}</style></head><body><div id=parent><img id=target></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_image_rendering_native_names_initial_inheritance_and_canonical_keywords(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('imageRendering' in saved)||!('image-rendering' in saved)||'ImageRendering' in saved||'imagerendering' in saved||saved.ImageRendering!==undefined)throw 'native rendering names';
if(getComputedStyle(document.documentElement).imageRendering!=='auto'||saved.imageRendering!=='crisp-edges'||saved.getPropertyValue('IMAGE-RENDERING')!=='crisp-edges'||saved.getPropertyValue('imageRendering')!=='')throw 'initial inherited and CSS names';
for(var entry of [['auto','auto'],['smooth','smooth'],['high-quality','high-quality'],['crisp-edges','crisp-edges'],['pixelated','pixelated'],['PiXeLaTeD','pixelated'],['optimizeSpeed','crisp-edges'],['optimizeQuality','smooth']]){
target.style.imageRendering=entry[0];if(saved.imageRendering!==entry[1]||saved['image-rendering']!==entry[1]||saved.getPropertyValue('ImAgE-ReNdErInG')!==entry[1])throw 'canonical rendering '+entry[0];}
"#);
}
#[test]
fn computed_image_rendering_native_live_inherited_cascade_variables_and_reset(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.className='variable';if(saved.imageRendering!=='pixelated')throw 'resolved variable';
parent.style.setProperty('--Sampling','smooth');if(saved.imageRendering!=='smooth')throw 'live variable';
target.style.imageRendering='auto';if(saved.imageRendering!=='auto')throw 'inline winner';
target.className='important';if(saved.imageRendering!=='high-quality')throw 'important winner';
target.style.setProperty('image-rendering','pixelated','important');if(saved.imageRendering!=='pixelated'||saved.getPropertyPriority('image-rendering')!=='')throw 'inline important resolved winner';
target.style.removeProperty('image-rendering');target.className='inherit';if(saved.imageRendering!=='crisp-edges')throw 'explicit inheritance';
parent.style.imageRendering='smooth';if(saved.imageRendering!=='smooth')throw 'live inherited value';
target.className='invalid';if(saved.imageRendering!=='smooth')throw 'invalid variable inherited unset';
target.className='';target.style.imageRendering='pixelated';target.style.imageRendering='pixelated smooth';if(saved.imageRendering!=='pixelated')throw 'invalid setter preserves value';
target.style.imageRendering='initial';if(saved.imageRendering!=='auto')throw 'initial';
target.style.imageRendering='unset';if(saved.imageRendering!=='smooth')throw 'unset';
target.style.imageRendering='revert';if(saved.imageRendering!=='smooth')throw 'revert';
target.style.imageRendering='revert-layer';if(saved.imageRendering!=='smooth')throw 'revert-layer';
"#);
}
#[test]
fn computed_image_rendering_native_readonly_detach_and_reattach(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent');target.style.imageRendering='high-quality';var saved=getComputedStyle(target),before=target.getAttribute('style');");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.imageRendering='auto';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(target.getAttribute('style')!==before||saved.imageRendering!=='high-quality')throw 'readonly rendering';
for(var action of [function(){saved.setProperty('image-rendering','auto');},function(){saved.removeProperty('image-rendering');}]){var failed=false;try{action();}catch(e){failed=e.name==='NoModificationAllowedError';}if(!failed)throw 'readonly method';}
parent.removeChild(target);if(!('imageRendering' in saved)||saved.imageRendering!==''||saved.getPropertyValue('image-rendering')!=='')throw 'detached';
parent.style.imageRendering='pixelated';target.style.removeProperty('image-rendering');parent.appendChild(target);if(saved.imageRendering!=='pixelated')throw 'live inherited reattach';
"#);
}
#[test]
fn computed_image_rendering_native_name_conversion_and_receiver_order(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target),read=saved.getPropertyValue,hits=0;
var key={toString:function(){hits++;target.style.imageRendering='high-quality';return 'IMAGE-RENDERING';}};
if(read.call(saved,key)!=='high-quality'||hits!==1)throw 'convert before live read';
var marker={},effect={toString:function(){hits++;throw marker;}};
try{read.call(saved,effect);throw 'lost abrupt';}catch(e){if(e!==marker)throw e;}
if(hits!==2)throw 'conversion once';
for(var action of [function(){read.call({},effect);},function(){read.call(saved,Symbol('rendering'));}]){var failed=false;try{action();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'receiver and symbol guards';}
if(hits!==2||read.call(saved,'image-rendering',effect)!=='high-quality')throw 'ignored argument effects';
"#);
}
#[test]
fn computed_image_rendering_native_exact_copy_refusal_cascade_refusal_and_funded_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.imageRendering='high-quality';var saved=getComputedStyle(target);if(saved.imageRendering!=='high-quality')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    p.begin_job();{
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        bridge.state.copy_work="high-quality".len()-1;assert!(bridge.get(handle,"imageRendering").is_err());assert_eq!(bridge.state.copy_work,0);
        bridge.state.copy_work="high-quality".len();assert!(matches!(bridge.get(handle,"imageRendering").unwrap(),Value::String(s)if s=="high-quality"));assert_eq!(bridge.state.copy_work,0);
        let commits=bridge.state.dom_commits;bridge.state.geometry.as_mut().unwrap().invalidate();bridge.state.host_work=0;
        assert!(bridge.get(handle,"imageRendering").is_err());assert_eq!(bridge.state.host_work,0);assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.imageRendering!=='high-quality')throw 'funded recovery';");
}
