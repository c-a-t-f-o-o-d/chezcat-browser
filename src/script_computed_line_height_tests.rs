//! Original consumers of renderer-derived resolved line height.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{font-size:20px;line-height:1.5;--Leading:2}.variable{line-height:var(--Leading)}.important{line-height:32px!important}.rollback{line-height:1.25}</style></head><body><div id=parent><div id=target></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn computed_line_height_names_used_lengths_normal_zero_and_fractional_values(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('lineHeight' in saved)||!('line-height' in saved)||'LineHeight' in saved||saved.LineHeight!==undefined)throw 'names';
if(saved.lineHeight!=='30px'||saved.getPropertyValue('lineHeight')!=='')throw 'inherited factor';
for(var e of [['normal','normal'],['1.25','25px'],['0','0px'],['-0','0px'],['0.5px','0.5px'],['150%','30px'],['2em','40px'],['2rem','32px'],['5vw','32px'],['5vh','24px'],['calc(1em + 50%)','30px'],['calc(-1px)','0px']]){
target.style.lineHeight=e[0];if(saved.lineHeight!==e[1]||saved['line-height']!==e[1]||saved.getPropertyValue('LINE-HEIGHT')!==e[1])throw 'value '+e[0]+' got '+saved.lineHeight;}
"#);
}
#[test]
fn computed_line_height_live_fonts_inheritance_variables_priority_and_shorthand(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.style.fontSize='10px';if(saved.lineHeight!=='15px')throw 'inherited number child font';
parent.style.lineHeight='150%';if(saved.lineHeight!=='30px')throw 'computed inherited percentage';
parent.style.fontSize='24px';if(saved.lineHeight!=='36px')throw 'live defining font';
parent.style.lineHeight='2em';if(saved.lineHeight!=='48px')throw 'computed inherited em';
target.className='variable';if(saved.lineHeight!=='20px')throw 'variable';parent.style.setProperty('--Leading','1.25');if(saved.lineHeight!=='12.5px')throw 'live variable';
target.className='important';target.style.lineHeight='3';if(saved.lineHeight!=='32px')throw 'important';
target.style.setProperty('line-height','2','important');if(saved.lineHeight!=='20px')throw 'inline important';
target.style.removeProperty('line-height');target.className='rollback';target.style.lineHeight='revert-layer';if(saved.lineHeight!=='12.5px')throw 'rollback';
target.className='';target.style.lineHeight='var(--missing)';if(saved.lineHeight!=='48px')throw 'invalid computed inheritance';
target.setAttribute('style','font:12px/1.5 serif');if(saved.lineHeight!=='18px')throw 'shorthand';
target.setAttribute('style','font:10px serif');if(saved.lineHeight!=='normal')throw 'shorthand reset';
target.setAttribute('style','font:inherit');if(saved.lineHeight!=='48px')throw 'shorthand inherited length';
target.setAttribute('style','font:initial');if(saved.lineHeight!=='normal')throw 'initial';
target.style.lineHeight='7px';target.style.lineHeight='-1';target.style.lineHeight='bad';if(saved.lineHeight!=='7px')throw 'invalid setter';
"#);
}
#[test]
fn computed_line_height_readonly_detached_and_conversion_guards(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);target.style.lineHeight='1.25';");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.lineHeight='normal';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(saved.lineHeight!=='25px')throw 'readonly';
parent.removeChild(target);if(saved.lineHeight!==''||saved.getPropertyValue('line-height')!=='')throw 'detached';
parent.appendChild(target);if(saved.lineHeight!=='25px')throw 'reattach';
var read=saved.getPropertyValue,hits=0,key={toString:function(){hits++;target.style.lineHeight='7px';return 'LINE-HEIGHT';}};
if(read.call(saved,key)!=='7px'||hits!==1)throw 'conversion before live read';
var failed=false;try{read.call({},key);}catch(e){failed=e instanceof TypeError;}if(!failed||hits!==1)throw 'receiver';
failed=false;try{read.call(saved,Symbol('leading'));}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'symbol';
"#);
}
#[test]
fn computed_line_height_exact_copy_work_refusal_and_funded_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.lineHeight!=='30px')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    for(expected,source)in[("30px","1.5"),("normal","normal"),("0.5px","0.5px")]{
        run(&mut d,&mut f,&mut p,&format!("target.style.lineHeight='{source}';if(saved.lineHeight!=='{expected}')throw 'warm serialization';"));
        p.begin_job();{
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
            b.state.copy_work=expected.len()-1;assert!(b.get(handle,"lineHeight").is_err());assert_eq!(b.state.copy_work,0);
            b.state.copy_work=expected.len();assert!(matches!(b.get(handle,"lineHeight").unwrap(),Value::String(s)if s==expected));assert_eq!(b.state.copy_work,0);
            let commits=b.state.dom_commits;b.state.geometry.as_mut().unwrap().invalidate();b.state.host_work=0;assert!(b.get(handle,"lineHeight").is_err());assert_eq!(b.state.dom_commits,commits);
        }
        run(&mut d,&mut f,&mut p,&format!("if(saved.lineHeight!=='{expected}')throw 'funded recovery';"));
    }
}
#[test]
fn computed_line_height_unavailable_fonts_preserve_length_provenance_and_explicit_recovery(){
    use crate::css::{compute_with_environment_and_properties,MediaEnvironment,Hover};
    let d=crate::html::parse("<html><head><style>#parent{font-size:calc(5vw + 12px);line-height:2em}#rollback{line-height:inherit}</style></head><body><div id=parent><div id=inherited style='font-size:10px'></div><div id=absolute style='line-height:7px'></div><div id=normal style='line-height:normal'></div><div id=factor style='font-size:10px;line-height:1.5'></div><div id=zero style='line-height:0'></div><div id=percentage style='line-height:150%'></div><div id=shorthand style='font:12px/2 serif'></div><div id=fontinherit style='font:inherit'></div><div id=rollback style='line-height:7px;line-height:revert-layer'></div><div id=reset style='font:12px serif'></div><div id=viewport style='line-height:5vw'></div></div></body></html>");
    let node=|id:&str|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();
    for environment in [None,Some(MediaEnvironment{width:f64::NAN,height:360.0,hover:Hover::Hover}),Some(MediaEnvironment{width:640.0,height:-1.0,hover:Hover::Hover})]{
        let computed=compute_with_environment_and_properties(&d,&HashMap::new(),None,environment);
        for(id,expected)in[("inherited",None),("absolute",Some("7px")),("normal",Some("normal")),("factor",Some("15px")),("zero",Some("0px")),("percentage",None),("shorthand",Some("24px")),("fontinherit",None),("rollback",None),("reset",Some("normal")),("viewport",None)]{
            let value=computed.computed_properties.read_presentation(node(id)).unwrap().unwrap().line_height;
            let text=line_height_text(value);
            match expected{Some(expected)=>assert_eq!(text.unwrap().text(),expected,"{id}"),None=>assert!(text.is_err(),"{id}: unavailable source must not fabricate pixels")}
        }
    }
    let computed=compute_with_environment_and_properties(&d,&HashMap::new(),None,Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover}));
    for(id,expected)in[("inherited","88px"),("percentage","66px"),("fontinherit","88px"),("rollback","88px"),("viewport","32px")]{
        assert_eq!(line_height_text(computed.computed_properties.read_presentation(node(id)).unwrap().unwrap().line_height).unwrap().text(),expected,"{id}: funded environment recovers");
    }
}
