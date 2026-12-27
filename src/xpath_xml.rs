use super::{Budget, Error, Kind, Limits, Node, Result, XML};
use crate::html::{Document, NodeKind, element_names::{self, NamespaceRef}};
use std::collections::{BTreeMap, HashSet};

fn node(kind: Kind, parent: Option<usize>, source: Option<usize>, name: &str, uri: &str, value: &str)
    -> Node
{
    Node { kind, parent, source, name: name.into(), uri: uri.into(), value: value.into(), is_id: false }
}

/// Capture only reachable XML nodes. The caller identifies DTD-typed ID
/// attributes by element and qualified name. Ordinary id attributes have no
/// implicit XML type.
pub(crate) fn from_xml(document: &Document, limits: Limits, stop: &mut dyn FnMut() -> bool,
    is_id: &dyn Fn(usize, &str) -> bool) -> Result<Vec<Node>>
{
    let mut budget = Budget { limits, stop };
    budget.size(1)?;
    let mut remaining = limits.bytes - 1;
    let mut charge = |size: usize| {
        remaining = remaining.checked_sub(size).ok_or(Error::Size)?;
        Ok(())
    };
    let mut out = vec![node(Kind::Root, None, Some(0), "", "", "")];
    let mut stack = vec![(0usize, 0usize, 0usize)];
    let mut seen = HashSet::new();
    while let Some((id, parent, depth)) = stack.pop() {
        budget.spend(1)?;
        budget.depth(depth)?;
        if !seen.insert(id) { return Err(Error::Tree); }
        let entry = document.nodes.get(id).ok_or(Error::Tree)?;
        let index = if id == 0 {
            0
        } else {
            let owner = Some(parent);
            let source = Some(id);
            let index = out.len();
            match &entry.kind {
                NodeKind::DocumentType(_) => continue,
                NodeKind::DocumentFragment => return Err(Error::Tree),
                NodeKind::Text(data) | NodeKind::Cdata(data) => {
                    let value = data.as_str();
                    if value.is_empty() { continue; }
                    charge(value.len())?;
                    if let Some(last) = out.last_mut().filter(|n| n.kind == Kind::Text && n.parent == owner) {
                        last.value.push_str(value);
                    } else {
                        charge(1)?;
                        out.push(node(Kind::Text, owner, source, "", "", value));
                    }
                    continue;
                }
                NodeKind::Comment(data) => {
                    charge(1 + data.as_str().len())?;
                    out.push(node(Kind::Comment, owner, source, "", "", data.as_str()));
                    continue;
                }
                NodeKind::ProcessingInstruction { target, data } => {
                    charge(1 + target.len() + data.as_str().len())?;
                    out.push(node(Kind::Instruction, owner, source, target, "", data.as_str()));
                    continue;
                }
                NodeKind::Element { tag, expanded_name, attrs, .. } => {
                    let uri = match element_names::namespace(entry.namespace, expanded_name)
                        .map_err(|_| Error::Tree)?
                    {
                        NamespaceRef::Null => "",
                        NamespaceRef::Static(s) => s,
                        NamespaceRef::Owned(s) => s.as_str(),
                    };
                    let prefix = expanded_name.first().and_then(|n| n.prefix.as_ref());
                    let name = if let Some(p) = prefix {
                        format!("{}:{tag}", p.as_str())
                    } else {
                        tag.clone()
                    };
                    charge(1 + name.len() + uri.len())?;
                    let mut scope = BTreeMap::new();
                    scope.insert("xml".to_owned(), XML.to_owned());
                    for n in &out[parent + 1..] {
                        if n.kind != Kind::Namespace { break; }
                        budget.spend(1 + n.name.len() + n.value.len())?;
                        scope.insert(n.name.clone(), n.value.clone());
                    }
                    out.push(node(Kind::Element, owner, source, &name, uri, ""));
                    for attr in attrs {
                        let key = attr.name.qualified.as_str();
                        budget.spend(1 + key.len() + attr.value.as_str().len())?;
                        if key == "xmlns" || key.starts_with("xmlns:") {
                            let prefix = key.strip_prefix("xmlns:").unwrap_or("");
                            if attr.value.as_str().is_empty() {
                                scope.remove(prefix);
                            } else {
                                scope.insert(prefix.to_owned(), attr.value.as_str().to_owned());
                            }
                        }
                    }
                    for (prefix, value) in scope {
                        charge(1 + prefix.len() + value.len())?;
                        out.push(node(Kind::Namespace, Some(index), None, &prefix, "", &value));
                    }
                    for attr in attrs {
                        let key = attr.name.qualified.as_str();
                        if key == "xmlns" || key.starts_with("xmlns:") { continue; }
                        let uri = attr.name.namespace_uri().map_or("", |s| s.as_str());
                        charge(1 + key.len() + uri.len() + attr.value.as_str().len())?;
                        let mut n = node(Kind::Attribute, Some(index), None, key, uri, attr.value.as_str());
                        n.is_id = is_id(id, key);
                        out.push(n);
                    }
                }
            }
            index
        };
        budget.spend(entry.children.len())?;
        for &child in entry.children.iter().rev() {
            stack.push((child, index, depth + 1));
        }
    }
    Ok(out)
}
