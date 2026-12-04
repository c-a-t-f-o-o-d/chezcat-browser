//! Ordered qualified attribute names from the real element storage.
use super::*;
impl Bridge<'_> {
    pub(super) fn ordinary_attribute_method(&self,object:u32,property:&str)->bool{
        self.attribute_method_member(object,property)&&!self.form_named_control(object,property)
    }
    pub(super) fn attribute_method_member(&self,object:u32,property:&str)->bool{
        if matches!(property,"hasAttributes"|"getAttributeNames"|"hasAttributeNS"|"getAttributeNS"|"getAttribute"|"hasAttribute"){return self.has_attributes_receiver(object);}
        matches!(property,"getAttributeNS"|"hasAttributeNS"|"getAttributeNodeNS"|"setAttributeNS"|"removeAttributeNS"|"getAttribute"|"getAttributeNode"|"getAttributeNames"|"hasAttributes"|"hasAttribute"|"removeAttribute"|"setAttribute"|"toggleAttribute")&&self.attribute_names_receiver(object)
    }
    pub(super) fn has_attributes_receiver(&self,object:u32)->bool {
        self.attribute_names_receiver(object)||self.frame_traversal_node_type(object)==Some(1)
    }
    pub(super) fn attribute_names_receiver(&self,object:u32)->bool {
        self.inert_node_type(object)==Some(1)||self.attr_element_receiver(object)
    }
    pub(super) fn element_attribute_source(&self,object:u32)->Option<&[crate::html::Attribute]>{
        if self.inert_node_type(object).is_some(){return self.inert_element_attributes(object);}
        let node=self.doc.nodes.get(node_index(object)?)?;
        if let NodeKind::Element{attrs,..}=&node.kind{Some(attrs)}else{None}
    }
    pub(super) fn native_has_attributes(&mut self,object:u32)->Result<Value,String>{
        if !self.has_attributes_receiver(object){return Err("hasAttributes requires a genuine Element.".into());}
        self.native_node_access(object).map_err(|(_,message)|message)?;
        script_text_content::deadline(self.state)?;
        self.state.work(1)?;
        let present=!self.attribute_list_read_source(object)?.is_empty();
        script_text_content::deadline(self.state)?;
        Ok(Value::Bool(present))
    }

    pub(super) fn attribute_list_read_source(&self,object:u32)->Result<&[crate::html::Attribute],String>{
        if let Some((owner,node))=self.frame_contains_node(object){
            let NodeKind::Element{attrs,..}=&self.contains_child_document(owner)?.nodes[node].kind else{return Err("Attribute list reads require a genuine Element.".into());};
            return Ok(attrs.as_slice());
        }
        self.element_attribute_source(object).ok_or_else(||"Element attributes are unavailable.".into())
    }

    pub(super) fn child_qualified_attribute_read(&mut self,object:u32,args:&[Value],presence:bool)->Result<Value,String>{
        self.native_node_access(object).map_err(|(_,message)|message)?;
        script_text_content::deadline(self.state)?;
        let query=script_attribute_names::converted_name(args.first().ok_or("Attribute read requires one argument.")?).map_err(|(_,message)|message)?;
        let (owner,node)=self.frame_contains_node(object).ok_or("Unknown child Element.")?;
        let document=self.contains_child_document(owner)?;
        let fold=document.kind==crate::html::DocumentKind::Html&&document.nodes[node].namespace==crate::html::Namespace::Html;
        let attrs=self.attribute_list_read_source(object)?;
        let work=attrs.iter().try_fold(attrs.len(),|work,attr|work.checked_add(attr.name.qualified.logical_bytes()).and_then(|work|work.checked_add(query.logical_bytes())).ok_or("Attribute lookup work overflow."))?;
        self.state.work(work)?;
        // Lowercase the query only; stored qualified names and raw units remain exact.
        let slot=self.attribute_list_read_source(object)?.iter().position(|attr|attr.name.qualified.view().code_units().eq(query.code_units().map(|unit|if fold&&(0x41..=0x5a).contains(&unit){unit+0x20}else{unit})));
        script_text_content::deadline(self.state)?;
        if presence{return Ok(Value::Bool(slot.is_some()));}
        let Some(slot)=slot else{return Ok(Value::Null);};
        let bytes=self.attribute_list_read_source(object)?[slot].value.logical_bytes();
        if bytes>self.state.limits.host.string_bytes{return Err("Attribute value exceeds the host string bound.".into());}
        self.state.copies(bytes)?;
        let value=Self::dom_string_copy(&self.attribute_list_read_source(object)?[slot].value)?;
        script_text_content::deadline(self.state)?;
        Ok(value)
    }

    pub(super) fn attribute_names(&mut self,object:u32)->Result<Vec<DomString>,String>{
        if !self.has_attributes_receiver(object){return Err("getAttributeNames requires a genuine Element.".into());}
        self.native_node_access(object).map_err(|(_,message)|message)?;
        script_text_content::deadline(self.state)?;
        let attrs=self.attribute_list_read_source(object)?;
        let count=attrs.len();let text=attrs.iter().map(|attr|attr.name.qualified.used_bytes()).sum::<usize>();
        self.state.work(count.saturating_add(text))?;self.state.copies(text.saturating_add(count.saturating_mul(size_of::<DomString>())))?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        count.checked_mul(size_of::<DomString>()).and_then(|bytes|bytes.checked_add(text)).filter(|bytes|*bytes<=available).ok_or("Attribute name view scratch allowance exhausted.")?;
        let mut names=Vec::new();names.try_reserve_exact(count).map_err(|_|"Could not reserve attribute name view.")?;
        let mut bytes=names.capacity().checked_mul(size_of::<DomString>()).filter(|bytes|*bytes<=available).ok_or("Attribute name view allocation exceeds allowance.")?;
        for index in 0..count {
            script_text_content::deadline(self.state)?;
            let name=&self.attribute_list_read_source(object)?[index].name.qualified;
            if name.used_bytes()>available.saturating_sub(bytes){return Err("Attribute name text allowance exhausted.".into());}
            let copied=name.try_clone()?;
            bytes=bytes.checked_add(copied.capacity()).filter(|bytes|*bytes<=available).ok_or("Attribute name text allocation exceeds allowance.")?;
            names.push(copied);
        }
        Ok(names)
    }
}
