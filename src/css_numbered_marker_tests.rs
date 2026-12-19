//! Original selected predefined ordered marker grammar and inheritance witnesses.
use super::*;
fn value(source:&str,id:&str)->String {
 let d=crate::html::parse(source);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();
 format!("{:?}",compute(&d,&HashMap::new())[n].list_style)
}
#[test]
fn numbered_marker_style_admits_each_selected_predefined_name_and_case() {
 for (name,expected)in[("decimal-leading-zero","DecimalLeadingZero"),("lower-alpha","LowerAlpha"),("lower-latin","LowerLatin"),("upper-alpha","UpperAlpha"),("upper-latin","UpperLatin"),("lower-roman","LowerRoman"),("upper-roman","UpperRoman")] {
  for spelling in [name.to_owned(),name.to_ascii_uppercase()] {
   assert_eq!(value(&format!("<ol><li id=item style='list-style-type:{spelling}'>Text</li></ol>"),"item"),expected,"{spelling}");
  }
 }
}
#[test]
fn numbered_marker_style_variables_inheritance_initial_and_invalid_computed_values() {
 let source="<style>#parent{--Marker:lower-roman;list-style-type:var(--Marker)}#alias{--Marker:upper-latin;list-style-type:var(--Marker)}#fallback{list-style-type:var(--absent,decimal-leading-zero)}#invalid{--bad:bogus;list-style-type:upper-alpha;list-style-type:var(--bad)}#initial{list-style-type:initial}#inherit{list-style-type:inherit}#unset{list-style-type:unset}</style><div id=parent><span id=child></span><span id=alias></span><span id=fallback></span><span id=invalid></span><span id=initial></span><span id=inherit></span><span id=unset></span></div>";
 for(id,expected)in[("parent","LowerRoman"),("child","LowerRoman"),("alias","UpperLatin"),("fallback","DecimalLeadingZero"),("invalid","LowerRoman"),("initial","Disc"),("inherit","LowerRoman"),("unset","LowerRoman")]{assert_eq!(value(source,id),expected,"{id}");}
}
#[test]
fn numbered_marker_style_existing_invalid_and_decimal_controls() {
 for invalid in ["bogus","2","none decimal","lower-alpha upper-alpha","lower-roman,decimal","-1px"] {
  assert_eq!(value(&format!("<div id=item style='list-style-type:decimal;list-style-type:{invalid}'>Text</div>"),"item"),"Decimal");
 }
 assert_eq!(value("<div style='list-style-type:circle'><span id=item style='list-style-type:var(--absent)'></span></div>","item"),"Circle");
}

#[test]
fn numbered_marker_style_existing_rejects_multiple_recognized_longhand_tokens() {
 let source="<style>#sheet{list-style-type:decimal;list-style-type:lower-alpha upper-alpha!important}#shorthand{list-style:circle inside}</style><div id=sheet></div><div id=inline style='list-style-type:lower-roman;list-style-type:upper-alpha lower-alpha!important'></div><div id=wide style='list-style-type:upper-alpha;list-style-type:initial'></div><div id=shorthand></div>";
 for(id,expected)in[("sheet","Decimal"),("inline","LowerRoman"),("wide","Disc"),("shorthand","Circle")]{assert_eq!(value(source,id),expected,"{id}");}
}
