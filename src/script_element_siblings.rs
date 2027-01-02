//! The element siblings of a node, in every kind of document and namespace.
//! https://dom.spec.whatwg.org/#interface-nondocumenttypechildnode
use super::*;

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Family { Element, CharacterData }

pub(super) fn property(name:&str)->bool {
    matches!(name,"nextElementSibling"|"previousElementSibling")
}

pub(super) fn operation(name:&str)->Option<(Family,bool)> {
    Some(match name {
        "\0Element.get.nextElementSibling"=>(Family::Element,true),
        "\0Element.get.previousElementSibling"=>(Family::Element,false),
        "\0CharacterData.get.nextElementSibling"=>(Family::CharacterData,true),
        "\0CharacterData.get.previousElementSibling"=>(Family::CharacterData,false),
        _=>return None,
    })
}

impl Bridge<'_> {
    pub(super) fn element_sibling_family(&self,object:u32)->Option<Family> {
        if self.frame_element_sibling_receiver(object) {return Some(Family::Element);}
        if let Some(kind)=self.inert_node_type(object) {
            return match kind {1=>Some(Family::Element),3|4|7|8=>Some(Family::CharacterData),_=>None};
        }
        let node=node_index(object).filter(|&node|self.dom_accessible(node))?;
        match self.doc.nodes.get(node)?.kind {
            NodeKind::Element {..}=>Some(Family::Element),
            NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } => Some(Family::CharacterData),
            NodeKind::DocumentFragment | NodeKind::DocumentType(_)=>None,
        }
    }

    pub(super) fn element_sibling_member(&self,object:u32,name:&str)->bool {
        property(name)&&self.element_sibling_family(object).is_some()
            && !self.form_named_control(object,name)
    }

    pub(super) fn element_sibling(&mut self,object:u32,next:bool)->Result<Value,String> {
        if self.is_frame_handle(object) {return self.frame_element_sibling(object,next);}
        if self.inert_node_type(object).is_some() {return self.inert_element_sibling(object,next);}
        let node=self.dom_node(object)?;
        if self.element_sibling_family(object).is_none() {
            return Err("Element sibling access requires an Element or CharacterData node.".into());
        }
        let parent=*self.doc.nodes.parents().get(node).ok_or("Invalid element-sibling receiver index.")?;
        let Some(parent)=parent else {return Ok(Value::Null);};
        let siblings=&self.doc.nodes.get(parent).ok_or("Invalid element-sibling parent.")?.children;
        self.state.work(siblings.len().saturating_mul(2))?;
        let mut position=None;
        for (at,&child) in siblings.iter().enumerate() {
            if child>=self.doc.nodes.len() || self.doc.nodes.parent(child)!=Some(parent) {
                return Err("Element sibling parent/child identity mismatch.".into());
            }
            if child==node {
                if position.replace(at).is_some() {return Err("Repeated element-sibling receiver.".into());}
            }
        }
        let at=position.ok_or("Element sibling receiver is absent from its parent.")?;
        let count=if next {siblings.len()-at-1}else{at};
        for offset in 0..count {
            let child=siblings[if next {at+1+offset}else{at-1-offset}];
            let item=&self.doc.nodes[child];
            // Scripts do not see what has no node for them, as in nextSibling.
            if !self.dom_accessible(child) {continue;}
            match item.kind {
                NodeKind::Element {..}=>return Ok(Value::Host(node_handle(child))),
                NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentType(_) => {},
                NodeKind::DocumentFragment=>return Err("A DocumentFragment cannot be a published sibling.".into()),
            }
        }
        Ok(Value::Null)
    }

    /// The same in a template, a fragment of one, or a document that a script made.
    fn inert_element_sibling(&mut self,object:u32,next:bool)->Result<Value,String> {
        if self.element_sibling_family(object).is_none() {
            return Err("Element sibling access requires an Element or CharacterData node.".into());
        }
        let Value::Host(parent)=self.inert_get(object,"parentNode")? else {return Ok(Value::Null);};
        let count=self.inert_children(parent).map_or(0,<[u32]>::len);
        self.state.work(count.saturating_add(1))?;
        let siblings=self.inert_children(parent).ok_or("Invalid element-sibling parent.")?;
        let at=siblings.iter().position(|&child|child==object).ok_or("Element sibling receiver is absent from its parent.")?;
        let element=|child:&&u32|self.inert_node_type(**child)==Some(1);
        let found=if next {siblings[at+1..].iter().find(element)}else{siblings[..at].iter().rev().find(element)};
        Ok(found.map_or(Value::Null,|&child|Value::Host(child)))
    }
}
