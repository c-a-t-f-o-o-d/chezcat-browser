//! Original live native computed-whitespace consumers.
use super::*;
fn fixture()->(Document,Forms,Page) {
    let mut d=crate::html::parse("<html><head><style>body{font-size:16px;line-height:24px}#parent{white-space:pre;--collapse:preserve-breaks;--wrap:wrap}.chosen{white-space-collapse:var(--collapse);text-wrap-mode:var(--wrap)}.initial{white-space:pre;white-space-collapse:initial;text-wrap-mode:initial}.invalid{white-space:normal;white-space-collapse:var(--missing);text-wrap-mode:var(--missing)}.priority{white-space:normal;white-space-collapse:preserve!important;text-wrap-mode:nowrap!important}.unwrapped{width:40px;font-size:16px;line-height:24px;white-space:pre-wrap;text-wrap-mode:nowrap}.wrapped{width:40px;font-size:16px;line-height:24px;white-space:pre;text-wrap-mode:wrap}</style></head><body><div id=parent><div id=target class=chosen>a  b</div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str) {
    let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());
}
#[test]
fn computed_whitespace_protocol_and_all_states_use_native_live_cascade() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target))throw 'NewObject';
if(!('whiteSpaceCollapse' in saved)||!('textWrapMode' in saved))throw 'missing member';
for(var wrong of ['WhiteSpaceCollapse','whitespacecollapse','TextWrapMode','textwrapmode'])if(wrong in saved)throw 'attribute case';
if(saved.whiteSpaceCollapse!=='preserve-breaks'||saved.textWrapMode!=='wrap')throw 'initial native state';
var modes=[['normal','collapse','wrap'],['nowrap','collapse','nowrap'],['pre','preserve','nowrap'],['pre-wrap','preserve','wrap'],['pre-line','preserve-breaks','wrap'],['preserve-breaks nowrap','preserve-breaks','nowrap'],['break-spaces','break-spaces','wrap'],['break-spaces nowrap','break-spaces','nowrap']];
for(var entry of modes){target.setAttribute('style','white-space:'+entry[0]);if(saved.whiteSpaceCollapse!==entry[1]||saved.textWrapMode!==entry[2]||saved.getPropertyValue('WHITE-SPACE-COLLAPSE')!==entry[1]||saved.getPropertyValue('TeXt-WrAp-MoDe')!==entry[2])throw 'live native mode '+entry[0];}
"#);
    let commits=p.state.dom_commits;
    run(&mut d,&mut f,&mut p,"if(saved.getPropertyValue('unsupported-property')!=='')throw 'missing computed-name value';");
    assert_eq!(p.state.dom_commits,commits);
    run(&mut d,&mut f,&mut p,"if(saved.whiteSpaceCollapse!=='break-spaces'||saved.textWrapMode!=='nowrap')throw 'guard recovery';");
}
#[test]
fn computed_whitespace_variable_defaulting_and_class_mutation_share_one_cascade() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target);
parent.style.setProperty('--collapse','break-spaces');parent.style.setProperty('--wrap','nowrap');
if(saved.whiteSpaceCollapse!=='break-spaces'||saved.textWrapMode!=='nowrap')throw 'live custom state';
target.className='';if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'inherited parent';
target.className='initial';
if(saved.whiteSpaceCollapse!=='collapse'||saved.textWrapMode!=='wrap')throw 'component initial';
target.className='invalid';
if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'invalid variable defaults';
target.className='priority';
if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap')throw 'native longhand priority';
"#);
}
#[test]
fn computed_whitespace_values_agree_with_actual_native_wrapping_geometry() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);target.textContent='aa bb cc';
target.className='unwrapped';
if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='nowrap'||target.getBoundingClientRect().height!==24)throw 'unwrapped native geometry';
target.className='wrapped';
if(saved.whiteSpaceCollapse!=='preserve'||saved.textWrapMode!=='wrap'||target.getBoundingClientRect().height<=24)throw 'wrapped native geometry';
"#);
}
#[test]
fn computed_whitespace_detach_reattach_keeps_live_interface_and_empty_values() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target);
parent.removeChild(target);if(!('whiteSpaceCollapse' in saved)||!('textWrapMode' in saved)||saved.whiteSpaceCollapse!==''||saved.textWrapMode!==''||saved.getPropertyValue('text-wrap-mode')!=='')throw 'detached state';
parent.appendChild(target);if(saved.whiteSpaceCollapse!=='preserve-breaks'||saved.textWrapMode!=='wrap')throw 'reattached state';
"#);
}
#[test]
fn computed_whitespace_attributes_are_read_only_and_cannot_change_source() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target),before=target.getAttribute('style');");
    for source in ["saved.whiteSpaceCollapse='collapse';","saved.textWrapMode='nowrap';"] {
        assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1,"readonly {source}");
        run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||saved.whiteSpaceCollapse!=='preserve-breaks'||saved.textWrapMode!=='wrap')throw 'readonly changed native source';");
    }
}
#[test]
fn computed_whitespace_exact_string_cost_and_recompute_refusals_recover() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.setAttribute('style','white-space:break-spaces nowrap');var saved=getComputedStyle(target);if(saved.whiteSpaceCollapse!=='break-spaces'||saved.textWrapMode!=='nowrap')throw 'warm snapshot';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap() else {panic!("computed handle")};
    p.begin_job();
    {
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        for(property,expected)in[("whiteSpaceCollapse","break-spaces"),("textWrapMode","nowrap")] {
            bridge.state.copy_work=expected.len()-1;assert!(bridge.get(handle,property).is_err());assert_eq!(bridge.state.copy_work,0);
            bridge.state.copy_work=expected.len();assert!(matches!(bridge.get(handle,property).unwrap(),Value::String(s) if s==expected));assert_eq!(bridge.state.copy_work,0);
        }
        let commits=bridge.state.dom_commits;
        bridge.state.geometry.as_mut().unwrap().invalidate();bridge.state.host_work=0;
        assert!(bridge.get(handle,"textWrapMode").is_err());assert_eq!(bridge.state.host_work,0);assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.whiteSpaceCollapse!=='break-spaces'||saved.textWrapMode!=='nowrap')throw 'fresh recovery';");
}
