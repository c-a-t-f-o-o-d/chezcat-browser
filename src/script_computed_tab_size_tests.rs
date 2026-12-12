//! Original native computed tab-interval consumers.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<html><head><style>html{font-size:16px}body{font-size:20px;line-height:24px;white-space:pre}#parent{tab-size:2em;--Tab:3}.numeric{tab-size:2.5}.four{tab-size:4}.pixel{tab-size:20px}.relative{font-size:10px;tab-size:2em}.viewport{tab-size:10vw}.variable{tab-size:var(--Tab)}.initial{tab-size:initial}.invalid{tab-size:var(--missing)}</style></head><body><div id=parent><div id=target><span id=left>a</span>	<span id=right>b</span></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){let out=p.console_eval(d,f,source);assert_eq!(out.errors,0,"{source}\n{}",p.report());}
#[test]
fn computed_tab_size_names_number_and_absolute_length_follow_native_cascade(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('tabSize' in saved)||'TabSize' in saved||'tabsize' in saved)throw 'native interface';
if(saved.tabSize!=='40px'||saved.getPropertyValue('TAB-SIZE')!=='40px')throw 'inherited computed length';
for(var entry of [['numeric','2.5'],['four','4'],['pixel','20px'],['relative','20px'],['viewport','64px'],['initial','8'],['invalid','40px']]){target.className=entry[0];if(saved.tabSize!==entry[1]||saved.getPropertyValue('tab-size')!==entry[1])throw 'live tab '+entry[0];}
"#);
}
#[test]
fn computed_tab_size_live_absolute_values_agree_with_actual_tab_positions(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),right=document.getElementById('right'),saved=getComputedStyle(target);
for(var entry of [['pixel','20px',20],['relative','20px',20],['viewport','64px',64]]){target.className=entry[0];if(saved.tabSize!==entry[1]||right.getBoundingClientRect().left-target.getBoundingClientRect().left!==entry[2])throw 'native tab geometry '+entry[0];}
target.className='numeric';var before=right.getBoundingClientRect().left-target.getBoundingClientRect().left;target.className='four';if(saved.tabSize!=='4'||right.getBoundingClientRect().left-target.getBoundingClientRect().left<=before)throw 'space multiplier geometry';
"#);
}
#[test]
fn computed_tab_size_variables_and_font_mutation_remain_live_without_reparsing_locally(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target);
target.className='variable';if(saved.tabSize!=='3')throw 'initial variable';parent.style.setProperty('--Tab','2em');if(saved.tabSize!=='40px')throw 'font relative variable';
parent.style.fontSize='30px';if(saved.tabSize!=='60px')throw 'live font dependency';
parent.style.setProperty('--Tab','-2');if(saved.tabSize!=='60px')throw 'invalid variable inherited computed length';
target.className='initial';if(saved.tabSize!=='8')throw 'initial number';
"#);
}
#[test]
fn computed_tab_size_readonly_and_detached_values_preserve_live_handle(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target),before=target.getAttribute('style');");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.tabSize='9';").errors,1);
    run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||saved.tabSize!=='40px')throw 'readonly';parent.removeChild(target);if(!('tabSize' in saved)||saved.tabSize!==''||saved.getPropertyValue('tab-size')!=='')throw 'detached';parent.appendChild(target);if(saved.tabSize!=='40px')throw 'reattached';");
}
#[test]
fn computed_tab_size_funded_string_and_cascade_refusals_recover(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.tabSize!=='40px')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    p.begin_job();{
        let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};bridge.state.copy_work=3;assert!(bridge.get(handle,"tabSize").is_err());assert_eq!(bridge.state.copy_work,0);
        bridge.state.copy_work=4;assert!(matches!(bridge.get(handle,"tabSize").unwrap(),Value::String(s)if s=="40px"));assert_eq!(bridge.state.copy_work,0);
        let commits=bridge.state.dom_commits;bridge.state.geometry.as_mut().unwrap().invalidate();bridge.state.host_work=0;assert!(bridge.get(handle,"tabSize").is_err());assert_eq!(bridge.state.host_work,0);assert_eq!(bridge.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"if(saved.tabSize!=='40px')throw 'fresh job recovery';");
}
#[test]
fn computed_tab_size_unresolved_native_viewport_length_refuses_instead_of_guessing(){
    let d=crate::html::parse("<div id=target style='tab-size:10vw'>a\tb</div>");let out=crate::css::compute_with_environment_and_properties(&d,&HashMap::new(),None,None);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let native=out.computed_properties.read_presentation(n).unwrap().unwrap();assert_eq!(native.tab_size,out.styles[n].tab_size);assert!(tab_size_text(native.tab_size).is_err());
    assert_eq!(tab_size_text(crate::css::TabSize::Spaces(-0.0)).unwrap().text(),"0");
    for number in [f32::NAN,f32::INFINITY,-1.0]{assert!(tab_size_text(crate::css::TabSize::Spaces(number)).is_err());}
}
