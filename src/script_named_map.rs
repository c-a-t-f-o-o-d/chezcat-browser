//! Live NamedNodeMap view over the element's real attribute list.
//! SameObject handles need no second attribute cache. Named reads use the
//! existing non-override legacy lookup and stable Attr materialization. Complete
//! own-key enumeration remains explicitly unsupported.
use super::*;

const BASE: u32 = 0xc000_0000;
const INERT_BASE:u32=0xc100_0000;
pub(super) fn element(handle:u32)->Option<u32>{
    if (BASE..BASE+NODE_HANDLES).contains(&handle){Some(node_handle((handle-BASE) as usize))}
    else if (INERT_BASE+1..INERT_BASE+(script_inert_documents::ENTRY_END-script_inert_documents::MAIN_IMPLEMENTATION)).contains(&handle){Some(script_inert_documents::MAIN_IMPLEMENTATION+(handle-INERT_BASE))}
    else{None}
}
pub(super) fn handle(element:u32)->u32 {
    if node_index(element).is_some(){BASE+(element-NODE_BASE)}else{INERT_BASE+(element-script_inert_documents::MAIN_IMPLEMENTATION)}
}
pub(super) fn method(name: &str) -> Option<&'static str> {
    match name {
        "item" => Some("item"),
        "getNamedItem" => Some("getNamedItem"),
        "getNamedItemNS" => Some("getNamedItemNS"),
        "setNamedItem" => Some("setNamedItem"),
        "setNamedItemNS" => Some("setNamedItemNS"),
        "removeNamedItem" => Some("removeNamedItem"),
        "removeNamedItemNS" => Some("removeNamedItemNS"),
        _ => None,
    }
}

