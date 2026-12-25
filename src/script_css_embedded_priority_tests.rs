//! Native CSS value embedded-priority invalid no-ops.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_embedded_priority_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','');if(s.width!=='10px')throw 'supported width';var before=t.getAttribute('style');s.setProperty('width','20px !important','');if(t.getAttribute('style')!==before||s.width!=='10px')throw 'embedded priority changed width';");}
#[test]
fn css_embedded_priority_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.fontSize!=='20px')throw 'supported font';var before=t.getAttribute('style');s.fontSize='30px !IMPORTANT';if(t.getAttribute('style')!==before||s.fontSize!=='20px')throw 'embedded priority changed font';");}
#[test]
fn css_embedded_priority_original_delimiters(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'supported important width';var before=t.getAttribute('style');s.setProperty('width','20px !/**/important','important');if(t.getAttribute('style')!==before)throw 'embedded priority changed important style';");}

#[test]
fn css_embedded_priority_matrix_preserves_declarations_observers_and_exact_empty(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;s.setProperty('width','10px','important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var value of ['20px !important','20px!important','20px !IMPORTANT','20px ! important','20px !/**/important','20px !important/**/','20px !\timportant\n']){s.setProperty('width',value,'');s.setProperty('width',value,'important');s.width=value;s.fontSize=value;}
for(var pair of [['color','blue !important'],['opacity','0.75 !important'],['order','3 !important'],['z-index','7 !important'],['font-family','"Page Face" !important'],['white-space','nowrap !important'],['background-image','url(Picture.PPM) !important']]){s.setProperty(pair[0],pair[1],'');}
if(t.getAttribute('style')!==before||s.width!=='10px'||s.fontSize!=='20px'||s.getPropertyPriority('width')!=='important'||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'embedded value mutation';
s.setProperty('width','20px','IMPORTANT');if(s.width!=='20px'||s.getPropertyPriority('width')!=='important'||observer.takeRecords().length!==1)throw 'separate priority argument';s.setProperty('width','','urgent');if(s.width!==''||observer.takeRecords().length!==1)throw 'exact empty removal';
"#);}
#[test]
fn css_embedded_priority_entry_paths_conversions_url_and_custom_boundaries(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;s.cssText='width:10px !important;font-size:20px';if(s.width!=='10px'||s.getPropertyPriority('width')!=='important'||s.fontSize!=='20px')throw 'authored priority positive';
s.backgroundImage='URL("Pixels/MiXeD.PPM?Token=Keep;Part=Two!important")';if(s.backgroundImage!=='URL("Pixels/MiXeD.PPM?Token=Keep;Part=Two!important")')throw 'URL payload retained';s.fontFamily='"Page Face", serif';if(s.fontFamily!=='"Page Face", serif')throw 'quoted font positive';
s.setProperty('--Tone','blue','important');if(s.getPropertyValue('--Tone').trim()!=='blue'||s.getPropertyPriority('--Tone')!=='important')throw 'custom positive';var before=t.getAttribute('style'),events=[];
var name={toString:function(){events.push('name');return 'width';}},value={toString:function(){events.push('value');return '20px !important';}},priority={toString:function(){events.push('priority');return '';}};
s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'conversion order';events=[];s.width=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.width=abrupt;throw 'abrupt missing';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.width=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'Symbol or abrupt mutation';
"#);}
#[test]
fn css_embedded_priority_real_scan_copy_refusal_other_grammar_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
p.begin_job();let value="30px !important";p.state.host_work=value.len();let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"font-size",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);drop(b);
p.begin_job();p.state.copy_work=0;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"font-size","30px !/**/important","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["20px !urgent","20px !important trailing","bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"width",value,"").is_ok(),"{value}");}b.set_style(n,"--Tone","blue !important","").unwrap();assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);
    // In a string it is a part of the name.
    b.set_style(n,"font-family","\"!important\"","").unwrap();assert_eq!(b.doc.attr(n,"style"),Some(format!("{before};font-family:\"!important\";").as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.fontSize='30px !important';if(s.fontSize!=='20px')throw 'fresh no-op recovery';s.setProperty('width','10px','important');if(s.width!=='10px'||s.getPropertyPriority('width')!=='important')throw 'valid write recovery';");}
