//! Writing a text with its line breaks into an element, or in its place.
//! https://html.spec.whatwg.org/multipage/dom.html#the-innertext-idl-attribute
use super::super::{character_data_interface, parent_node_interface, Fault, Host, Runtime, Value};
use super::ScriptedOperation;

impl ScriptedOperation {
    pub(crate) const SET_INNER_TEXT: Self = Self(|runtime, object, args, host| {
        runtime.set_inner_text(object, &args[0], host)?;
        Ok(Value::Undefined)
    });
    pub(crate) const SET_OUTER_TEXT: Self = Self(|runtime, object, args, host| {
        runtime.set_outer_text(object, &args[0], host)?;
        Ok(Value::Undefined)
    });
}

/// The lines of a text. Each break ends a line, and CR and LF make one.
fn lines(value: &Value) -> Result<Vec<Value>, Fault> {
    let mut found = Vec::new();
    match value {
        Value::StringUnits(units) => {
            let mut begin = 0;
            for (at, unit) in units.iter().enumerate() {
                if !matches!(unit, 10 | 13) { continue; }
                if !(*unit == 10 && at > 0 && units[at - 1] == 13) { found.push(Value::StringUnits(units[begin..at].to_vec())); }
                begin = at + 1;
            }
            found.push(Value::StringUnits(units[begin..].to_vec()));
        }
        Value::String(text) => {
            let mut rest = text.as_str();
            while let Some(at) = rest.find(['\n', '\r']) {
                found.push(Value::String(rest[..at].to_owned()));
                rest = rest[at..].strip_prefix("\r\n").unwrap_or(&rest[at + 1..]);
            }
            found.push(Value::String(rest.to_owned()));
        }
        _ => return Err(Fault::new("The text of an element was not converted to a string.")),
    }
    Ok(found)
}

fn empty(text: &Value) -> bool {
    match text { Value::String(text) => text.is_empty(), Value::StringUnits(units) => units.is_empty(), _ => false }
}

fn is_text(host: &mut dyn Host, node: u32) -> Result<bool, Fault> {
    Ok(matches!(host.get(node, "nodeType").map_err(Fault::new)?, Value::Number(kind) if kind == 3.0 || kind == 4.0))
}

impl Runtime {
    /// The nodes for a text: one for each line, with `br` elements between
    /// them. Empty lines have no node.
    fn rendered_text_nodes(&mut self, object: u32, value: &Value, host: &mut dyn Host) -> Result<Vec<Value>, Fault> {
        let Value::Host(owner) = host.get(object, "ownerDocument").map_err(Fault::new)? else {
            return Err(Fault::new("The document of the element is unavailable."));
        };
        let size = match value { Value::String(text) => text.len(), Value::StringUnits(units) => units.len() * 2, _ => 0 };
        self.work(size.saturating_add(1))?;
        let lines = lines(value)?;
        // Each line can take a string and a node.
        self.work(lines.len().saturating_mul(4))?;
        let mut nodes = Vec::new();
        for (index, line) in lines.into_iter().enumerate() {
            if index > 0 {
                const HTML: &str = "http://www.w3.org/1999/xhtml";
                nodes.push(self.call_host(owner, "createElementNS", &[Value::String(HTML.into()), Value::String("br".into())], host)?);
            }
            if !empty(&line) { nodes.push(self.call_host(owner, "createTextNode", &[line], host)?); }
        }
        Ok(nodes)
    }

    fn set_inner_text(&mut self, object: u32, value: &Value, host: &mut dyn Host) -> Result<(), Fault> {
        let broken = match value {
            Value::String(text) => text.contains(['\n', '\r']),
            Value::StringUnits(units) => units.iter().any(|unit| matches!(unit, 10 | 13)),
            _ => false,
        };
        if !broken {
            // A single line replaces the content as `textContent` does.
            let value = self.copy_value(value)?;
            return self.host_set_native(object, "textContent", value, host);
        }
        let nodes = self.rendered_text_nodes(object, value, host)?;
        let node = self.construct_variadic_node(object, nodes, host)?;
        self.call_host(object, parent_node_interface::REPLACE_ALL, &[node], host)?;
        Ok(())
    }

    fn set_outer_text(&mut self, object: u32, value: &Value, host: &mut dyn Host) -> Result<(), Fault> {
        let node = |runtime: &mut Self, object: u32, name: &str, host: &mut dyn Host| -> Result<Option<u32>, Fault> {
            runtime.step()?;
            match host.get(object, name).map_err(Fault::new)? { Value::Host(node) => Ok(Some(node)), _ => Ok(None) }
        };
        let Some(parent) = node(self, object, "parentNode", host)? else {
            return Err(Fault::thrown(self.native_dom_exception("NoModificationAllowedError", "An element without a parent cannot be replaced by text.")?));
        };
        let next = node(self, object, "nextSibling", host)?;
        let previous = node(self, object, "previousSibling", host)?;
        let mut nodes = self.rendered_text_nodes(object, value, host)?;
        if nodes.is_empty() {
            let Some(owner) = node(self, object, "ownerDocument", host)? else { return Err(Fault::new("The document of the element is unavailable.")) };
            nodes.push(self.call_host(owner, "createTextNode", &[Value::String(String::new())], host)?);
        }
        // A document takes one element, and no text.
        let document = matches!(host.get(parent, "nodeType").map_err(Fault::new)?, Value::Number(kind) if kind == 9.0);
        if document && !(nodes.len() == 1 && matches!(nodes[0], Value::Host(only) if !is_text(host, only)?)) {
            return Err(Fault::thrown(self.native_dom_exception("HierarchyRequestError", "A document cannot hold text.")?));
        }
        let new = self.construct_variadic_node(object, nodes, host)?;
        self.call_host(parent, "replaceChild", &[new, Value::Host(object)], host)?;
        if let Some(next) = next {
            if let Some(last) = node(self, next, "previousSibling", host)? { self.merge_with_next_text(parent, last, host)?; }
        }
        if let Some(previous) = previous { self.merge_with_next_text(parent, previous, host)?; }
        Ok(())
    }

    /// Put the text node behind a text node into it.
    fn merge_with_next_text(&mut self, parent: u32, node: u32, host: &mut dyn Host) -> Result<(), Fault> {
        if !is_text(host, node)? { return Ok(()); }
        let Value::Host(next) = host.get(node, "nextSibling").map_err(Fault::new)? else { return Ok(()) };
        if !is_text(host, next)? { return Ok(()); }
        let data = host.get(next, "data").map_err(Fault::new)?;
        self.call_host(node, character_data_interface::METHODS[0].1, &[data], host)?;
        self.call_host(parent, "removeChild", &[Value::Host(next)], host)?;
        Ok(())
    }
}
