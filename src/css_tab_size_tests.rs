//! Original parser/cascade fixtures for inherited tab intervals.
use super::*;
fn styles(parent: &str, child: &str) -> (Style, Style) {
    let doc=crate::html::parse(&format!("<style>#p{{{parent}}}#c{{{child}}}</style><div id=p><span id=c>x</span></div>"));
    let s=compute(&doc,&HashMap::new());
    let at=|id| (0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(id)).unwrap();
    (s[at("p")].clone(),s[at("c")].clone())
}
#[test]
fn tab_size_literals_and_variables_are_inherited() {
    for (source,expected) in [("0",TabSize::Spaces(0.0)),("2.5",TabSize::Spaces(2.5)),("18px",TabSize::Length(Length::Px(18.0))),("2pt",TabSize::Length(Length::Px(96.0/36.0)))] {
        for declaration in [format!("tab-size:{source}"),format!("--tab:{source};tab-size:var(--tab)")] {
            let (parent,child)=styles(&declaration,"");assert_eq!(parent.tab_size,expected,"{declaration}");assert_eq!(child.tab_size,expected);
        }
    }
}
#[test]
fn tab_size_wide_and_invalid_values_follow_inherited_cascade() {
    for (source,expected) in [("inherit",3.0),("unset",3.0),("initial",8.0),("var(--missing)",3.0),("var(--bad)",3.0)] {
        let (_,child)=styles("tab-size:3;--bad:-1",&format!("tab-size:5;tab-size:{source}"));assert_eq!(child.tab_size,TabSize::Spaces(expected),"{source}");
    }
    for source in ["-1","-2px","20%","2 px","auto","NaN","inf","1 2","1.","1.e2","1.px"] {
        let (_,child)=styles("tab-size:3",&format!("tab-size:5;tab-size:{source}"));assert_eq!(child.tab_size,TabSize::Spaces(5.0),"{source}");
    }
}
#[test]
fn tab_size_relative_lengths_compute_before_inheritance() {
    let (parent,child)=styles("font-size:20px;tab-size:2em","font-size:10px");assert_eq!(parent.tab_size,TabSize::Length(Length::Px(40.0)));assert_eq!(child.tab_size,parent.tab_size);
    let (_,child)=styles("font-size:20px;tab-size:2","font-size:10px");assert_eq!(child.tab_size,TabSize::Spaces(2.0));
    let (_,child)=styles("font-size:20px","tab-size:2em;font-size:10px");assert_eq!(child.tab_size,TabSize::Length(Length::Px(20.0)));
}
#[test]
fn tab_size_inline_cssom_names_validate_values() {
    for value in ["8","0","2.5","12px","2em","inherit","var(--size)"] { assert_eq!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap(),vec!["tab-size"]); }
    for value in ["-1","20%","auto","2 px"] {assert!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap().is_empty());}
}

