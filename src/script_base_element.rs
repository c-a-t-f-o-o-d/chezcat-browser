//! `href` and `target` of base elements.
//! https://html.spec.whatwg.org/multipage/semantics.html#the-base-element
use super::*;
use crate::javascript::html_reflection_interface::base_attribute;

/// The scheme that an address starts with, and what comes after its colon.
fn scheme(address: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = address.split_once(':')?;
    let valid = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'));
    valid.then_some((scheme, rest))
}

fn web(address: &str) -> bool {
    scheme(address).is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

impl Bridge<'_> {
    pub(super) fn base_receiver(&self, object: u32) -> bool {
        if self.inert_node_type(object).is_some() {
            self.inert_interface(object) == Some("HTMLBaseElement")
        } else {
            self.attr_element_receiver(object) && node_index(object).is_some_and(|node|
                self.doc.nodes[node].namespace == crate::html::Namespace::Html && tag(self.doc, node) == "base")
        }
    }

    pub(super) fn base_member(&self, object: u32, name: &str) -> bool { base_attribute(name).is_some() && self.base_receiver(object) }

    pub(super) fn validate_base(&self, object: u32) -> Result<(), (&'static str, String)> {
        if !self.base_receiver(object) { return Err(("TypeError", "Expected an HTMLBaseElement.".into())); }
        self.native_node_access(object)
    }

    pub(super) fn base_get(&mut self, object: u32, name: &str) -> Result<Value, String> {
        self.validate_base(object).map_err(|(_, message)| message)?;
        if name == "target" { return self.element_attribute_string_get(object, name); }
        let attributes = self.element_attribute_source(object).ok_or("A base element without attributes.")?;
        let raw = attributes.iter().find(|own| own.name.html_is("href")).map_or("", |own| own.value.render_projection());
        let (count, length) = (attributes.len(), raw.len());
        if length > self.state.limits.host.string_bytes { return Err("The address exceeds the host string allowance.".into()); }
        let raw = script_clone_node::copy_text(raw)?;
        self.state.work(count.saturating_mul(5))?;
        self.state.copies(length)?;
        let address = self.base_element_address(object, &raw)?;
        self.string(address.as_deref().unwrap_or(&raw))
    }

    /// The address starts from that of the document. Neither this element nor
    /// another base element has a part in it, and no policy either. None is an
    /// address that cannot be read.
    fn base_element_address(&mut self, object: u32, raw: &str) -> Result<Option<String>, String> {
        let own = match self.inert_node_document(object).filter(|&owner| owner != DOCUMENT) {
            Some(owner) => self.inert_fallback_base(owner)?,
            None => {
                let cost = dom_compat::url_copy_cost(raw, self.state.location.as_ref().map(|location| &location.source))?;
                self.state.work(cost)?;
                self.state.copies(cost)?;
                let location = self.state.location.as_ref().map(|location| location.source.clone()).unwrap_or_else(crate::navigation::Location::home);
                // A page from a file resolves names of files.
                if location.url.is_none() && !web(raw.trim_start_matches(|character| character <= ' ')) && location.path.is_some() {
                    return Ok(crate::navigation::selection_url(raw, &location).ok());
                }
                location.display()
            }
        };
        let cost = raw.len().saturating_add(own.len()).saturating_mul(20);
        self.state.work(cost)?;
        self.state.copies(cost)?;
        let text: String = raw.trim_matches(|character| character <= ' ').chars().filter(|character| !matches!(character, '\t' | '\n' | '\r')).collect();
        match scheme(&text) {
            Some((name, rest)) if !web(&text) => Ok(Some(format!("{}:{rest}", name.to_ascii_lowercase()))),
            named if named.is_some() || web(&own) => crate::javascript::anchor_url_project(raw, Some(&own), "href"),
            // Such an address takes nothing but another fragment.
            _ => Ok(text.starts_with('#').then(|| format!("{}{text}", own.split('#').next().unwrap_or("")))),
        }
    }

    pub(super) fn base_set(&mut self, object: u32, name: &str, value: &Value) -> Result<(), String> {
        self.validate_base(object).map_err(|(_, message)| message)?;
        let value = if name == "href" { self.url_attribute_usv(value)?.into() } else { self.dom_text(value)? };
        self.state.copies(name.len())?;
        let name = crate::html::AttributeName::unqualified(script_clone_node::copy_text(name)?);
        if self.inert_node_type(object) == Some(1) { return self.write_inert_dom_attribute_ns(object, name, Some(value)); }
        let node = self.node(object)?;
        self.public_dom_attribute(node, name, Some(value), script_attr::InputPreparation::Pending)
    }
}

#[cfg(test)]
#[path = "script_base_element_tests.rs"]
mod tests;
