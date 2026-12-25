//! Canonical Option text uses HTML-aware reads and real child replacement.
//! https://html.spec.whatwg.org/multipage/form-elements.html#dom-option-text
use super::*;
pub(super) const GET:&str="\0HTMLOptionElement.get.text";
pub(super) const SET:&str="\0HTMLOptionElement.set.text";
pub(super) fn operation(method:&str)->bool{matches!(method,GET|SET)}
impl Bridge<'_>{
 pub(super) fn option_text_receiver(&self,object:u32)->bool{self.concrete_html_interface(object).or_else(||self.inert_interface(object))==Some("HTMLOptionElement")}
 pub(super) fn option_text_member(&self,object:u32,property:&str)->bool{property=="text"&&self.option_text_receiver(object)}
 pub(super) fn validate_option_text(&self,object:u32)->Result<(),(&'static str,String)>{
  if !self.option_text_receiver(object){return Err(("TypeError","Option text requires a genuine HTML option element.".into()));}
  self.native_node_access(object)?;if self.is_frame_handle(object){return Err(("NotSupportedError","Initial child option text requires its lifecycle hooks.".into()));}Ok(())
 }
 pub(super) fn option_text_get(&mut self,object:u32)->Result<Value,String>{
  self.validate_option_text(object).map_err(|(_,message)|message)?;self.state.work(1)?;script_text_content::deadline(self.state)?;
  let text=self.html_aware_text_content(object)?;Ok(Self::dom_string_owned(text))
 }
 pub(super) fn option_text_set(&mut self,object:u32,value:&Value)->Result<(),String>{
  self.validate_option_text(object).map_err(|(_,message)|message)?;self.state.work(1)?;script_text_content::deadline(self.state)?;
  let text=self.dom_text(value)?;
  if self.inert_node_type(object)==Some(1){self.replace_inert_text_content(object,text)}else{let node=self.node(object)?;self.set_text_content(node,text)}
 }
}

#[cfg(test)]
#[path="script_select_option_text_tests.rs"]
mod native_character_data_tests;

#[cfg(test)]
#[path="script_select_grouped_option_tests.rs"]
mod grouped_option_tests;
