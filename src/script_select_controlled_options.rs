//! Native admitted single-select options and actual option selectedness.
//! https://html.spec.whatwg.org/multipage/form-elements.html#dom-select-options
//! https://html.spec.whatwg.org/multipage/form-elements.html#dom-option-selected
use super::*;
pub(super) const OPTIONS:&str="\0HTMLSelectElement.get.options";
pub(super) const SELECTED_OPTIONS:&str="\0HTMLSelectElement.get.selectedOptions";
pub(super) fn options_operation(method:&str)->bool{matches!(method,OPTIONS|SELECTED_OPTIONS)}
pub(super) const GET:&str="\0HTMLOptionElement.get.selected";
pub(super) const SET:&str="\0HTMLOptionElement.set.selected";
pub(super) fn operation(method:&str)->bool{matches!(method,GET|SET)}
impl Bridge<'_>{
 pub(super) fn select_options_receiver(&self,object:u32)->bool{self.concrete_html_interface(object).or_else(||self.inert_interface(object))==Some("HTMLSelectElement")}
 pub(super) fn select_selected_options_member(&self,object:u32,property:&str)->bool{property=="selectedOptions"&&self.select_options_receiver(object)}
 pub(super) fn select_selected_options_get(&mut self,object:u32)->Result<Value,String>{self.native_select_option_count(object)?;self.create_select_selected_options_collection(object)}
 pub(super) fn native_select_selected_option_handles(&mut self,object:u32)->Result<Vec<u32>,String>{
  let mut handles=self.native_select_option_handles(object)?;let node=self.node(object)?;
  let selected=self.forms.controls.get(&node).and_then(|c|c.select.as_ref()).and_then(|s|s.selected.and_then(|i|s.options.get(i))).map(|entry|node_handle(entry.node));
  handles.retain(|handle|Some(*handle)==selected);script_text_content::deadline(self.state)?;Ok(handles)
 }
 pub(super) fn select_options_member(&self,object:u32,property:&str)->bool{property=="options"&&self.select_options_receiver(object)}
 pub(super) fn validate_select_options(&self,object:u32)->Result<(),(&'static str,String)>{
  if !self.select_options_receiver(object){return Err(("TypeError","Select options requires a genuine HTML select element.".into()));}
  self.native_node_access(object)?;
  if self.is_frame_handle(object)||self.inert_node_type(object).is_some(){return Err(("NotSupportedError","Select options requires the admitted main-document native model.".into()));}Ok(())
 }
 pub(super) fn select_options_get(&mut self,object:u32)->Result<Value,String>{
  self.validate_select_options(object).map_err(|(_,message)|message)?;
  // Validate the supported source before publishing even an empty view.
  self.native_select_option_count(object)?;self.create_select_options_collection(object)
 }
 fn native_select_option_count(&mut self,object:u32)->Result<usize,String>{
  self.validate_select_options(object).map_err(|(_,message)|message)?;self.state.work(1)?;script_text_content::deadline(self.state)?;
  let node=self.node(object)?;
  if let Some(state)=self.forms.controls.get(&node).and_then(|c|c.select.as_ref()){return Ok(state.options.len());}
  let scan=self.element_attribute_source(object).ok_or("Select attribute source is unavailable.")?.iter().try_fold(1usize,|n,a|n.checked_add(a.name.bytes()).and_then(|n|n.checked_add(1))).and_then(|n|n.checked_mul(2)).ok_or("Select attribute scan work overflow.")?;self.state.work(scan)?;
  if self.doc.nodes[node].children.is_empty()&&self.doc.attr(node,"multiple").is_none()&&self.doc.attr(node,"size").is_none(){return Ok(0);}
  Err("Select options requires the supported native single-select model.".into())
 }
 pub(super) fn native_select_option_handles(&mut self,object:u32)->Result<Vec<u32>,String>{
  let count=self.native_select_option_count(object)?;self.state.work(count)?;
  let bytes=count.checked_mul(size_of::<u32>()).ok_or("Select option view storage overflow.")?;
  let available=self.state.retained_limit.saturating_sub(self.state.retained);
  if bytes>available{return Err("Select option view retained allowance exhausted.".into());}self.state.copies(bytes)?;
  let mut result=Vec::new();result.try_reserve_exact(count).map_err(|_|"Cannot reserve native option view.")?;
  if result.capacity().checked_mul(size_of::<u32>()).is_none_or(|n|n>available){return Err("Select option view retained allowance exhausted.".into());}
  let node=self.node(object)?;
  if let Some(state)=self.forms.controls.get(&node).and_then(|c|c.select.as_ref()){result.extend(state.options.iter().map(|entry|node_handle(entry.node)));}
  script_text_content::deadline(self.state)?;Ok(result)
 }
 pub(super) fn option_selected_receiver(&self,object:u32)->bool{self.option_default_selected_receiver(object)}
 pub(super) fn option_selected_member(&self,object:u32,property:&str)->bool{property=="selected"&&self.option_selected_receiver(object)}
 pub(super) fn validate_option_selected(&self,object:u32)->Result<(),(&'static str,String)>{
  if !self.option_selected_receiver(object){return Err(("TypeError","Option selectedness requires a genuine HTML option element.".into()));}
  self.native_node_access(object)?;
  if self.is_frame_handle(object)||self.inert_node_type(object).is_some(){return Err(("NotSupportedError","Option selectedness requires the admitted main-document native model.".into()));}
  Ok(())
 }
 // The list that offers this option. A list box offers none here.
 fn native_option_owner(&self,object:u32)->Option<usize>{
  let node=node_index(object)?;if !self.forms.offered_option(self.doc,node){return None;}forms::option_list(self.doc,node)
 }
 // Finding an option reads the list around it.
 fn option_state_work(&mut self,object:u32)->Result<(),String>{
  let options=node_index(object).and_then(|node|forms::option_list(self.doc,node)).and_then(|list|self.forms.controls.get(&list))
   .and_then(|control|control.select.as_ref()).map_or(0,|state|state.options.len());
  self.state.work(options.saturating_mul(2).saturating_add(128))
 }
 fn native_option_selected_target(&mut self,object:u32)->Result<(usize,usize),String>{
  self.validate_option_selected(object).map_err(|(_,message)|message)?;let node=self.node(object)?;
  let owner=self.native_option_owner(object).ok_or("Native option selection owner is unavailable.")?;
  let state=self.forms.controls[&owner].select.as_ref().unwrap();self.state.work(state.options.len().saturating_add(1))?;
  let index=state.options.iter().position(|entry|entry.node==node);script_text_content::deadline(self.state)?;
  index.map(|index|(owner,index)).ok_or_else(||"Option selectedness requires an option in the supported native single-select model.".into())
 }
 pub(super) fn option_selected_get(&mut self,object:u32)->Result<Value,String>{
  self.validate_option_selected(object).map_err(|(_,message)|message)?;self.option_state_work(object)?;
  if self.native_option_owner(object).is_none(){let node=self.node(object)?;return Ok(Value::Bool(self.forms.option_state(self.doc,node).0));}
  let(owner,index)=self.native_option_selected_target(object)?;Ok(Value::Bool(self.forms.controls[&owner].select.as_ref().unwrap().selected==Some(index)))}
 pub(super) fn option_selected_set(&mut self,object:u32,value:&Value)->Result<(),String>{
  self.validate_option_selected(object).map_err(|(_,message)|message)?;self.option_state_work(object)?;
  if self.native_option_owner(object).is_none(){let node=self.node(object)?;self.forms.choose_loose_option(node,value.truthy());return Ok(());}
  let(owner,index)=self.native_option_selected_target(object)?;let control=&self.forms.controls[&owner];let state=control.select.as_ref().unwrap();
  let selected=if value.truthy(){Some(index)}else{state.selected.filter(|current|*current!=index).or_else(||state.options.iter().position(|entry|!entry.disabled))};
  let replacement=if selected!=state.selected{
   self.state.work(self.forms.default_scan_work())?;self.forms.check_select_selection_payload(owner,selected)?;
   let state=self.forms.controls[&owner].select.as_ref().unwrap();let entry=selected.map(|i|&state.options[i]);let label=entry.map_or("",|e|e.label.as_str());let text=entry.map_or("",|e|e.value.as_str());
   let count=text.chars().count();let bytes=count.checked_mul(size_of::<char>()).and_then(|n|n.checked_add(label.len())).ok_or("Native option selection storage overflow.")?;
   let available=self.state.retained_limit.saturating_sub(self.state.retained);if bytes>available{return Err("Native option selection retained allowance exhausted.".into());}self.state.copies(bytes)?;
   let caption=script_clone_node::copy_text(label)?;let mut chars=Vec::new();chars.try_reserve_exact(count).map_err(|_|"Cannot reserve native option selection editor.")?;
   let retained=chars.capacity().checked_mul(size_of::<char>()).and_then(|n|n.checked_add(caption.capacity())).filter(|n|*n<=available).ok_or("Native option selection retained allowance exhausted.")?;
   chars.extend(text.chars());Some((caption,crate::editor::Editor{chars,cursor:count,anchor:count,offset:0,side:0},retained))
  }else{None};
  script_text_content::deadline(self.state)?;
  let control=self.forms.controls.get_mut(&owner).unwrap();let state=control.select.as_mut().unwrap();state.options[index].dirty_selected=true;state.selected=selected;
  if let Some((caption,editor,retained))=replacement{control.caption=caption;control.value=editor;self.state.retained+=retained;}
  self.forms.note_choice(owner,true);
  self.state.layout_changed();Ok(())
 }
}
