//! Native inline gap keyword invalid-value preservation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div><div id=raw-priority style='display:block;display:nonsense!important'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_raw_admission_original_read(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','width:12px');if(s.width!=='12px')throw 'native raw read positive';t.setAttribute('style','width:12px;width:nonsense');if(s.getPropertyValue('width')!=='12px')throw 'invalid raw value masked valid declaration';");}
#[test]
fn css_raw_admission_original_priority(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','display:block');if(s.display!=='block'||s.getPropertyPriority('display')!=='')throw 'native raw priority positive';s=document.getElementById('raw-priority').style;if(s.getPropertyPriority('display')!=='')throw 'invalid raw value supplied priority';");}
#[test]
fn css_raw_admission_original_removal(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','font-size:16px');if(s.fontSize!=='16px')throw 'native raw removal positive';t.setAttribute('style','font-size:16px;font-size:nonsense');if(s.removeProperty('font-size')!=='16px')throw 'invalid raw value supplied removal result';");}

fn raw_fixture(style: &str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!(r#"<!doctype html><html><body><div id=target style="{style}"></div></body></html>"#));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
const CASES: &[(&str,&str,&str)] = &[
    ("width","12px","nonsense"),
    ("height","12px","nonsense"),
    ("min-width","12px","nonsense"),
    ("min-height","12px","nonsense"),
    ("max-width","12px","nonsense"),
    ("max-height","12px","nonsense"),
    ("margin-top","-3px","none"),
    ("margin-right","-3px","none"),
    ("margin-bottom","-3px","none"),
    ("margin-left","-3px","none"),
    ("padding-top","3px","auto"),
    ("padding-right","3px","auto"),
    ("padding-bottom","3px","auto"),
    ("padding-left","3px","auto"),
    ("top","12px","nonsense"),
    ("right","12px","nonsense"),
    ("bottom","12px","nonsense"),
    ("left","12px","nonsense"),
    ("inset","12px","nonsense"),
    ("font-family","serif","12"),
    ("font-style","italic","nonsense"),
    ("font-weight","600","1001"),
    ("font-size","12px","nonsense"),
    ("line-height","1.5","-1"),
    ("flex-direction","row","nonsense"),
    ("flex-wrap","wrap","nonsense"),
    ("flex-grow","1","-1"),
    ("flex-shrink","1","-1"),
    ("flex-basis","12px","nonsense"),
    ("display","block","nonsense"),
    ("box-sizing","border-box","nonsense"),
    ("align-items","center","nonsense"),
    ("align-self","auto","nonsense"),
    ("justify-content","center","nonsense"),
    ("background-position","left top","nonsense"),
    ("background-repeat","repeat","nonsense"),
    ("background-size","12px auto","nonsense"),
    ("gap","2px 3px","none"),
    ("row-gap","12px","nonsense"),
    ("column-gap","12px","nonsense"),
    ("margin","5px 7px","none"),
    ("padding","3px 4px","auto"),
    ("flex","1 0 12px","nonsense"),
    ("text-align","center","nonsense"),
];

#[test]
fn css_raw_admission_all_finite_properties_ignore_invalid_important_values_and_remove_valid_winner(){
for &(name,good,bad) in CASES {let source=format!("{name}:{good};{name}:{bad}!important");let(mut d,mut f,mut p)=raw_fixture(&source);let script=r#"
var t=document.getElementById('target'),s=t.style,name=PROPERTY_JSON,good=VALUE_JSON,before=t.getAttribute('style'),observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});
if(s.getPropertyValue(name)!==good||s[name]!==good||s.getPropertyPriority(name)!==''||s.length===0)throw 'invalid raw winner';if(t.getAttribute('style')!==before||observer.takeRecords().length)throw 'read mutated raw style';if(s.removeProperty(name)!==good||s.getPropertyValue(name)!==''||observer.takeRecords().length!==1)throw 'raw removal result/observation';
"#.replace("PROPERTY_JSON",&format!("{name:?}")).replace("VALUE_JSON",&format!("{good:?}"));run(&mut d,&mut f,&mut p,&script);}}
#[test]
fn css_raw_admission_invalid_only_blocks_have_no_values_priorities_names_or_mutations(){
for &(name,_,bad) in CASES {let source=format!("{name}:{bad}!important");let(mut d,mut f,mut p)=raw_fixture(&source);let script=r#"
var t=document.getElementById('target'),s=t.style,name=PROPERTY_JSON,before=t.getAttribute('style'),observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});if(s.getPropertyValue(name)!==''||s.getPropertyPriority(name)!==''||s.length!==0||s.cssText!=='')throw 'invalid only declaration exposed';if(s.removeProperty(name)!==''||t.getAttribute('style')!==before||observer.takeRecords().length)throw 'invalid only remove mutated';
"#.replace("PROPERTY_JSON",&format!("{name:?}"));run(&mut d,&mut f,&mut p,&script);}}
#[test]
fn css_raw_admission_valid_wide_variables_comments_priorities_and_custom_controls(){
for &(name,_,_) in CASES {for value in ["inherit","initial","unset","revert","revert-layer","var(--Raw)"] {let source=format!("--Raw:12px;{name}:{value}!important");let(mut d,mut f,mut p)=raw_fixture(&source);let script=r#"var s=document.getElementById('target').style;if(s.getPropertyValue(PROPERTY_JSON)!==VALUE_JSON||s.getPropertyPriority(PROPERTY_JSON)!=='important')throw 'raw valid grammar control';"#.replace("PROPERTY_JSON",&format!("{name:?}")).replace("VALUE_JSON",&format!("{value:?}"));run(&mut d,&mut f,&mut p,&script);}}
let(mut d,mut f,mut p)=raw_fixture("width:/* kept */12px!important;width:24px;--Raw:/* Raw */red;--raw:blue");run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.width!=='12px'||s.getPropertyPriority('width')!=='important'||s.getPropertyValue('--Raw').indexOf('/* Raw */')<0||s.getPropertyValue('--raw').trim()!=='blue')throw 'raw comment/priority/custom control';");}
#[test]
fn css_raw_admission_real_work_copy_refusal_and_fresh_job_recovery(){let(mut d,mut f,mut p)=raw_fixture("width:12px;width:nonsense");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0};let commits=p.state.dom_commits;assert!(winner(&before,"width",&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);}
p.begin_job();run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.width!=='12px'||s.removeProperty('width')!=='12px'||s.width!=='')throw 'raw fresh job recovery';");}
