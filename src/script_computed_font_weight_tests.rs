//! Original consumers of live renderer-derived numeric font-weight values.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{font-weight:500;--Weight:600}.variable{font-weight:var(--Weight)}.important{font-weight:900!important}.inherit{font-weight:inherit}.invalid{font-weight:var(--missing)}</style></head><body><div id=parent><div id=target></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_font_weight_native_names_initial_inheritance_and_canonical_numbers(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('fontWeight' in saved)||!('font-weight' in saved)||'FontWeight' in saved||'fontweight' in saved||saved.FontWeight!==undefined)throw 'native rendering names';
if(getComputedStyle(document.documentElement).fontWeight!=='400'||saved.fontWeight!=='500'||saved.getPropertyValue('FONT-WEIGHT')!=='500'||saved.getPropertyValue('fontWeight')!=='')throw 'initial inherited and CSS names';
for(var entry of [['normal','400'],['bold','700'],['1','1'],['100','100'],['349','349'],['350','350'],['549','549'],['550','550'],['599','599'],['600','600'],['749','749'],['750','750'],['899','899'],['900','900'],['1000','1000'],['BOLD','700']]){
target.style.fontWeight=entry[0];if(saved.fontWeight!==entry[1]||saved['font-weight']!==entry[1]||saved.getPropertyValue('FoNt-WeIgHt')!==entry[1])throw 'canonical rendering '+entry[0];}
"#);
}
#[test]
fn computed_font_weight_native_live_inherited_cascade_variables_and_reset(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.className='variable';if(saved.fontWeight!=='600')throw 'resolved variable';
parent.style.setProperty('--Weight','300');if(saved.fontWeight!=='300')throw 'live variable';
target.style.fontWeight='400';if(saved.fontWeight!=='400')throw 'inline winner';
target.className='important';if(saved.fontWeight!=='900')throw 'important winner';
target.style.setProperty('font-weight','600','important');if(saved.fontWeight!=='600'||saved.getPropertyPriority('font-weight')!=='')throw 'inline important resolved winner';
target.style.removeProperty('font-weight');target.className='inherit';if(saved.fontWeight!=='500')throw 'explicit inheritance';
parent.style.fontWeight='300';if(saved.fontWeight!=='300')throw 'live inherited value';
target.className='invalid';if(saved.fontWeight!=='300')throw 'invalid variable inherited unset';
target.className='';target.style.fontWeight='600';target.style.fontWeight='600 300';if(saved.fontWeight!=='600')throw 'invalid setter preserves value';
target.style.fontWeight='initial';if(saved.fontWeight!=='400')throw 'initial';
target.style.fontWeight='unset';if(saved.fontWeight!=='300')throw 'unset';
target.style.fontWeight='revert';if(saved.fontWeight!=='300')throw 'revert';
target.style.fontWeight='revert-layer';if(saved.fontWeight!=='300')throw 'revert-layer';
"#);
}
#[test]
fn computed_font_weight_native_readonly_detach_and_reattach(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent');target.style.fontWeight='900';var saved=getComputedStyle(target),before=target.getAttribute('style');");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.fontWeight='400';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(target.getAttribute('style')!==before||saved.fontWeight!=='900')throw 'readonly rendering';
for(var action of [function(){saved.setProperty('font-weight','400');},function(){saved.removeProperty('font-weight');}]){var failed=false;try{action();}catch(e){failed=e.name==='NoModificationAllowedError';}if(!failed)throw 'readonly method';}
parent.removeChild(target);if(!('fontWeight' in saved)||saved.fontWeight!==''||saved.getPropertyValue('font-weight')!=='')throw 'detached';
parent.style.fontWeight='600';target.style.removeProperty('font-weight');parent.appendChild(target);if(saved.fontWeight!=='600')throw 'live inherited reattach';
"#);
}
#[test]
fn computed_font_weight_native_name_conversion_and_receiver_order(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target),read=saved.getPropertyValue,hits=0;
var key={toString:function(){hits++;target.style.fontWeight='900';return 'FONT-WEIGHT';}};
if(read.call(saved,key)!=='900'||hits!==1)throw 'convert before live read';
var marker={},effect={toString:function(){hits++;throw marker;}};
try{read.call(saved,effect);throw 'lost abrupt';}catch(e){if(e!==marker)throw e;}
if(hits!==2)throw 'conversion once';
for(var action of [function(){read.call({},effect);},function(){read.call(saved,Symbol('rendering'));}]){var failed=false;try{action();}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'receiver and symbol guards';}
if(hits!==2||read.call(saved,'font-weight',effect)!=='900')throw 'ignored argument effects';
"#);
}
#[test]
fn computed_font_weight_native_exact_copy_refusal_cascade_refusal_and_funded_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.fontWeight='900';var saved=getComputedStyle(target);if(saved.fontWeight!=='900')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    p.begin_job();{
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        bridge.state.copy_work="900".len()-1;assert!(bridge.get(handle,"fontWeight").is_err());assert_eq!(bridge.state.copy_work,0);
        bridge.state.copy_work="900".len();assert!(matches!(bridge.get(handle,"fontWeight").unwrap(),Value::String(s)if s=="900"));assert_eq!(bridge.state.copy_work,0);
        let commits=bridge.state.dom_commits;bridge.state.geometry.as_mut().unwrap().invalidate();bridge.state.host_work=0;
        assert!(bridge.get(handle,"fontWeight").is_err());assert_eq!(bridge.state.host_work,0);assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.fontWeight!=='900')throw 'funded recovery';");
}

#[test]
fn computed_font_weight_native_relative_weights_follow_live_parent_and_font_shorthand(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
for(var entry of [[1,400,1],[99,400,99],[100,400,100],[349,400,100],[350,700,100],[549,700,100],[550,900,400],[749,900,400],[750,900,700],[899,900,700],[900,900,700],[1000,1000,700]]){
parent.style.fontWeight=String(entry[0]);target.style.fontWeight='bolder';if(saved.fontWeight!==String(entry[1]))throw 'bolder '+entry[0];
target.style.fontWeight='lighter';if(saved.fontWeight!==String(entry[2]))throw 'lighter '+entry[0];}
target.style.fontWeight='700';if(saved.fontWeight!=='700')throw 'invalid preservation precondition';for(var invalid of ['0','1001','1000.5','NaN','Infinity','700 400']){target.style.fontWeight=invalid;if(saved.fontWeight!=='700')throw 'invalid native integer grammar '+invalid;}
target.style.font='italic 800 20px/1.5 serif';if(saved.fontWeight!=='800')throw 'shorthand numeric';
target.style.font='16px serif';if(saved.fontWeight!=='400')throw 'shorthand resets weight';
"#);
}
