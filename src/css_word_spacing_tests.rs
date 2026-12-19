//! Original admission witnesses for the accepted signed-length spacing slice.
use super::*;
fn admitted(value:&str)->Vec<(String,String,bool)>{
 let(mut work,mut copies)=(2_000_000,2_000_000);let mut meter=CssBudget::new(&mut work,&mut copies);
 inline_text_declarations(&format!("word-spacing:{value}"),&["word-spacing"],&mut meter).unwrap()
}
#[test]
fn word_spacing_grammar_original_signed_lengths_and_calc(){
 for value in ["0","8px","-8px","2em","1rem","calc(1em + 4px)","calc(-2 * 4px)"]{assert_eq!(admitted(value).len(),1,"{value}");}
}
#[test]
fn word_spacing_grammar_original_normal_wide_and_invalid_controls(){
 for value in ["normal","inherit","initial","unset","revert","revert-layer","var(--Spacing)"]{assert_eq!(admitted(value).len(),1,"{value}");}
 for value in ["auto","10%","calc(10% + 2px)","8","1px 2px","normal 1px","calc(1px + 1)","calc(1px / 0)","1px,2px"]{assert!(admitted(value).is_empty(),"{value}");}
}
