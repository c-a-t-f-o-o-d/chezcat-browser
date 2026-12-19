//! Native live computed text-spacing consumers.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<html><head><style>html{font-size:16px}body{margin:0;font-size:16px;line-height:24px}#parent{font-size:20px;letter-spacing:.1em;word-spacing:-.15em;--Letter:6px;--Word:4px}#target{font-size:16px;white-space:pre}.signed{letter-spacing:-2px;word-spacing:6px}.relative{letter-spacing:.5em;word-spacing:calc(1em - 2px)}.variable{letter-spacing:var(--Letter);word-spacing:var(--Word)}.initial{letter-spacing:initial;word-spacing:initial}.zero{letter-spacing:-0px;word-spacing:normal}.invalid{letter-spacing:var(--missing);word-spacing:var(--missing)}.viewport{letter-spacing:1vw;word-spacing:-2vh}</style></head><body><div id=parent><div id=target>AAA AAA</div></div></body></html>");
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
 p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
 assert_eq!(p.start(&mut d,&mut f,&[]).errors,0,"{}",p.report());(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn computed_spacing_original_names_signed_and_absolute_values(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var target=document.getElementById('target'),saved=getComputedStyle(target);
 if(saved===getComputedStyle(target)||!('letterSpacing' in saved)||!('wordSpacing' in saved)||'LetterSpacing' in saved||'wordspacing' in saved)throw 'native spacing interface';
 if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px'||saved.getPropertyValue('LETTER-SPACING')!=='2px'||saved.getPropertyValue('WoRd-SpAcInG')!=='-3px')throw 'inherited absolute spacing';
 target.className='signed';if(saved.letterSpacing!=='-2px'||saved.wordSpacing!=='6px')throw 'signed native spacing';
 target.className='relative';if(saved.letterSpacing!=='8px'||saved.wordSpacing!=='14px')throw 'computed font lengths';
 "#);
}
#[test]
fn computed_spacing_original_live_variables_fonts_and_native_positions(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.letterSpacing!=='2px')throw 'native read';");
 let delta=|d:&Document|{let l=crate::layout::build_viewport(d,640,480,1.0,&HashMap::new(),&HashMap::new());let r=l.runs.iter().find(|r|r.text.starts_with("AAA")).unwrap();r.character_x(1)-r.character_x(0)};
 assert_eq!(delta(&d),14);
 run(&mut d,&mut f,&mut p,"target.className='variable';if(saved.letterSpacing!=='6px'||saved.wordSpacing!=='4px')throw 'variable winners';");assert_eq!(delta(&d),18);
 run(&mut d,&mut f,&mut p,"parent.style.setProperty('--Letter','0.25em');parent.style.setProperty('--Word','-.5em');if(saved.letterSpacing!=='4px'||saved.wordSpacing!=='-8px')throw 'live variable';target.style.fontSize='20px';if(saved.letterSpacing!=='5px'||saved.wordSpacing!=='-10px')throw 'live font';target.style.letterSpacing='10%';if(saved.letterSpacing!=='5px')throw 'invalid preserves cascade';");
}
#[test]
fn computed_spacing_original_normal_zero_initial_and_cascade_keywords(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var target=document.getElementById('target'),saved=getComputedStyle(target);
 for(var c of ['initial','zero']){target.className=c;if(saved.letterSpacing!=='normal'||saved.wordSpacing!=='0px')throw 'zero resolved spacing';}
 target.className='invalid';if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px')throw 'invalid variable inheritance';
 target.className='signed';target.style.setProperty('letter-spacing','inherit','important');target.style.setProperty('word-spacing','initial','important');if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='0px')throw 'wide priority';
 target.style.setProperty('letter-spacing','revert-layer','important');target.style.setProperty('word-spacing','revert-layer','important');if(saved.letterSpacing!=='-2px'||saved.wordSpacing!=='6px')throw 'sheet revert layer';
 "#);
}
#[test]
fn computed_spacing_original_readonly_detached_and_reconnected_handles(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var parent=document.getElementById('parent'),target=document.getElementById('target'),saved=getComputedStyle(target),before=target.getAttribute('style');");
 for s in ["saved.letterSpacing='4px';","saved.wordSpacing='9px';"]{assert_eq!(p.console_eval(&mut d,&mut f,s).errors,1);}
 run(&mut d,&mut f,&mut p,"if(target.getAttribute('style')!==before||saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px')throw 'readonly native';parent.removeChild(target);if(!('letterSpacing' in saved)||saved.letterSpacing!==''||saved.wordSpacing!==''||saved.getPropertyValue('letter-spacing')!=='')throw 'detached';parent.appendChild(target);if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px')throw 'reconnected';");
}
#[test]
fn computed_spacing_original_exact_copy_and_css_work_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px')throw 'warm native';");
 let Value::Host(handle)=p.runtime.execute("saved",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("native declaration")};
 p.begin_job();{
 let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let commits=b.state.dom_commits;
 for(name,value)in[("letterSpacing","2px"),("wordSpacing","-3px")]{
 b.state.copy_work=value.len()-1;assert!(b.get(handle,name).is_err());assert_eq!(b.state.copy_work,0);
 b.state.copy_work=value.len();assert!(matches!(b.get(handle,name).unwrap(),Value::String(s)if s==value));assert_eq!(b.state.copy_work,0);
 }
 b.state.geometry.as_mut().unwrap().invalidate();b.state.host_work=0;assert!(b.get(handle,"letterSpacing").is_err());assert_eq!(b.state.host_work,0);assert_eq!(b.state.dom_commits,commits);
 }
 run(&mut d,&mut f,&mut p,"if(saved.letterSpacing!=='2px'||saved.wordSpacing!=='-3px')throw 'fresh job recovery';");
}
#[test]
fn computed_spacing_original_unknown_font_dependency_and_independent_recovery(){
 let many=format!("--large:{};--over:var(--large) var(--large);","x".repeat(1025));
 let mut d=crate::html::parse(&format!("<html><head><style>html{{{many}font:var(--missing,22px Refused)}}#parent{{letter-spacing:2em;word-spacing:1rem}}#target{{font:24px Absolute}}.recovered{{letter-spacing:3px;word-spacing:normal}}#independent{{font:24px Absolute;letter-spacing:.5em;word-spacing:0rem}}</style></head><body><div id=parent><div id=target>AAA</div><div id=independent>AAA</div></div></body></html>"));
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);");
 for s in ["saved.letterSpacing;","saved.wordSpacing;"]{assert_eq!(p.console_eval(&mut d,&mut f,s).errors,1);}
 run(&mut d,&mut f,&mut p,"target.className='recovered';if(saved.letterSpacing!=='3px'||saved.wordSpacing!=='0px')throw 'absolute dependency recovery';var independent=getComputedStyle(document.getElementById('independent'));if(independent.letterSpacing!=='12px'||independent.wordSpacing!=='0px')throw 'independent font and zero';");
}
#[test]
fn computed_spacing_original_viewport_lengths_follow_actual_geometry(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target');target.className='viewport';var saved=getComputedStyle(target);if(saved.letterSpacing!=='6.4px'||saved.wordSpacing!=='-9.6px')throw 'viewport spacing';");
 p.set_geometry(crate::script_geometry::Geometry::new(320,240,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
 run(&mut d,&mut f,&mut p,"if(saved.letterSpacing!=='3.2px'||saved.wordSpacing!=='-4.8px')throw 'live viewport';");
}
#[test]
fn computed_spacing_original_existing_rendering_and_custom_value_controls(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);if(saved.fontSize!=='16px'||saved.whiteSpace!=='pre'||saved.getPropertyValue('--Letter').trim()!=='6px')throw 'existing native controls';target.className='signed';if(target.style.letterSpacing!==''||saved.getPropertyValue('--Word').trim()!=='4px')throw 'specified and custom controls';");
 let l=crate::layout::build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());let r=l.runs.iter().find(|r|r.text.starts_with("AAA")).unwrap();assert_eq!(r.character_x(1)-r.character_x(0),10);assert!(!p.has_navigation_request());
}


