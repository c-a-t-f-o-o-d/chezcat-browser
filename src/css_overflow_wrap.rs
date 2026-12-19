//! Original inherited emergency-wrapping keyword and cascade data.
use super::*;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowWrap { #[default] Normal, BreakWord, Anywhere }
impl OverflowWrap {
 pub(crate) fn parse(value:&str)->Option<Self>{
  if value.eq_ignore_ascii_case("normal"){Some(Self::Normal)}
  else if value.eq_ignore_ascii_case("break-word"){Some(Self::BreakWord)}
  else if value.eq_ignore_ascii_case("anywhere"){Some(Self::Anywhere)}
  else{None}
 }
 pub(crate) fn text(self)->&'static str{match self{Self::Normal=>"normal",Self::BreakWord=>"break-word",Self::Anywhere=>"anywhere"}}
 pub(crate) fn enabled(self,space:WhiteSpace)->bool{
  self!=Self::Normal&&!matches!(space,WhiteSpace::NoWrap|WhiteSpace::Pre|WhiteSpace::PreLineNoWrap|WhiteSpace::BreakSpacesNoWrap)
 }
}
pub(super) fn valid(source:&str)->bool{
 let value=easing_trim(source);
 OverflowWrap::parse(value).is_some()||["initial","inherit","unset","revert","revert-layer"].iter().any(|wide|value.eq_ignore_ascii_case(wide))||custom_properties::has_var(value)&&custom_properties::valid_syntax(value)
}
pub(super) fn apply(style:&mut Style,parent:&Style,declaration:&Declaration,inline:bool,sheet:&mut OverflowWrap,variables:&custom_properties::Variables,budget:&mut custom_properties::Budget,has_parent:bool)->Result<bool,()>{
 let source=&declaration.value;
 budget.work(source.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(source.len().saturating_mul(64))?;
 let inherited=if has_parent{parent.overflow_wrap}else{OverflowWrap::Normal};
 let variable=custom_properties::has_var(source);let substituted;
 let raw=if variable{match variables.substitute(source,budget)?{Some(value)=>{substituted=value;substituted.as_str()},None=>"unset"}}else{source.as_str()};
 budget.work(raw.len().max(1).div_ceil(64).saturating_mul(512))?;budget.copy(raw.len().saturating_mul(64))?;
 let value=easing_trim(raw);
 let result=if value.eq_ignore_ascii_case("initial"){Some(OverflowWrap::Normal)}
 else if ["inherit","unset","revert"].iter().any(|wide|value.eq_ignore_ascii_case(wide)){Some(inherited)}
 else if value.eq_ignore_ascii_case("revert-layer"){Some(if inline{*sheet}else{inherited})}
 else{OverflowWrap::parse(value)};
 let accepted=if let Some(value)=result{style.overflow_wrap=value;true}else if variable{style.overflow_wrap=inherited;true}else{false};
 if accepted&&!inline{*sheet=style.overflow_wrap;}Ok(accepted)
}
