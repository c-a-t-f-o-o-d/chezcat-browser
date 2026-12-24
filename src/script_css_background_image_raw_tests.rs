//! Native raw background image declaration admission.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div><div id=raw style='background-image:url(Kept.PPM);background-image:nonsense!important'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_background_image_raw_original_read(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.backgroundImage='url(Kept.PPM)';if(s.backgroundImage!=='url(Kept.PPM)')throw 'native image positive';var raw=document.getElementById('raw').style;if(raw.getPropertyValue('background-image')!=='url(Kept.PPM)')throw 'invalid raw background image masked valid';");}
#[test]
fn css_background_image_raw_original_priority(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.backgroundImage='url(Kept.PPM)';if(s.backgroundImage!=='url(Kept.PPM)')throw 'native image positive';var raw=document.getElementById('raw').style;if(raw.getPropertyPriority('background-image')!=='')throw 'invalid raw background image priority';");}
#[test]
fn css_background_image_raw_original_removal(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.backgroundImage='url(Kept.PPM)';if(s.backgroundImage!=='url(Kept.PPM)')throw 'native image positive';var raw=document.getElementById('raw').style;if(raw.removeProperty('background-image')!=='url(Kept.PPM)')throw 'invalid raw background image removal';");}

fn raw_fixture(style:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!(r#"<html><body><div id=target style='{style}'></div></body></html>"#));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}

#[test]
fn css_background_image_raw_invalid_matrix_keeps_values_priorities_indices_and_removal(){
 for bad in ["nonsense","url()","url(a.ppm) red","url(a.ppm),url(b.ppm)","linear-gradient(red,blue)"] {
  let(mut d,mut f,mut p)=raw_fixture(&format!("background-image:url(Kept.PPM);background-image:{bad}!important"));
  run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.backgroundImage!=='url(Kept.PPM)'||s.getPropertyPriority('background-image')!==''||s.length!==1||s[0]!=='background-image')throw 'raw image precedence';if(s.removeProperty('background-image')!=='url(Kept.PPM)'||s.backgroundImage!==''||s.length!==0)throw 'raw image removal';");
  let(mut d,mut f,mut p)=raw_fixture(&format!("background-image:{bad}!important"));
  run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style,before=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});if(s.backgroundImage!==''||s.getPropertyPriority('background-image')!==''||s.length!==0||s[0]!==undefined)throw 'invalid only raw image';if(s.removeProperty('background-image')!==''||t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid only removal changed state';");
 }
}
#[test]
fn css_background_image_raw_valid_urls_keywords_variables_case_and_custom_names(){
 for value in ["none","NoNe","inherit","initial","unset","revert","revert-layer","var(--Image)","URL(\"MiXeD/Case.PPM?A=1;B=2!Bang\")",r#"url("Pixels/\43 orner.PPM")"#,"url(../Textures/Camel.ppm?V=AbC#Part)"] {
  let(mut d,mut f,mut p)=raw_fixture(&format!("background-image:{value}!important;--Image:none;--image:blue"));
  let script=format!("var s=document.getElementById('target').style;if(s.backgroundImage!=={}||s.getPropertyPriority('background-image')!=='important'||s.length!==3||s.getPropertyValue('--Image').trim()!=='none'||s.getPropertyValue('--image').trim()!=='blue')throw 'raw image positive';",format!("{:?}",value));
  run(&mut d,&mut f,&mut p,&script);
 }
}
#[test]
fn css_background_image_raw_typed_and_whole_block_refusals_stay_atomic_then_recover(){
 let(mut d,mut f,mut p)=raw_fixture("background-image:url(Kept.PPM)");
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
 let before=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;
 for bad in ["nonsense","url()","url(a.ppm),url(b.ppm)","linear-gradient(red,blue)"] {
  let source=format!("document.getElementById('target').style.backgroundImage={bad:?};");
  let outcome=p.console_eval(&mut d,&mut f,&source);
  assert_eq!(outcome.errors,0,"An unsupported image is ignored for {source}: {}",p.report());
  assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);
 }
 for bad in ["nonsense","url()","url(a.ppm),url(b.ppm)","linear-gradient(red,blue)"] {
  run(&mut d,&mut f,&mut p,&format!("document.getElementById('target').style.cssText={:?};",format!("color:red;background-image:{bad}")));
  assert_eq!(d.attr(n,"style"),Some("color: red;"),"{bad}");
 }
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.backgroundImage='url(New.PPM)';if(s.backgroundImage!=='url(New.PPM)')throw 'fresh image recovery';");
}

#[test]
fn css_background_image_raw_real_source_work_copy_refusal_and_fresh_recovery(){
 let(mut d,mut f,mut p)=raw_fixture("background-image:url(Kept.PPM)");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let commits=p.state.dom_commits;assert!(winner(&before,"background-image",&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);}
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.backgroundImage!=='url(Kept.PPM)')throw 'fresh read recovery';s.backgroundImage='none';if(s.backgroundImage!=='none')throw 'fresh write recovery';");
}
