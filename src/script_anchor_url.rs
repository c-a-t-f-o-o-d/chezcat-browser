//! Bounded hyperlink reflection. Reading or assigning URL, rel and target properties
//! never admits a navigation, a resource request, or a file capability.
use super::*;

pub(super) fn property(name: &str) -> bool {
    matches!(name, "href" | "origin" | "protocol" | "username" | "password"
        | "host" | "hostname" | "port" | "pathname" | "search" | "hash" | "rel" | "target")
}

fn local_reference(raw: &str) -> bool {
    let raw = raw.trim_matches(|c| c <= '\u{20}');
    let Some((scheme, _)) = raw.split_once(':') else { return true; };
    let has_scheme = scheme.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'+'|b'-'|b'.'));
    !has_scheme || scheme.eq_ignore_ascii_case("file")
}

impl Bridge<'_> {
    pub(super) fn native_anchor(&self, object:u32)->bool {
        if self.inert_node_type(object).is_some() {self.inert_interface(object)==Some("HTMLAnchorElement")}
        else {self.attr_element_receiver(object) && node_index(object).is_some_and(|n|self.anchor_url_property(n,"href"))}
    }

    pub(super) fn url_attribute_usv(&mut self,value:&Value)->Result<String,String>{
        let Value::StringUnits(units)=value else{return self.text(value)};
        self.state.work(units.len().saturating_mul(2))?;
        let (bytes,_)=DomString::projected_size(units)?;
        if bytes>self.state.limits.host.string_bytes{return Err("URL exceeds the host string allowance.".into());}
        self.state.copies(bytes)?;
        let mut text=String::new();text.try_reserve_exact(bytes).map_err(|_|"Cannot reserve URL USVString.")?;
        text.extend(char::decode_utf16(units.iter().copied()).map(|result|result.unwrap_or(char::REPLACEMENT_CHARACTER)));
        Ok(text)
    }

    fn inert_anchor_raw(&self, object:u32)->Option<&DomString>{
        self.inert_element_attributes(object)?.iter().find(|a|a.name.html_is("href")).map(|a|&a.value)
    }

    fn inert_anchor_inputs(&mut self,object:u32,extra:usize)->Result<Option<(String,String)>,String>{
        let count=self.inert_element_attributes(object).ok_or("Missing inert anchor attributes.")?.len();
        self.state.work(count.saturating_mul(5))?;
        let Some(raw)=self.inert_anchor_raw(object) else{return Ok(None)};
        let length=raw.render_projection().len();
        if length.saturating_add(extra)>self.state.limits.host.string_bytes{return Err("Anchor URL exceeds the configured string allowance.".into());}
        let Value::String(base)=self.inert_node_base_uri(object)? else{return Err("Expected a scalar document base URL.".into())};
        let raw=self.inert_anchor_raw(object).unwrap().render_projection();
        let cost=dom_compat::url_copy_cost(raw,None)?.checked_add(
            base.len().checked_add(extra).and_then(|n|n.checked_mul(20)).ok_or("Anchor URL work overflow.")?
        ).ok_or("Anchor URL work overflow.")?;
        self.state.work(cost)?;self.state.copies(cost)?;
        let raw=script_clone_node::copy_text(self.inert_anchor_raw(object).unwrap().render_projection())?;
        Ok(Some((raw,base)))
    }

    pub(super) fn anchor_reflection_get(&mut self, object:u32,name:&str)->Result<Value,String>{
        self.native_node_access(object).map_err(|(_,message)|message)?;
        if matches!(name,"rel"|"target") {return self.element_attribute_string_get(object,name);}
        if self.inert_node_type(object).is_none(){let node=self.node(object)?;return self.anchor_url_get(node,name);}
        let Some((raw,base))=self.inert_anchor_inputs(object,0)? else{return self.string(if name=="protocol"{":"}else{""})};
        let projected=crate::javascript::anchor_url_project(&raw,Some(&base),name)?;
        self.string(projected.as_deref().unwrap_or(if name=="href"{&raw}else if name=="protocol"{":"}else{""}))
    }

    pub(super) fn anchor_reflection_set(&mut self, object:u32,name:&str,value:&Value)->Result<(),String>{
        self.native_node_access(object).map_err(|(_,message)|message)?;
        if matches!(name,"rel"|"target") {
            self.state.work(1)?;
            script_text_content::deadline(self.state)?;
            let value=self.dom_text(value)?;
            self.state.copies(3)?;
            let attribute=crate::html::AttributeName::unqualified(script_clone_node::copy_text(name)?);
            return if self.inert_node_type(object)==Some(1) {
                self.write_inert_dom_attribute_ns(object,attribute,Some(value))
            } else {
                let node=self.node(object)?;
                self.public_dom_attribute(node,attribute,Some(value),script_attr::InputPreparation::Pending)
            };
        }
        if self.inert_node_type(object).is_none(){let node=self.node(object)?;return self.anchor_url_set(node,name,value);}
        let text=self.url_attribute_usv(value)?;
        let href=if name=="href"{text}else{
            let Some((raw,base))=self.inert_anchor_inputs(object,text.len())? else{return Ok(())};
            let Some(url)=crate::javascript::anchor_url_mutate(&raw,Some(&base),name,&text)? else{return Ok(())};
            url
        };
        let attribute=crate::html::AttributeName::unqualified(script_clone_node::copy_text("href")?);
        self.write_inert_dom_attribute_ns(object,attribute,Some(href.into()))
    }

    pub(super) fn anchor_url_property(&self, node: usize, name: &str) -> bool {
        property(name) && self.doc.nodes.get(node).is_some_and(|entry|
            entry.namespace == crate::html::Namespace::Html && tag(self.doc, node) == "a")
    }

    // Charge all parser/serializer temporaries before making the first copy.
    // The helper is a pure URL value API, never the navigation admission API.
    fn url_attribute_inputs(&mut self, node: usize, attribute: &str, extra: usize) -> Result<(String, Option<String>), String> {
        let raw = self.doc.attr(node, attribute).unwrap_or("");
        if raw.len().saturating_add(extra) > self.state.limits.host.string_bytes {
            return Err("URL exceeds the configured string allowance.".into());
        }
        let base = self.state.dynamic.base.as_ref()
            .or_else(|| self.state.location.as_ref().map(|location| &location.source));
        let cost = dom_compat::url_copy_cost(raw, base)?.checked_add(extra.saturating_mul(20))
            .ok_or("URL copy accounting overflow.")?;
        self.state.work(cost)?;
        self.state.copies(cost)?;
        let base = self.state.dynamic.base.as_ref()
            .or_else(|| self.state.location.as_ref().map(|location| &location.source))
            .map(crate::navigation::Location::display);
        Ok((self.doc.attr(node, attribute).unwrap_or("").to_owned(), base))
    }

    pub(super) fn anchor_url_get(&mut self, node: usize, name: &str) -> Result<Value, String> {
        if matches!(name,"rel"|"target") {return self.element_attribute_string_get(node_handle(node),name);}
        self.url_attribute_get(node, "href", name)
    }

    pub(super) fn url_attribute_get(&mut self, node: usize, attribute: &str, name: &str) -> Result<Value, String> {
        if self.doc.attr(node, attribute).is_none() {
            return self.string(if name == "protocol" { ":" } else { "" });
        }
        // Reborrow live attributes after charging rather than keeping a stale
        // parsed record across an Attr mutation or an effective-base change.
        let (raw, base) = self.url_attribute_inputs(node, attribute, 0)?;
        if name == "href" && base.as_ref().is_some_and(|base| base.starts_with("file:"))
            && local_reference(&raw) {
            return self.reflected_url(node, attribute);
        }
        let result = crate::javascript::anchor_url_project(&raw, base.as_deref(), name)?;
        match result {
            Some(text) => self.string(&text),
            None => self.string(if name == "href" { &raw } else if name == "protocol" { ":" } else { "" }),
        }
    }

    pub(super) fn anchor_url_set(&mut self, node: usize, name: &str, value: &Value) -> Result<(), String> {
        if matches!(name,"rel"|"target") {let value=self.dom_text(value)?;return self.public_dom_attribute(node,crate::html::AttributeName::unqualified(script_clone_node::copy_text(name)?),Some(value),script_attr::InputPreparation::Pending);}
        // The evaluator performs Web IDL string coercion before this call.
        // Its observable side effects therefore precede the live base/Attr read.
        let text = self.url_attribute_usv(value)?;
        if name == "href" {
            return self.attribute(node, "href", Some(text));
        }
        if self.doc.attr(node, "href").is_none() { return Ok(()); }
        let (raw, base) = self.url_attribute_inputs(node, "href", text.len())?;
        if let Some(updated) = crate::javascript::anchor_url_mutate(&raw, base.as_deref(), name, &text)? {
            self.attribute(node, "href", Some(updated))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_anchor_url_tests.rs"]
mod tests;
