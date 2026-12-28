//! Names in selectors: the namespaces that a sheet declares, and how names and
//! values are compared for an element and its document.
//! https://www.w3.org/TR/css-namespaces-3/
//! https://www.w3.org/TR/selectors-4/#type-nmsp
//! https://www.w3.org/TR/selectors-4/#attrnmsp
//! https://html.spec.whatwg.org/multipage/semantics-other.html#case-sensitivity-of-selectors
use super::*;
use crate::dom_string::DomStringRef;
use crate::html::{element_names::{self, ExpandedElementName, NamespaceRef}, DocumentKind, DocumentMode, Namespace};
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

/// The namespaces that one sheet declares. An empty address stands for no
/// namespace. The prefixes of the markup mean nothing here.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Namespaces {
    default: Option<Arc<str>>,
    /// In an order, so that the same sheets give the same text.
    prefixes: BTreeMap<String, Arc<str>>,
}

/// The name of the at-rule around the text of an imported sheet, which has
/// namespaces of its own. It is no character, so no sheet has this name.
const SHEET: &str = "\u{10fffe}";

impl Namespaces {
    pub(super) fn is_empty(&self) -> bool { self.default.is_none() && self.prefixes.is_empty() }

    /// The address of the default namespace.
    pub(crate) fn unnamed(&self) -> Option<&str> { self.default.as_deref() }

    /// The address of a declared prefix.
    pub(crate) fn prefix(&self, name: &str) -> Option<&str> { self.prefixes.get(name).map(|address| &**address) }

    /// The rule around the text of a sheet with these namespaces, up to its block.
    pub(super) fn scope(&self) -> String {
        let mut out = format!("@{SHEET}");
        let mut add = |prefix: &str, address: &str| {
            out.push(' ');
            out.push_str(&syntax::written_name(prefix));
            out.push(' ');
            imports::write_string(address, &mut out);
        };
        if let Some(address) = &self.default { add("", address); }
        for (prefix, address) in &self.prefixes { add(prefix, address); }
        out.push('{');
        out
    }

    /// The namespaces of such a rule, if it is one.
    pub(super) fn of_scope(name: &str, prelude: &str) -> Option<Self> {
        if name != SHEET { return None; }
        let (mut found, mut rest) = (Self::default(), syntax::trim(prelude));
        while !rest.is_empty() {
            let (prefix, behind) = syntax::name_at(rest, 0).map_or((None, 0), |(name, end)| (Some(name.into_owned()), end));
            rest = syntax::trim(&rest[behind..]);
            let Some((address, end)) = syntax::string_at(rest, 0).filter(|_| rest.starts_with('"')) else { break };
            found.declare(prefix, &address);
            rest = syntax::trim(&rest[end..]);
        }
        Some(found)
    }

    /// The last declaration of a prefix counts.
    fn declare(&mut self, prefix: Option<String>, address: &str) {
        match prefix {
            Some(prefix) => { self.prefixes.insert(prefix, address.into()); }
            None => self.default = Some(address.into()),
        }
    }

    /// The namespaces of a prepared sheet. Their rules stand behind the
    /// imports and before all other valid rules.
    pub(crate) fn of(source: &str) -> Self {
        let mut found = Self::default();
        let declares = |(at, _): (usize, &str)| syntax::name_at(source, at + 1).is_some_and(|(name, _)| name.eq_ignore_ascii_case("namespace"));
        if !source.match_indices('@').any(declares) { return found; }
        let (mut at, mut begun) = (0, false);
        while let Some(rule) = syntax::rule(source, at, false) {
            let (start, end, behind, block) = match rule {
                syntax::Rule::Statement(start, end, behind) => (start, end, behind, false),
                syntax::Rule::Block(start, open, _) => (start, open, syntax::block(source, open).1, true),
                syntax::Rule::Close(_) => break,
            };
            at = behind;
            if source.as_bytes()[start] != b'@' {
                if block && parse_selector_list_in(&source[start..end], true, &found).is_some_and(|list| !list.is_empty()) { break; }
                continue;
            }
            let Some((name, prelude)) = syntax::name_at(source, start + 1) else { continue };
            let name = name.to_ascii_lowercase();
            match (name.as_str(), block) {
                ("namespace", false) => if let Some((prefix, address)) = declaration(&source[prelude..end]) {
                    found.declare(prefix, &address);
                    begun = true;
                },
                (SHEET, true) => begun = true,
                ("import", false) => begun |= imports::valid(&source[prelude..end]),
                // The order of layers can come first, but not in between.
                // https://www.w3.org/TR/css-cascade-5/#layer-empty
                ("layer", false) if !begun => {}
                _ if imports::ends_the_head(&name, block) => break,
                _ => {}
            }
        }
        found
    }
}

