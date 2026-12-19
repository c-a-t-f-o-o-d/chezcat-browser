//! Original shared finite indentation admission witnesses.
use super::*;
fn admitted(value:&str)->Vec<(String,String,bool)> {
 let(mut work,mut copies)=(2_000_000,2_000_000);let mut meter=CssBudget::new(&mut work,&mut copies);
 inline_text_declarations(&format!("text-indent:{value}"),&["text-indent"],&mut meter).unwrap()
}
#[test]
fn text_indent_grammar_original_invalid_complete_values_are_ignored() {
 for value in ["auto","normal","12","1px 2px","hanging","each-line","1px hanging hanging","1px each-line each-line","initial hanging","calc(1px + 1)","1px,2px"] {
  assert!(admitted(value).is_empty(),"{value}");
 }
}
#[test]
fn text_indent_grammar_original_positive_and_wide_controls() {
 for value in ["0","24px","-8px","10%","2em","1rem","calc(10% + 8px)","24px hanging","each-line 24px hanging","24px hanging each-line","initial","inherit","unset","revert","revert-layer","var(--Indent)"] {
  assert_eq!(admitted(value).len(),1,"{value}");
 }
}