#[test]
fn tab_size_css_numeric_tokens_reject_rust_only_spellings() {
 for value in ["1.","1.e2","1.px",".px"] {
  let (_,c)=styles("tab-size:3",&format!("--tab:{value};tab-size:5;tab-size:var(--tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"{value}");
  assert!(inline_declaration_names(&format!("tab-size:{value}"),&["tab-size"],None).unwrap().is_empty());
 }
 for value in [".5","1e2","+2.5"] {let (_,c)=styles("",&format!("tab-size:{value}"));assert!(matches!(c.tab_size,TabSize::Spaces(_)));}
}

#[test]
fn tab_size_length_math_computes_and_inherits_the_defining_font() {
 for (source,expected) in [("calc(1em + 3px)",23.0),("calc(2 * 3pt)",8.0),("calc(-3px)",0.0),("calc(2rem / 2)",16.0)] {
  for source in [source.to_string(),format!("var(--tab,{source})")] {let(p,c)=styles(&format!("font-size:20px;tab-size:{source}"),"font-size:10px");assert_eq!(p.tab_size,TabSize::Length(Length::Px(expected)),"{source}");assert_eq!(c.tab_size,p.tab_size);}
 }
}
#[test]
fn tab_size_viewport_lengths_use_real_environment_before_inheritance() {
 for (width,height) in [(400.0,480.0),(800.0,600.0)] {for (source,expected) in [("5vw",width*0.05),("5vh",height*0.05),("calc(5vw + 1em)",width*0.05+20.0)] {
  let mut d=crate::html::parse(&format!("<style>#p{{font-size:20px;--tab:{source};tab-size:var(--tab)}}#c{{font-size:10px}}</style><div id=p><span id=c>x</span></div>"));d.media_environment=Some(MediaEnvironment{width:width.into(),height:height.into(),hover:Hover::Hover});let s=compute(&d,&HashMap::new());for id in ["p","c"] {let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();assert_eq!(s[n].tab_size,TabSize::Length(Length::Px(expected)),"{source}/{width}/{id}");}
 }}
}
#[test]
fn tab_size_missing_viewport_retains_unresolved_length_and_freezes_font_units() {
 let(p,c)=styles("font-size:20px;tab-size:calc(1em + 10vw)","font-size:10px");assert_eq!(p.tab_size,c.tab_size);let TabSize::Length(length)=c.tab_size else {panic!("not a length")};assert!(length.resolve(0.0,10.0,16.0).is_none());let environment=Some(MediaEnvironment{width:800.0,height:600.0,hover:Hover::Hover});assert_eq!(sizing_math::resolve_viewport(length,environment).resolve(0.0,10.0,16.0),Some(100.0));
}
#[test]
fn tab_size_length_math_cssom_validation_preserves_types_and_real_refusals() {
 for source in ["5vw","5vh","calc(1em + 3px)","calc(2 * 3pt)","calc(-3px)"] {assert_eq!(inline_declaration_names(&format!("tab-size:{source}"),&["tab-size"],None).unwrap(),vec!["tab-size"]);}
 for source in ["calc(1% - 1% + 3px)","calc(3px + 1%)","calc(2px * 3px)","calc(3px / 0)","calc(2 * 1ch)","-5vw","1 vw","calc(1px + 2)"] {let(_,c)=styles("tab-size:3",&format!("tab-size:5;tab-size:{source}"));assert_eq!(c.tab_size,TabSize::Spaces(5.0),"{source}");assert!(inline_declaration_names(&format!("tab-size:{source}"),&["tab-size"],None).unwrap().is_empty(),"{source}");let(_,c)=styles("tab-size:3",&format!("--tab:{source};tab-size:5;tab-size:var(--tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"variable/{source}");}
 let oversized=format!("calc({}1px)"," ".repeat(2_048));assert!(inline_declaration_names(&format!("tab-size:{oversized}"),&["tab-size"],None).unwrap().is_empty());
}

#[test]
fn tab_size_length_math_budget_refusal_is_distinct_and_fresh_application_recovers() {
 use custom_properties::{Budget,Variables};
 let mut parent=Style::default();parent.tab_size=TabSize::Spaces(3.0);
 let vars=Variables::default();let normalized="calc(1em + 3px)";let (math_work,math_copies)=sizing_math::cost(normalized);
 for source in ["CaLc(1em + 3px)","var(--missing,calc(1em + 3px))"] {
  let declaration=Declaration{name:"tab-size".into(),value:source.into(),important:false,stylesheet:None};let mut initial=Style::default();initial.tab_size=TabSize::Spaces(5.0);
  let mut ample=Budget::default();let mut control=initial.clone();assert_eq!(text_values::apply(&mut control,&parent,&declaration,&vars,&mut ample,true),Ok(true));let(used_work,used_copies,_,_)=ample.usage();
  let TabSize::Length(length)=control.tab_size else {panic!("missing arithmetic value")};assert_eq!(length.resolve(0.0,20.0,16.0),Some(23.0));
  // Leave enough for normalization/substitution, but remove the evaluator's
  // declared charge. Either caller allowance must produce a real refusal.
  for (work,copies) in [(used_work-math_work,8*1024*1024),(8*1024*1024,used_copies-math_copies)] {let mut budget=Budget::with_remaining(work,copies);let mut refused=initial.clone();assert_eq!(text_values::apply(&mut refused,&parent,&declaration,&vars,&mut budget,true),Err(()),"{source}/{work}/{copies}");assert_eq!(refused.tab_size,initial.tab_size);let(_,_,work_refused,copy_refused)=budget.usage();assert!(work_refused||copy_refused);let mut fresh=Budget::default();assert_eq!(text_values::apply(&mut refused,&parent,&declaration,&vars,&mut fresh,true),Ok(true));assert_eq!(refused.tab_size,control.tab_size);}
 }
 for (source,result,expected) in [("calc(2px * 3px)",false,5.0),("var(--missing,calc(2px * 3px))",true,3.0)] {let declaration=Declaration{name:"tab-size".into(),value:source.into(),important:false,stylesheet:None};let mut style=Style::default();style.tab_size=TabSize::Spaces(5.0);let mut budget=Budget::default();assert_eq!(text_values::apply(&mut style,&parent,&declaration,&vars,&mut budget,true),Ok(result));assert_eq!(style.tab_size,TabSize::Spaces(expected));let(_,_,work_refused,copy_refused)=budget.usage();assert!(!work_refused&&!copy_refused);}
}

#[test]
fn tab_size_number_math_preserves_space_counts_and_inheritance() {
 for (source,expected) in [("calc(2)",2.0),("calc(1.5 * 2)",3.0),("calc(12 / 4 + 1)",4.0),("calc(-2)",0.0),("calc(1e2 / 4)",25.0)] {for declaration in [format!("tab-size:{source}"),format!("--tab:{source};tab-size:var(--tab)")] {let(p,c)=styles(&format!("font-size:20px;{declaration}"),"font-size:10px");assert_eq!(p.tab_size,TabSize::Spaces(expected),"{source}");assert_eq!(c.tab_size,p.tab_size);let expected_names=if declaration.starts_with("--tab:"){vec!["--tab","tab-size"]}else{vec!["tab-size"]};assert_eq!(inline_declaration_names(&declaration,&["tab-size"],None).unwrap(),expected_names);}}
}
#[test]
fn tab_size_number_math_keeps_length_types_and_other_property_grammars() {
 for (source,expected) in [("calc(2)",TabSize::Spaces(2.0)),("calc(2px)",TabSize::Length(Length::Px(2.0))),("calc(0 * 2)",TabSize::Spaces(0.0)),("calc(0 * 2px)",TabSize::Length(Length::Px(0.0)))] {let(_,c)=styles("",&format!("tab-size:{source}"));assert_eq!(c.tab_size,expected,"{source}");}
 for source in ["calc(2)","calc(2 * 3)"] {assert!(box_spacing::length(source,false).is_none());let(_,c)=styles("",&format!("width:31px;width:{source};padding-left:3px;padding-left:{source};tab-size:{source}"));assert_eq!(c.width,Length::Px(31.0));assert_eq!(c.padding[3],Length::Px(3.0));}
}
#[test]
fn tab_size_number_math_invalid_types_and_ranges_preserve_cascade_rules() {
 for source in ["calc(2 / 0)","calc(2 + 3px)","calc(2px * 3px)","calc(1e999)","calc(1e39)","calc(1% - 1%)"] {let(_,c)=styles("tab-size:3",&format!("tab-size:5;tab-size:{source}"));assert_eq!(c.tab_size,TabSize::Spaces(5.0),"{source}");let(_,c)=styles("tab-size:3",&format!("--tab:{source};tab-size:5;tab-size:var(--tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"variable/{source}");assert!(inline_declaration_names(&format!("tab-size:{source}"),&["tab-size"],None).unwrap().is_empty());}
}
#[test]
fn tab_size_number_math_work_and_copy_refusals_recover_without_style_mutation() {
 use custom_properties::{Budget,Variables};let parent=Style::default();let vars=Variables::default();let(work_cost,copy_cost)=sizing_math::cost("calc(2 + 2)");
 for source in ["CaLc(2 + 2)","var(--missing,calc(2 + 2))"] {let declaration=Declaration{name:"tab-size".into(),value:source.into(),important:false,stylesheet:None};let mut original=Style::default();original.tab_size=TabSize::Spaces(5.0);let mut control=original.clone();let mut ample=Budget::default();assert_eq!(text_values::apply(&mut control,&parent,&declaration,&vars,&mut ample,true),Ok(true));assert_eq!(control.tab_size,TabSize::Spaces(4.0));let(w,c,_,_)=ample.usage();for(work,copies)in[(w-work_cost,8*1024*1024),(8*1024*1024,c-copy_cost)]{let mut style=original.clone();let mut budget=Budget::with_remaining(work,copies);assert_eq!(text_values::apply(&mut style,&parent,&declaration,&vars,&mut budget,true),Err(()));assert_eq!(style.tab_size,original.tab_size);let(_,_,wr,cr)=budget.usage();assert!(wr||cr);assert_eq!(text_values::apply(&mut style,&parent,&declaration,&vars,&mut Budget::default(),true),Ok(true));assert_eq!(style.tab_size,control.tab_size);}}
}

#[test]
fn tab_size_css_whitespace_at_native_declaration_boundaries_is_accepted() {
    for ws in [' ', '\t', '\n', '\r', '\u{000c}'] {
        let declaration=format!("{ws}TAB-SIZE{ws}:{ws}2.5{ws}!{ws}IMPORTANT{ws}");
        let (_,child)=styles("tab-size:3",&format!("tab-size:5;{declaration};tab-size:7"));
        assert_eq!(child.tab_size,TabSize::Spaces(2.5),"{ws:?}");
        assert_eq!(inline_declaration_names(&declaration,&["tab-size"],None).unwrap(),vec!["tab-size"]);
        assert!(text_values::valid("tab-size",&format!("{ws}20px{ws}")));
    }
}
#[test]
fn tab_size_non_css_whitespace_cannot_create_native_names_values_or_priorities() {
    for bad in ['\u{00a0}', '\u{2003}', '\u{000b}'] {
        let mut declarations=vec![format!("{bad}tab-size:2"),format!("tab-size{bad}:2"),format!("tab-size:2!{bad}important"),format!("tab-size:2!important{bad}")];
        for value in ["2.5","20px","calc(1em + 3px)","initial"] {
            for source in [format!("{bad}{value}"),format!("{value}{bad}")] {
                assert!(!text_values::valid("tab-size",&source),"{source:?}");
                declarations.push(format!("tab-size:{source}"));
                declarations.push(format!("tab-size:{source}!important"));
            }
        }
        declarations.push(format!("tab-size:calc(1px {bad}+ 3px)"));
        for declaration in declarations {
            let(_,child)=styles("tab-size:3",&format!("tab-size:5;{declaration}"));
            assert_eq!(child.tab_size,TabSize::Spaces(5.0),"{declaration:?}");
            assert!(inline_declaration_names(&declaration,&["tab-size"],None).unwrap().is_empty(),"{declaration:?}");
        }
    }
}
#[test]
fn tab_size_substitution_preserves_non_css_whitespace_for_native_invalid_fallback() {
    for bad in ['\u{00a0}', '\u{2003}', '\u{000b}'] {
        for value in ["2.5","20px","calc(1em + 3px)","initial"] {
            for source in [format!("{bad}{value}"),format!("{value}{bad}")] {
                for declaration in [format!("--Tab:{source};tab-size:var(--Tab)"),format!("tab-size:var(--missing,{source})")] {
                    let(_,child)=styles("tab-size:3",&format!("tab-size:5;{declaration}"));
                    assert_eq!(child.tab_size,TabSize::Spaces(3.0),"{declaration:?}");
                }
            }
        }
        let(_,child)=styles("tab-size:3",&format!("tab-size:5;tab-size:var(--missing,calc(1px {bad}+ 3px))"));
        assert_eq!(child.tab_size,TabSize::Spaces(3.0),"{bad:?}");
    }
    let(_,child)=styles("tab-size:3","--Tab: \t 2.5 \u{000c};tab-size:var(--Tab)");
    assert_eq!(child.tab_size,TabSize::Spaces(2.5));
}

#[test]
fn tab_size_physical_literals_compute_before_inheritance_and_keep_native_admission() {
 for source in ["1in", "2.54cm", "25.4mm", "101.6Q"] {
  for declaration in [format!("tab-size:{source}"),format!("--Tab:{source};tab-size:var(--Tab)")] {
   let(p,c)=styles(&format!("font-size:32px;{declaration}"),"font-size:8px");
   for size in [p.tab_size,c.tab_size] {let TabSize::Length(Length::Px(px))=size else{panic!("absolute length {source}")};assert!((px-96.0).abs()<0.001,"{source}/{px}");}
   assert!(inline_declaration_names(&declaration,&["tab-size"],None).unwrap().iter().any(|n|n=="tab-size"));
  }
 }
 let(p,c)=styles("tab-size:20000in","");assert_eq!(p.tab_size,TabSize::Length(Length::Px(100000.0)));assert_eq!(c.tab_size,p.tab_size);
 let(control,_)=styles("tab-size:20000pc","");assert_eq!(p.tab_size,control.tab_size);
}
#[test]
fn tab_size_physical_literal_invalidity_and_variables_keep_existing_cascade_rules() {
 for value in ["-1in","1 in","1cm\u{00a0}","\u{2003}1mm","1e999q","1e39in","1foo"] {
  let(_,c)=styles("tab-size:3",&format!("tab-size:5;tab-size:{value}"));assert_eq!(c.tab_size,TabSize::Spaces(5.0),"literal {value}");
  let(_,c)=styles("tab-size:3",&format!("--Tab:{value};tab-size:5;tab-size:var(--Tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"variable {value}");
 }
 for ws in [' ', '\t', '\n', '\r', '\u{000c}'] {let(_,c)=styles("",&format!("tab-size:{ws}0.5IN{ws}"));assert_eq!(c.tab_size,TabSize::Length(Length::Px(48.0)));}
 let(_,c)=styles("","width:31px;width:1in;tab-size:1in");assert_eq!(c.width,Length::Px(31.0));
}

#[test]
fn tab_size_physical_arithmetic_resolves_ratios_and_font_before_inheritance() {
 for value in ["calc(1in + 2px)","calc(2.54CM + 2px)","calc(25.4mm + 2px)","calc(101.6q + 2px)","calc(2 * calc(0.5in + 1px))"] {
  let(p,c)=styles(&format!("font-size:32px;tab-size:{value}"),"font-size:8px");
  for tab in [p.tab_size,c.tab_size] {let TabSize::Length(Length::Px(px))=tab else{panic!("{value}")};assert!((px-98.0).abs()<0.001,"{value}/{px}");}
 }
 let(p,c)=styles("font-size:20px;--Tab:calc(1in + 1em);tab-size:var(--Tab)","font-size:8px");assert_eq!(p.tab_size,TabSize::Length(Length::Px(116.0)));assert_eq!(c.tab_size,p.tab_size);
 let(_,c)=styles("","tab-size:calc(20000in)");assert_eq!(c.tab_size,TabSize::Length(Length::Px(10000.0)));
}
#[test]
fn tab_size_physical_arithmetic_keeps_types_boundaries_and_other_length_grammar() {
 for value in ["calc(1in + 1)","calc(1in * 2cm)","calc(1in / 0)","calc(1in + 0%)","calc(1 in)","calc(1in+2px)","calc(1e999in)","calc(1in \u{000b}+ 2px)"] {
  let(_,c)=styles("tab-size:3",&format!("tab-size:5;tab-size:{value}"));assert_eq!(c.tab_size,TabSize::Spaces(5.0),"{value}");
  let(_,c)=styles("tab-size:3",&format!("--Tab:{value};tab-size:var(--Tab)"));assert_eq!(c.tab_size,TabSize::Spaces(3.0),"var {value}");
 }
 let(_,c)=styles("","width:31px;width:calc(1in + 2px);tab-size:calc(1in + 2px)");assert_eq!(c.width,Length::Px(31.0));
}