/// The prefix and the address of a rule.
fn declaration(prelude: &str) -> Option<(Option<String>, String)> {
    let prelude = without_comments(&syntax::closed(prelude));
    let mut rest = syntax::trim(&prelude);
    let mut prefix = None;
    if let Some((name, end)) = syntax::name_at(rest, 0).filter(|(_, end)| rest.as_bytes().get(*end) != Some(&b'(')) {
        prefix = Some(name.into_owned());
        rest = syntax::trim(&rest[end..]);
    }
    let address = if rest.starts_with(['"', '\'']) {
        css_string(rest)?
    } else {
        let (_, open) = syntax::name_at(rest, 0).filter(|(name, _)| name.eq_ignore_ascii_case("url"))?;
        if rest.as_bytes().get(open) != Some(&b'(') { return None; }
        let (end, behind) = syntax::block(rest, open);
        if behind != rest.len() { return None; }
        // The address is a name, so it is taken as it is written.
        css_address(&rest[open + 1..end])?
    };
    Some((prefix, address))
}

/// Where a name in a selector looks for its namespace.
#[derive(Clone, Debug)]
pub(super) enum Space {
    /// Nothing stands before the name.
    Unnamed,
    Any,
    /// The address, which is empty for no namespace.
    Of(Arc<str>),
}

/// The name here with its prefix. There is no local name for a `*`, which only
/// types can have. The result is an error if the prefix is not declared.
pub(super) fn qualified<'a>(source: &'a str, at: &mut usize, types: bool, state: &selector_groups::ParseState<'_>) -> Result<Option<(Space, Option<Cow<'a, str>>)>, ()> {
    let bytes = source.as_bytes();
    let star = bytes.get(*at) == Some(&b'*');
    let first = if star { None } else { syntax::name_at(source, *at) };
    let end = if star { *at + 1 } else { first.as_ref().map_or(*at, |(_, end)| *end) };
    let mut sign = end;
    selector_comments::skip(bytes, &mut sign);
    if bytes.get(sign) == Some(&b'|') {
        let mut next = sign + 1;
        selector_comments::skip(bytes, &mut next);
        let local = match syntax::name_at(source, next) {
            Some((name, end)) => Some((Some(name), end)),
            None => (types && bytes.get(next) == Some(&b'*')).then_some((None, next + 1)),
        };
        if let Some((local, behind)) = local {
            let space = match &first {
                Some((prefix, _)) => Space::Of(state.names.and_then(|names| names.prefixes.get(&**prefix)).ok_or(())?.clone()),
                None if star => Space::Any,
                None => Space::Of("".into()),
            };
            *at = behind;
            return Ok(Some((space, local)));
        }
    }
    let found = match first {
        Some((name, _)) => Some((Space::Unnamed, Some(name))),
        None if star && types => Some((Space::Unnamed, None)),
        None => return Ok(None),
    };
    *at = end;
    Ok(found)
}

/// The namespace that a compound asks for. Nothing before a type stands for
/// the default namespace, and a compound without a type asks for it too.
pub(super) fn wanted(space: Space, state: &selector_groups::ParseState<'_>) -> Option<Arc<str>> {
    match space {
        Space::Unnamed => state.names.and_then(|names| names.default.clone()),
        Space::Any => None,
        Space::Of(address) => Some(address),
    }
}

/// Whether an element is in the namespace of this address.
pub(super) fn within(class: Namespace, names: &[ExpandedElementName], address: &str) -> bool {
    match element_names::namespace(class, names) {
        Ok(NamespaceRef::Null) => address.is_empty(),
        Ok(NamespaceRef::Static(own)) => own == address,
        Ok(NamespaceRef::Owned(own)) => *own == *address,
        Err(_) => false,
    }
}

