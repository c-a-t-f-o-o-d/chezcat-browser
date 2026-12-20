//! Original consumers of renderer-derived computed paragraph indentation.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{font-size:20px;text-indent:1.5em;--Indent:calc(10% + 1em)}.variable{text-indent:var(--Indent)}.important{text-indent:32px hanging!important}.rollback{text-indent:8px each-line}</style></head><body><div id=parent><div id=target></div></div></body></html>");
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn computed_text_indent_names_lengths_percentages_calculations_and_flags(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved===getComputedStyle(target)||!('textIndent' in saved)||!('text-indent' in saved)||'TextIndent' in saved||saved.TextIndent!==undefined)throw 'names';
if(saved.textIndent!=='30px'||saved.getPropertyValue('textIndent')!=='')throw 'computed inherited length';
for(var e of [['0','0px'],['-0','0px'],['-12px','-12px'],['0.5px','0.5px'],['15%','15%'],['0%','0%'],['1.5em','30px'],['2rem','32px'],['5vw','32px'],['5vh','24px'],['calc(10% + 8px)','calc(10% + 8px)'],['calc(1em + 5%)','calc(5% + 20px)'],['calc(0% + 8px)','calc(0% + 8px)'],['calc(10% - 8px)','calc(10% - 8px)'],['hanging 24px','24px hanging'],['each-line -8px','-8px each-line'],['each-line hanging 15%','15% hanging each-line']]){
target.style.textIndent=e[0];if(saved.textIndent!==e[1]||saved['text-indent']!==e[1]||saved.getPropertyValue('TEXT-INDENT')!==e[1])throw 'value '+e[0]+' got '+saved.textIndent;}
"#);
}
#[test]
fn computed_text_indent_live_defining_fonts_variables_priority_and_rollback(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);
target.style.fontSize='10px';if(saved.textIndent!=='30px')throw 'inherited computed font length';
parent.style.fontSize='24px';if(saved.textIndent!=='36px')throw 'live defining font';
parent.style.textIndent='20%';if(saved.textIndent!=='20%')throw 'retained percentage';
target.className='variable';if(saved.textIndent!=='calc(10% + 10px)')throw 'variable';parent.style.setProperty('--Indent','12px each-line');if(saved.textIndent!=='12px each-line')throw 'live variable';
target.className='important';target.style.textIndent='3px';if(saved.textIndent!=='32px hanging')throw 'important';
target.style.setProperty('text-indent','2em each-line','important');if(saved.textIndent!=='20px each-line')throw 'inline important';
target.style.removeProperty('text-indent');target.className='rollback';target.style.textIndent='revert-layer';if(saved.textIndent!=='8px each-line')throw 'rollback';
target.className='';target.style.textIndent='var(--missing)';if(saved.textIndent!=='20%')throw 'invalid computed inheritance';
target.style.textIndent='initial';if(saved.textIndent!=='0px')throw 'initial';
for(var value of ['inherit','unset','revert','revert-layer']){target.style.textIndent=value;if(saved.textIndent!=='20%')throw 'inherited reset '+value;}
target.style.textIndent='7px';target.style.textIndent='auto';target.style.textIndent='bad';if(saved.textIndent!=='7px')throw 'invalid setter';
"#);
}
#[test]
fn computed_text_indent_readonly_detached_and_conversion_guards(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),parent=document.getElementById('parent'),saved=getComputedStyle(target);target.style.textIndent='12px hanging';");
    assert_eq!(p.console_eval(&mut d,&mut f,"saved.textIndent='0px';").errors,1);
    run(&mut d,&mut f,&mut p,r#"
if(saved.textIndent!=='12px hanging')throw 'readonly';
parent.removeChild(target);if(saved.textIndent!==''||saved.getPropertyValue('text-indent')!=='')throw 'detached';
parent.appendChild(target);if(saved.textIndent!=='12px hanging')throw 'reattach';
var read=saved.getPropertyValue,hits=0,key={toString:function(){hits++;target.style.textIndent='7px each-line';return 'TEXT-INDENT';}};
if(read.call(saved,key)!=='7px each-line'||hits!==1)throw 'conversion before live read';
var failed=false;try{read.call({},key);}catch(e){failed=e instanceof TypeError;}if(!failed||hits!==1)throw 'receiver';
failed=false;try{read.call(saved,Symbol('indent'));}catch(e){failed=e instanceof TypeError;}if(!failed)throw 'symbol';
"#);
}
#[test]
fn computed_text_indent_exact_copy_work_refusal_and_funded_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.textIndent!=='30px')throw 'warm';");
    let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("computed handle")};
    for(expected,source)in[("30px","1.5em"),("0%","0%"),("calc(10% - 8px) hanging each-line","calc(10% - 8px) each-line hanging")]{
        run(&mut d,&mut f,&mut p,&format!("target.style.textIndent='{source}';if(saved.textIndent!=='{expected}')throw 'warm serialization';"));
        p.begin_job();{
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
            b.state.copy_work=expected.len()-1;assert!(b.get(handle,"textIndent").is_err());assert_eq!(b.state.copy_work,0);
            b.state.copy_work=expected.len();assert!(matches!(b.get(handle,"textIndent").unwrap(),Value::String(s)if s==expected));assert_eq!(b.state.copy_work,0);
            let commits=b.state.dom_commits;b.state.geometry.as_mut().unwrap().invalidate();b.state.host_work=0;assert!(b.get(handle,"textIndent").is_err());assert_eq!(b.state.dom_commits,commits);
        }
        run(&mut d,&mut f,&mut p,&format!("if(saved.textIndent!=='{expected}')throw 'funded recovery';"));
    }
}
#[test]
fn computed_text_indent_unavailable_fonts_preserve_source_and_explicit_recovery(){
    use crate::css::{compute_with_environment_and_properties,MediaEnvironment,Hover};
    let d=crate::html::parse("<html><head><style>#parent{font-size:calc(5vw + 12px);text-indent:2em hanging}#rollback{text-indent:inherit}</style></head><body><div id=parent><div id=inherited style='font-size:10px'></div><div id=absolute style='text-indent:7px'></div><div id=percentage style='text-indent:15%'></div><div id=calc style='font-size:10px;text-indent:calc(10% + 1em) each-line'></div><div id=em style='text-indent:1em'></div><div id=zero style='text-indent:0em'></div><div id=rollback style='text-indent:7px;text-indent:revert-layer'></div><div id=reset style='text-indent:initial'></div><div id=viewport style='text-indent:5vw'></div></div></body></html>");
    let node=|id:&str|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();
    for environment in [None,Some(MediaEnvironment{width:f64::NAN,height:360.0,hover:Hover::Hover}),Some(MediaEnvironment{width:640.0,height:-1.0,hover:Hover::Hover})]{
        let computed=compute_with_environment_and_properties(&d,&HashMap::new(),None,environment);
        for(id,expected)in[("inherited",None),("absolute",Some("7px")),("percentage",Some("15%")),("calc",Some("calc(10% + 10px) each-line")),("em",None),("zero",Some("0px")),("rollback",None),("reset",Some("0px")),("viewport",None)]{
            let value=computed.computed_properties.read_presentation(node(id)).unwrap().unwrap().text_indent;
            let text=text_indent_text(value);
            match expected{Some(expected)=>assert_eq!(text.unwrap().text(),expected,"{id}"),None=>assert!(text.is_err(),"{id}: unavailable source must not fabricate pixels")}
        }
    }
    let computed=compute_with_environment_and_properties(&d,&HashMap::new(),None,Some(MediaEnvironment{width:640.0,height:360.0,hover:Hover::Hover}));
    for(id,expected)in[("inherited","88px hanging"),("em","44px"),("rollback","88px hanging"),("viewport","32px")]{
        assert_eq!(text_indent_text(computed.computed_properties.read_presentation(node(id)).unwrap().unwrap().text_indent).unwrap().text(),expected,"{id}: funded environment recovers");
    }
}
