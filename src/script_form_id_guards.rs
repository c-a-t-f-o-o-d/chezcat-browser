//! The controls that name their form with a `form` attribute.
use super::*;
/// The controls whose `form` attribute is one of these identifiers.
pub(super) fn associated(doc:&Document,forms:&Forms,state:&mut State,keys:[Option<&DomString>;2])->Result<Vec<usize>,String>{
 let mut found=Vec::new();
 for &node in forms.controls.keys(){
  let item=doc.nodes.get(node).ok_or("Explicit form control node is unavailable.")?;
  let NodeKind::Element{attrs,..}=&item.kind else{return Err("Explicit form control is not an Element.".into())};
  state.work(attrs.len().saturating_add(1))?;
  for attr in attrs{
   state.work(attr.name.bytes().saturating_add(1))?;
   if !attr.name.html_is("form"){continue;}
   if !attr.value.is_empty(){
    for key in keys.into_iter().flatten(){
     state.work(attr.value.logical_bytes().min(key.logical_bytes()).saturating_add(1))?;
     if &attr.value==key{
      found.try_reserve(1).map_err(|_|"Cannot reserve the controls of a form.")?;found.push(node);
      break;
     }
    }
   }
   break;
  }
 }
 Ok(found)
}
impl Bridge<'_>{
 /// Find the forms of controls with a `form` attribute again after a change of
 /// the tree. The nodes are those that came into it, and the change has paid
 /// for them. The tree has changed already, so the search takes the work that
 /// is left and never fails for want of it.
 pub(super) fn settle_form_owners(&mut self,nodes:impl ExactSizeIterator<Item=usize>)->Result<(),String>{
  if !self.forms.explicit{
   for node in nodes{if self.forms.controls.contains_key(&node)&&self.doc.attr(node,"form").is_some(){self.forms.explicit=true;break;}}
   if !self.forms.explicit{return Ok(());}
  }
  self.state.host_work=self.state.host_work.saturating_sub(self.forms.controls.len());
  let controls:Vec<_>=self.forms.controls.keys().copied().filter(|&node|self.doc.attr(node,"form").is_some()).collect();
  self.reset_form_owners(&controls)
 }
 pub(super) fn reset_form_owners(&mut self,controls:&[usize])->Result<(),String>{
  self.state.rebuild(self.doc)?;
  let (doc,state)=(&*self.doc,&mut *self.state);
  self.forms.reset_owners(doc,controls,|id|state.document_id(doc,id.view()))
 }
}
