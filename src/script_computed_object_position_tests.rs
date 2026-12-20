//! Original consumers of renderer-derived computed image placement.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{font-size:20px;object-position:right bottom;--Place:25% 75%}.variable{object-position:var(--Place)}.important{object-position:7px 11px!important}.inherit{object-position:inherit}.invalid{object-position:var(--missing)}</style></head><body><div id=parent><div id=target></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn computed_object_position_names_absolute_percentages_and_mixed_values(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('objectPosition' in saved)||!('object-position' in saved)||'ObjectPosition' in saved||saved.ObjectPosition!==undefined)throw 'names';
if(saved.objectPosition!=='50% 50%'||saved.getPropertyValue('objectPosition')!=='')throw 'initial noninheritance';
for(var e of [['left top','0% 0%'],['right bottom','100% 100%'],['25% 75%','25% 75%'],['7px 11px','7px 11px'],['right 7px bottom 11px','calc(100% - 7px) calc(100% - 11px)'],['2em 3em','40px 60px'],['-3px 120%','-3px 120%']]){
target.style.objectPosition=e[0];if(saved.objectPosition!==e[1]||saved['object-position']!==e[1]||saved.getPropertyValue('OBJECT-POSITION')!==e[1])throw 'value '+e[0]+' got '+saved.objectPosition;}
"#);
}
#[test]
fn computed_object_position_live_cascade_inheritance_and_invalid_values(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.className='variable';if(saved.objectPosition!=='25% 75%')throw 'variable';
parent.style.setProperty('--Place','left top');if(saved.objectPosition!=='0% 0%')throw 'live variable';
target.className='important';target.style.objectPosition='right bottom';if(saved.objectPosition!=='7px 11px')throw 'important';
target.style.setProperty('object-position','25% 75%','important');if(saved.objectPosition!=='25% 75%')throw 'inline important';
target.style.removeProperty('object-position');target.className='inherit';parent.style.objectPosition='2em 3em';target.style.fontSize='10px';if(saved.objectPosition!=='40px 60px')throw 'computed inheritance';
target.className='invalid';if(saved.objectPosition!=='50% 50%')throw 'invalid variable';
target.className='';target.style.objectPosition='7px 11px';target.style.objectPosition='left right';if(saved.objectPosition!=='7px 11px')throw 'invalid setter';
"#);
}
#[test]
fn computed_object_position_readonly_detached_and_conversion_guards(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);target.style.objectPosition='right bottom';");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.objectPosition='left top';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(saved.objectPosition!=='100% 100%')throw 'readonly';
parent.removeChild(target);if(saved.objectPosition!==''||saved.getPropertyValue('object-position')!=='')throw 'detached';
parent.appendChild(target);if(saved.objectPosition!=='100% 100%')throw 'reattach';
var read=saved.getPropertyValue,hits=0,key={toString:function(){hits++;target.style.objectPosition='7px 11px';return 'OBJECT-POSITION';}};
if(read.call(saved,key)!=='7px 11px'||hits!==1)throw 'conversion before live read';
var failed=false;try{read.call({},key);}catch(e){failed=e instanceof TypeError;}if(!failed||hits!==1)throw 'receiver';
failed=false;try{read.call(saved,Symbol('position'));}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'symbol';
"#);
}
#[test]
fn computed_object_position_exact_copy_work_refusal_and_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.style.objectPosition='right 7px bottom 11px';var saved=getComputedStyle(target);if(saved.objectPosition!=='calc(100% - 7px) calc(100% - 11px)')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    p.begin_job();{
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let expected="calc(100% - 7px) calc(100% - 11px)";
        b.state.copy_work=expected.len()-1;assert!(b.get(handle,"objectPosition").is_err());assert_eq!(b.state.copy_work,0);
        b.state.copy_work=expected.len();assert!(matches!(b.get(handle,"objectPosition").unwrap(),Value::String(s)if s==expected));assert_eq!(b.state.copy_work,0);
        let commits=b.state.dom_commits;b.state.geometry.as_mut().unwrap().invalidate();b.state.host_work=0;assert!(b.get(handle,"objectPosition").is_err());assert_eq!(b.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.objectPosition!=='calc(100% - 7px) calc(100% - 11px)')throw 'funded recovery';");
}