impl Bridge<'_> {
    pub(super) fn named_map_receiver(&self, object: u32) -> bool {
        element(object).is_some_and(|owner| self.inert_node_type(owner)==Some(1)||self.class_list_element_receiver(owner))
    }
    fn named_map_owner(&mut self, object: u32) -> Result<u32, String> {
        let owner = element(object).ok_or("Invalid NamedNodeMap handle.")?;
        if self.inert_node_type(owner)==Some(1){return Ok(owner);}
        self.attr_element_node(owner).map(node_handle)
    }
    pub(super) fn named_map_removal(&mut self,object:u32,expanded:bool,args:&[Value])->Result<(u32,Option<u32>),String>{
        let owner=self.named_map_owner(object)?;
        script_text_content::deadline(self.state)?;self.state.work(1)?;
        let attr=if expanded{self.get_attribute_node_ns(owner,args)?}else{self.get_attribute_node(owner,args)?};
        script_text_content::deadline(self.state)?;
        Ok((owner,match attr{Value::Host(handle)=>Some(handle),Value::Null=>None,_=>return Err("Native attribute lookup returned an invalid value.".into())}))
    }
    // Supported names are exact qualified names, not getNamedItem's folded
    // argument. A borrowed live slot avoids allocating Attrs for presence.
    fn named_map_named_slot(&mut self,object:u32,name:crate::dom_string::DomStringRef<'_>)->Result<(u32,Option<usize>),String>{
        let owner=self.named_map_owner(object)?;
        script_text_content::deadline(self.state)?;
        self.state.work(name.logical_bytes().saturating_add(1))?;
        // Parked inert elements can have a main-range handle. Their main slot
        // is only a placeholder; inspect real inert ownership before that range.
        let html=if self.inert_node_type(owner)==Some(1){self.inert_document_kind_for_node(owner)==Some(crate::html::DocumentKind::Html)&&matches!(self.inert_get(owner,"namespaceURI")?,Value::String(ref uri) if uri=="http://www.w3.org/1999/xhtml")}
            else{let node=self.attr_element_node(owner)?;self.doc.kind==crate::html::DocumentKind::Html&&self.doc.nodes[node].namespace==crate::html::Namespace::Html};
        if html&&name.code_units().any(|unit|(0x41..=0x5a).contains(&unit)){return Ok((owner,None));}
        let attrs=self.element_attribute_source(owner).ok_or("NamedNodeMap owner attributes are unavailable.")?;
        let work=attrs.iter().fold(attrs.len(),|n,attr|n.saturating_add(attr.name.qualified.logical_bytes()));
        self.state.work(work)?;
        let slot=self.element_attribute_source(owner).ok_or("NamedNodeMap owner attributes are unavailable.")?.iter().position(|attr|attr.name.qualified.view().same_units(name));
        script_text_content::deadline(self.state)?;
        Ok((owner,slot))
    }
    pub(super) fn named_map_property(&mut self,object:u32,name:crate::dom_string::DomStringRef<'_>)->Result<Value,String>{
        let(owner,slot)=self.named_map_named_slot(object,name)?;
        let value=self.lookup_owner_attribute_node_at(owner,slot)?;
        Ok(if matches!(value,Value::Null){Value::Undefined}else{value})
    }
    pub(super) fn named_map_presence(&mut self,object:u32,name:crate::dom_string::DomStringRef<'_>)->Result<bool,String>{self.named_map_named_slot(object,name).map(|(_,slot)|slot.is_some())}
    pub(super) fn named_map_get(&mut self, object: u32, property: &str) -> Result<Value, String> {
        let owner = self.named_map_owner(object)?;
        self.state.work(1)?;
        let attrs=self.element_attribute_source(owner).ok_or("NamedNodeMap owner attributes are unavailable.")?;
        if property == "length" { return Ok(Value::Number(attrs.len() as f64)); }
        if let Some(index) = collection_index(property) {
            let slot = (index < attrs.len()).then_some(index);
            let value = self.lookup_owner_attribute_node_at(owner, slot)?;
            return Ok(if matches!(value, Value::Null) { Value::Undefined } else { value });
        }
        if matches!(property, "constructor" | "__proto__" | "prototype") {
            return Err("NamedNodeMap interface constructor/prototype access is not implemented.".into());
        }
        // Runtime legacy lookup checks the actual ordinary prototype chain first.
        // Direct host callers do not expose Object prototype functions.
        if matches!(property, "toString" | "toLocaleString" | "valueOf" | "hasOwnProperty" | "isPrototypeOf" | "propertyIsEnumerable" | "__defineGetter__" | "__defineSetter__" | "__lookupGetter__" | "__lookupSetter__") {
            return Ok(Value::Undefined);
        }
        self.named_map_property(object,crate::dom_string::DomStringRef::Scalar(property))
    }
    pub(super) fn named_map_has(&mut self, object: u32, property: &str) -> Result<bool, String> {
        if property == "length" || method(property).is_some() {
            self.named_map_owner(object)?;
            return Ok(true);
        }
        if let Some(index) = collection_index(property) {
            let owner = self.named_map_owner(object)?;
            self.state.work(1)?;
            let attrs=self.element_attribute_source(owner).ok_or("NamedNodeMap owner attributes are unavailable.")?;
            return Ok(index < attrs.len());
        }
        if prototype_member(property){self.named_map_owner(object)?;return Ok(false);}
        self.named_map_presence(object,crate::dom_string::DomStringRef::Scalar(property))
    }
    pub(super) fn named_map_call(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
        let owner = self.named_map_owner(object)?;
        match method {
            "item" => {
                let index = timer_integer(args.first().ok_or("item requires an index.")?)? as u32 as usize;
                let attrs=self.element_attribute_source(owner).ok_or("NamedNodeMap owner attributes are unavailable.")?;
                self.lookup_owner_attribute_node_at(owner, (index < attrs.len()).then_some(index))
            }
            "getNamedItem" => self.get_attribute_node(owner, args),
            "getNamedItemNS" => self.get_attribute_node_ns(owner, args),
            "setNamedItem" | "setNamedItemNS" => {
                script_text_content::deadline(self.state)?;
                self.state.work(1)?;
                self.set_attribute_node(owner,args)
            },
            _ => Err("NamedNodeMap operation is not implemented.".into()),
        }
    }
    pub(super) fn named_map_own_data(&mut self, object: u32, property: &str) -> Result<Option<Value>, String> {
        if collection_index(property).is_some() {
            return self.named_map_get(object, property).map(|value| (!matches!(value, Value::Undefined)).then_some(value));
        }
        if prototype_member(property) { self.named_map_owner(object)?; return Ok(None); }
        if self.named_map_presence(object,crate::dom_string::DomStringRef::Scalar(property))?{return Err("NamedNodeMap own named reflection requires the native legacy property path.".into());}
        Ok(None)
    }
}

pub(super) fn operation(method:&str)->Option<&'static str>{match method{
    "\0NamedNodeMap.get.length"=>Some("length"),"\0NamedNodeMap.item"=>Some("item"),
    "\0NamedNodeMap.getNamedItem"=>Some("getNamedItem"),"\0NamedNodeMap.getNamedItemNS"=>Some("getNamedItemNS"),
    "\0NamedNodeMap.setNamedItem"=>Some("setNamedItem"),"\0NamedNodeMap.setNamedItemNS"=>Some("setNamedItemNS"),
    "\0NamedNodeMap.removeNamedItem"=>Some("removeNamedItem"),"\0NamedNodeMap.removeNamedItemNS"=>Some("removeNamedItemNS"),_=>None}}
pub(super) fn prototype_member(property:&str)->bool{matches!(property,"constructor"|"__proto__"|"length"|"item"|"getNamedItem"|"getNamedItemNS"|"setNamedItem"|"setNamedItemNS"|"removeNamedItem"|"removeNamedItemNS")}