/// Whether two elements have the same type: the same namespace and local name.
/// Prefixes do not count.
pub(super) fn same_type(a: &crate::html::Node, b: &crate::html::Node) -> bool {
    let (NodeKind::Element { tag, expanded_name: own, .. }, NodeKind::Element { tag: other, expanded_name: theirs, .. }) = (&a.kind, &b.kind) else { return false };
    if a.namespace != b.namespace || tag != other { return false; }
    if own.is_empty() && theirs.is_empty() { return true; }
    let same = match (element_names::namespace(a.namespace, own), element_names::namespace(b.namespace, theirs)) {
        (Ok(NamespaceRef::Null), Ok(NamespaceRef::Null)) => true,
        (Ok(NamespaceRef::Static(a)), Ok(NamespaceRef::Static(b))) => a == b,
        (Ok(NamespaceRef::Owned(a)), Ok(NamespaceRef::Owned(b))) => a == b,
        _ => false,
    };
    same && matches!((element_names::local(a.namespace, tag, own), element_names::local(b.namespace, other, theirs)), (Ok(a), Ok(b)) if a.same_units(b))
}

/// Whether names of attributes fold their case and listed values do too: only
/// for an HTML element in an HTML document.
pub(super) fn folds(doc: &Document, node: usize) -> bool {
    doc.kind == DocumentKind::Html && doc.nodes[node].namespace == Namespace::Html
}

/// Whether classes and IDs fold their case.
/// https://www.w3.org/TR/selectors-4/#class-html
pub(super) fn quirks(doc: &Document) -> bool { doc.kind == DocumentKind::Html && doc.mode == DocumentMode::Quirks }

/// Whether an ID or a class is the one of the selector.
pub(super) fn same_name(actual: DomStringRef<'_>, expected: &str, fold: bool) -> bool {
    match actual {
        _ if !fold => actual.equals(expected),
        DomStringRef::Scalar(actual) => actual.eq_ignore_ascii_case(expected),
        DomStringRef::Raw(actual) => {
            let small = |unit: u16| if (65..=90).contains(&unit) { unit + 32 } else { unit };
            actual.iter().copied().map(small).eq(expected.encode_utf16().map(small))
        }
    }
}

/// Whether an element has an attribute that the selector asks for.
pub(super) fn attribute(wanted: &AttributeSelector, node: usize, context: &MatchContext<'_>, budget: &mut usize) -> bool {
    let html = folds(context.doc, node);
    let name = match &wanted.cased { Some(name) if !html => name, _ => &wanted.name };
    let address = match &wanted.space {
        Space::Unnamed => Some(""),
        Space::Any => None,
        Space::Of(address) => Some(&**address),
    };
    if address == Some("") {
        return context.exact_attribute(node, name, budget).is_some_and(|value| has_value(wanted, value, html, context, budget));
    }
    let NodeKind::Element { attrs, .. } = &context.doc.nodes[node].kind else { return false };
    attrs.iter().any(|attr| {
        let own = attr.name.namespace_uri();
        // Other namespaces than none have no listed values.
        context.text_work(name.len().saturating_add(address.map_or(0, str::len)), budget)
            && address.is_none_or(|address| own.is_some_and(|own| *own == *address))
            && *attr.name.local() == **name
            && has_value(wanted, &attr.value, html && own.is_none(), context, budget)
    })
}

fn has_value(wanted: &AttributeSelector, value: &crate::dom_string::DomString, html: bool, context: &MatchContext<'_>, budget: &mut usize) -> bool {
    let Some(expected) = &wanted.value else { return true };
    let fold = wanted.fold.unwrap_or(html && wanted.listed);
    if let Some(units) = value.raw_units() { return attribute_substrings::matches_units(wanted, units, expected, fold, context, budget); }
    let actual = value.render_projection();
    match wanted.operator {
        AttributeOperator::Exact => context.equal(actual, expected, fold, budget),
        AttributeOperator::Token => {
            // Pay for token scanning/comparisons and expected-token
            // validation before scanning borrowed text. No token Vec.
            let cost = actual.len().saturating_mul(2).saturating_add(expected.len());
            context.text_work(cost, budget) && !expected.is_empty()
                && !expected.as_bytes().iter().any(u8::is_ascii_whitespace)
                && actual.split_ascii_whitespace().any(|token| if fold { token.eq_ignore_ascii_case(expected) } else { token == expected })
        }
        _ => attribute_substrings::matches(wanted, actual, expected, fold, context, budget),
    }
}

#[cfg(test)]
#[path = "css_selector_names_tests.rs"]
mod tests;