#[test]
fn computed_spacing_candidate_unavailable_viewport_inheritance_and_independent_values(){
 let d=crate::html::parse("<html><head><style>#parent{letter-spacing:1vw;word-spacing:-2vh}#zero{letter-spacing:0em;word-spacing:normal}#pixel{letter-spacing:-3px;word-spacing:4px}</style></head><body><div id=parent><div id=inherited>AAA</div><div id=zero>AAA</div><div id=pixel>AAA</div></div></body></html>");
 let out=crate::css::compute_with_environment_and_properties(&d,&HashMap::new(),None,None);
 let node=|id|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();
 for id in ["parent","inherited"]{let v=out.computed_properties.read_presentation(node(id)).unwrap().unwrap();assert!(v.letter_spacing.is_none(),"{id}");assert!(v.word_spacing.is_none(),"{id}");}
 for(id,letter,word)in[("zero","normal","0px"),("pixel","-3px","4px")]{let v=out.computed_properties.read_presentation(node(id)).unwrap().unwrap();assert_eq!(spacing_text(v.letter_spacing,true).unwrap().text(),letter);assert_eq!(spacing_text(v.word_spacing,false).unwrap().text(),word);}
}
#[test]
fn computed_spacing_candidate_finite_extremes_zero_and_unavailable_serialization(){
 for letter in [false,true]{
  for number in [None,Some(f32::NAN),Some(f32::INFINITY),Some(f32::NEG_INFINITY)]{assert!(spacing_text(number,letter).is_err());}
  for number in [f32::MAX,-f32::MAX,f32::from_bits(1),-f32::from_bits(1),-2.5]{
   let text=spacing_text(Some(number),letter).unwrap();assert_eq!(text.text().strip_suffix("px").unwrap().parse::<f32>().unwrap().to_bits(),number.to_bits());
  }
  for zero in [0.0,-0.0]{assert_eq!(spacing_text(Some(zero),letter).unwrap().text(),if letter{"normal"}else{"0px"});}
 }
}
#[test]
fn computed_spacing_candidate_zoom_preserves_css_pixels_and_scales_native_pen(){
 let(mut d,mut f,mut p)=fixture();
 run(&mut d,&mut f,&mut p,"var target=document.getElementById('target'),saved=getComputedStyle(target);target.className='signed';if(saved.letterSpacing!=='-2px'||saved.wordSpacing!=='6px')throw 'unzoomed spacing';");
 let pen=|zoom|{let l=crate::layout::build_viewport(&d,640,480,zoom,&HashMap::new(),&HashMap::new());let r=l.runs.iter().find(|r|r.text.starts_with("AAA")).unwrap();r.character_x(1)-r.character_x(0)};
 assert_eq!(pen(1.0),10);assert_eq!(pen(2.0),20);
 p.set_geometry(crate::script_geometry::Geometry::new(640,480,2.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
 run(&mut d,&mut f,&mut p,"if(saved.letterSpacing!=='-2px'||saved.wordSpacing!=='6px')throw 'zoom preserves CSS pixels';");
}
