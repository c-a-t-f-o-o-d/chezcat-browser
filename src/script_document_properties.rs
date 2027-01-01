//! Main Document ordinary keys share the VM store; native members keep routing.
//! The ordinary interface belongs to the actual document's Window realm.
use super::*;

impl Bridge<'_> {
    pub(super) fn document_interface_receiver(&self, object:u32)->bool {
        object==DOCUMENT || self.active_frame_document(object) || self.inert_document(object)
    }

    pub(super) fn document_inherited_property(&self, object:u32, name:&str)->bool {
        if name == "importNode" { return object == DOCUMENT || self.inert_document(object); }
        if script_interface_tables::describes("Document", name) { return self.described_member(object, name).is_some(); }
        if matches!(name, "createCDATASection" | "createProcessingInstruction") {
            return object == DOCUMENT || self.inert_document(object);
        }
        self.document_interface_receiver(object) && matches!(name, "createTreeWalker" | "createNodeIterator")
            || object==DOCUMENT && name=="implementation" || self.document_interface_receiver(object)
            && (matches!(name, "documentElement" | "currentScript" | "activeElement" | "characterSet" | "charset" | "inputEncoding" | "hidden" | "visibilityState") || script_element_properties::ordinary_interface_member(name))
    }

    pub(super) fn document_visibility_value(&self, object: u32, hidden: bool) -> Value {
        let visible = !self.inert_document(object) && self.state.document_visible;
        if hidden {
            Value::Bool(!visible)
        } else {
            Value::String(if visible { "visible" } else { "hidden" }.into())
        }
    }

    pub(super) fn frame_document_prototype_lookup(&self, object:u32, name:&str)->bool {
        // Read author properties on the actual prototype without granting the
        // immutable child an own store, enumeration or definition capability.
        self.active_frame_document(object)
            && (matches!(name, "createTreeWalker" | "createNodeIterator") || !self.document_native_property(name))
    }

    pub(super) fn document_native_property(&self, name: &str) -> bool {
        dom_tree::native_node_member(name) || script_interface_tables::describes("Document", name)
            // An unavailable native factory keeps its diagnostic dispatch;
            // its presence/callable exposure remains controlled by the gate.
            || matches!(name, "createEvent" | "createTreeWalker" | "implementation" | "createCDATASection" | "createProcessingInstruction" | "importNode")
            || self.method(DOCUMENT, name).is_some()
            // The fixed startup table also owns legacy prebound methods that
            // Host::method does not expose through dynamic native dispatch.
            || self.state.native_methods.iter().any(|(object, method, _)|
                *object == DOCUMENT && *method == name)
            || handler_event(name).is_some()
            || matches!(name,
                "location" | "cookie" | "URL" | "documentURI" | "contentType" | "title"
                | "body" | "head" | "documentElement" | "currentScript" | "activeElement" | "readyState" | "referrer"
                | "compatMode" | "prerendering" | "images" | "fonts" | "defaultView" | "hidden" | "visibilityState" | "onvisibilitychange" | "onreadystatechange"
                | "localName" | "prefix" | "namespaceURI")
    }

    /// A member that every document has.
    pub(super) fn document_member(&mut self, object: u32, name: &str) -> Result<Value, String> {
        if !self.inert_document(object) { return self.main_document_member(name); }
        Ok(match name {
            // Nothing loads into a document that a script has made.
            "readyState" => Value::String("complete".into()),
            "referrer" => Value::String(String::new()),
            // Without a browsing context a document is cookie-averse.
            "cookie" => Value::String(String::new()),
            _ => return self.inert_get(object, name),
        })
    }

    /// A member of the document of the page.
    pub(super) fn main_document_member(&mut self, name: &str) -> Result<Value, String> {
        Ok(match name {
            "cookie" => return self.document_cookie(),
            "URL" | "documentURI" => return self.location_property("href"),
            "contentType" => { let text = self.doc.content_type.clone(); return self.string(&text); }
            "title" => {
                self.state.rebuild(self.doc)?;
                if let Some(node) = self.state.title_element(self.doc)? {
                    return self.title_child_text(node_handle(node), true).map(Self::dom_string_owned);
                }
                let title = self.doc.title.clone();
                return self.string(&title);
            }
            "head" => {
                self.state.rebuild(self.doc)?;
                self.doc.head().map_or(Value::Null, |node| Value::Host(node_handle(node)))
            }
            "readyState" => Value::String(self.state.ready.into()),
            "defaultView" => Value::Host(WINDOW),
            // A navigation does not hand over its referrer yet.
            "referrer" => Value::String(String::new()),
            "compatMode" => Value::String(self.doc.mode.compat_mode().into()),
            _ => return Err(format!("Document has no member {name:?}.")),
        })
    }

    pub(super) fn set_document_member(&mut self, object: u32, name: &str, value: &Value) -> Result<(), String> {
        match (name, self.inert_document(object)) {
            ("title", true) => self.set_inert_document_title(object, value),
            ("title", false) => self.set_document_title(value),
            ("cookie", true) => Ok(()),
            ("cookie", false) => self.set_document_cookie(value),
            _ => Err(format!("Document property {name:?} is not writable.")),
        }
    }

    fn set_document_title(&mut self, value: &Value) -> Result<(), String> {
        let credit=self.doc.title.capacity();
        if value.bytes()>self.state.retained_limit.saturating_sub(self.state.retained.saturating_sub(credit)) {
            return Err("Document title exceeds the retained text allowance.".into());
        }
        self.state.rebuild(self.doc)?;
        if let Some(node)=self.state.title_element(self.doc)? {return self.set_title_text(node_handle(node),value);}
        let drawing=self.doc.drawing();
        if let Some(parent)=drawing.or_else(||self.doc.head()) {
            let namespace=if drawing.is_some(){crate::html::Namespace::Svg}else{crate::html::Namespace::Html};
            let title=self.add_title_element(parent,namespace)?;
            return self.set_title_text(title,value);
        }
        // Without a place for a title nothing happens.
        if self.doc.kind==crate::html::DocumentKind::Xml {return Ok(());}
        let value = self.text(value)?;
        self.state
            .replace_storage(self.doc.title.capacity(), value.capacity(), value.len())?;
        self.doc.title = value;
        self.state.dom_committed();
        self.state.layout_changed();
        Ok(())
    }
}
