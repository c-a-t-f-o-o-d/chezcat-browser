//! Original signed-length letter-spacing data and cascade.
use super::*;
pub(super) fn inherited(parent:&Style)->Length {
 custom_properties::inherited_layout_length(parent.letter_spacing,parent)
}
pub(super) fn parse(value:&str)->Option<Length>{
 if value=="normal"{return Some(Length::Px(0.0));}
 // This renderer currently supports length values for letter spacing.
 if value.contains('%'){return None;}
 let length=box_spacing::length(value,true)?;
 (length!=Length::Auto&&!length.has_percentage()).then_some(length)
}
pub(super) fn apply(style:&mut Style,parent:&Style,declaration:&Declaration,inline:bool,sheet:&mut Length,variables:&custom_properties::Variables,budget:&mut custom_properties::Budget,has_parent:bool)->Result<bool,()>{
 let source=&declaration.value;budget.work(source.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(source.len().saturating_mul(64))?;
 let parent_value=if has_parent{inherited(parent)}else{Length::Px(0.0)};
 let variable=custom_properties::has_var(source);let substituted;
 let raw=if variable{match variables.substitute(source,budget)?{Some(value)=>{substituted=value;substituted.as_str()},None=>"unset"}}else{source.as_str()};
 budget.work(raw.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(raw.len().saturating_mul(64))?;
 let value=raw.trim_ascii().to_ascii_lowercase();
 if value.contains("calc("){let(work,copies)=sizing_math::cost(&value);budget.work(work)?;budget.copy(copies)?;}
 let result=match value.as_str(){
  "initial"=>Some(Length::Px(0.0)),
  "inherit"|"unset"|"revert"=>Some(parent_value),
  "revert-layer"=>Some(if inline{*sheet}else{parent_value}),
  _=>parse(&value),
 };
 let accepted=if let Some(result)=result{style.letter_spacing=result;true}else if variable{style.letter_spacing=parent_value;true}else{false};
 if accepted&&!inline{*sheet=style.letter_spacing;}
 Ok(accepted)
}
