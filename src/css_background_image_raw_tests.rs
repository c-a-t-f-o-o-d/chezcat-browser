use super::*;
const SUPPORTED:&[&str]=&["background-image"];
#[test]
fn css_background_image_raw_priority_and_names_skip_invalid_later_values(){
 for bad in ["nonsense","url()","url(a.ppm),url(b.ppm)","linear-gradient(red,blue)"] {let source=format!("background-image:url(Kept.PPM);background-image:{bad}!important");let(mut work,mut copies)=(1_000_000,1_000_000);let mut meter=CssBudget::new(&mut work,&mut copies);assert!(!inline_declaration_priority(&source,SUPPORTED,"background-image",Some(&mut meter)).unwrap());assert_eq!(inline_declaration_names(&source,SUPPORTED,Some(&mut meter)).unwrap(),["background-image"]);let source=format!("background-image:{bad}!important");assert!(!inline_declaration_priority(&source,SUPPORTED,"background-image",Some(&mut meter)).unwrap());assert!(inline_declaration_names(&source,SUPPORTED,Some(&mut meter)).unwrap().is_empty());}
}
#[test]
fn css_background_image_raw_whole_block_keeps_values_for_the_authoritative_mutation_guard(){
 for bad in ["nonsense","url()","url(a.ppm),url(b.ppm)","linear-gradient(red,blue)"]{let source=format!("background-image:{bad}");let(mut work,mut copies)=(1_000_000,1_000_000);let mut meter=CssBudget::new(&mut work,&mut copies);assert_eq!(inline_text_declarations(&source,SUPPORTED,&mut meter).unwrap(),[("background-image".to_owned(),bad.to_owned(),false)]);}
}
#[test]
fn css_background_image_raw_valid_value_controls_and_actual_budget_refusals(){
 for value in ["none","initial","inherit","unset","revert","revert-layer","var(--Image)","URL(\"MiXeD.PPM\")",r#"url("Pixels/\43 orner.PPM")"#]{assert!(inline_background_image_value(value),"{value}");}
 for copies in [false,true]{let(mut work,mut copied)=if copies{(1_000_000,0)}else{(0,1_000_000)};let mut meter=CssBudget::new(&mut work,&mut copied);assert!(inline_declaration_priority("background-image:url(Kept.PPM)",SUPPORTED,"background-image",Some(&mut meter)).is_err());}
}
