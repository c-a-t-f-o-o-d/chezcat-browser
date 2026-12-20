//! Original finite indentation data and inherited-value cascade.
use super::*;
#[derive(Clone,Copy,Debug,PartialEq)]
pub(crate) struct TextIndent { pub(crate) length:Length, pub(crate) hanging:bool, pub(crate) each_line:bool }
impl Default for TextIndent {fn default()->Self{Self{length:Length::Px(0.0),hanging:false,each_line:false}}}
impl TextIndent {
 pub(super) fn inherited(parent:&Style)->Self {Self{length:custom_properties::inherited_layout_length(parent.text_indent.length,parent),..parent.text_indent}}
}
pub(super) fn parse(value:&str)->Option<TextIndent> {
 let parts=border_parts(value)?;if parts.is_empty()||parts.len()>3{return None;}
 let(mut length,mut hanging,mut each_line)=(None,false,false);
 for part in parts {
  match part {
   "hanging" if !hanging=>hanging=true,
   "each-line" if !each_line=>each_line=true,
   "hanging"|"each-line"=>return None,
   _=>{if length.is_some(){return None;}let parsed=box_spacing::length(part,true)?;if parsed==Length::Auto{return None;}length=Some(parsed);}
  }
 }
 Some(TextIndent{length:length?,hanging,each_line})
}
pub(super) fn apply_known(style:&mut Style,parent:&Style,declaration:&Declaration,inline:bool,sheet:&mut (TextIndent,bool),variables:&custom_properties::Variables,budget:&mut custom_properties::Budget,has_parent:bool)->Result<bool,()> {
 let source=&declaration.value;budget.work(source.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(source.len().saturating_mul(64))?;
 let inherited=if has_parent{(TextIndent::inherited(parent),parent.text_indent_known)}else{(TextIndent::default(),true)};
 let variable=custom_properties::has_var(source);let substituted;
 let raw=if variable{match variables.substitute(source,budget)?{Some(value)=>{substituted=value;substituted.as_str()},None=>"unset"}}else{source.as_str()};
 budget.work(raw.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(raw.len().saturating_mul(64))?;
 let value=raw.trim_ascii().to_ascii_lowercase();
 if value.contains("calc("){let(work,copies)=sizing_math::cost(&value);budget.work(work)?;budget.copy(copies)?;}
 let result=match value.as_str(){
  "initial"=>Some((TextIndent::default(),true)),
  "inherit"|"unset"|"revert"=>Some(inherited),
  "revert-layer"=>Some(if inline{*sheet}else{inherited}),
  _=>parse(&value).map(|value|(value,true)),
 };
 let accepted=if let Some((value,known))=result{style.text_indent=value;style.text_indent_known=known;true}else if variable{style.text_indent=inherited.0;style.text_indent_known=inherited.1;true}else{false};
 if accepted&&!inline{*sheet=(style.text_indent,style.text_indent_known);}
 Ok(accepted)
}
// Existing direct parser tests use a value-only checkpoint.
#[cfg(test)]
pub(super) fn apply(style:&mut Style,parent:&Style,declaration:&Declaration,inline:bool,sheet:&mut TextIndent,variables:&custom_properties::Variables,budget:&mut custom_properties::Budget,has_parent:bool)->Result<bool,()> {
 let mut checkpoint=(*sheet,true);
 let result=apply_known(style,parent,declaration,inline,&mut checkpoint,variables,budget,has_parent);
 *sheet=checkpoint.0;result
}
