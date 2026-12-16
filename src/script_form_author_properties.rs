//! Ordinary native form author properties preserve legacy named read authority.
use super::*;
impl Bridge<'_> {
    pub(super) fn form_author_receiver(&self, object:u32)->bool {
        self.concrete_html_interface(object)==Some("HTMLFormElement")
            && node_index(object).is_some_and(|node|
                self.doc.nodes[node].namespace==crate::html::Namespace::Html)
    }
    pub(super) fn form_author_reserved(&self, object:u32, name:&str)->bool {
        self.element_native_property(object,name) || collection_index(name).is_some()
    }
    pub(super) fn form_author_named_property(&mut self,object:u32,name:&str)->Result<bool,String> {
        self.native_node_access(object).map_err(|(_,error)|error)?;
        script_text_content::deadline(self.state)?;
        self.state.work(1)?;
        let form=self.node(object)?;
        // Reuse actual native ordered lookup, including exact DOMString names,
        // prepaid attribute comparisons and explicit duplicate-name refusal.
        Ok(!matches!(self.named_form_property(form,name)?,Value::Undefined))
    }
}
