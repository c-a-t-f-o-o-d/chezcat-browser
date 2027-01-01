//! Markup with unpaired surrogates. The parser reads scalar text, so each
//! unpaired surrogate gets a character that the markup has nowhere else, and
//! the finished nodes get the surrogates back. Every rule of the parser treats
//! both alike, as any other character.
use super::{element_names::{ElementNamespaceValue, ExpandedElementName}, Document, DomString, Namespace, Node, NodeKind};
use std::collections::{BTreeMap, BTreeSet};

/// No character reference has a name for a character from here on.
const FIRST: u32 = 0x2_0000;

pub(super) struct StandIns {
    pub(super) text: String,
    surrogates: BTreeMap<char, u16>,
}

/// The characters that numeric references in the markup stand for.
fn referenced(text: &str, mut found: impl FnMut(u32)) {
    for part in text.split("&#").skip(1) {
        let (digits, radix) = match part.strip_prefix(['x', 'X']) { Some(rest) => (rest, 16), None => (part, 10) };
        found(digits.chars().map_while(|digit| digit.to_digit(radix))
            .fold(0u32, |value, digit| value.saturating_mul(radix).saturating_add(digit)));
    }
}

impl StandIns {
    pub(super) fn new(units: &[u16]) -> Result<Self, String> {
        let wanted: BTreeSet<u16> = char::decode_utf16(units.iter().copied()).filter_map(Result::err).map(|error| error.unpaired_surrogate()).collect();
        let mut used: BTreeSet<u32> = char::decode_utf16(units.iter().copied()).filter_map(Result::ok).map(u32::from).filter(|&code| code >= FIRST).collect();
        let scalar: String = char::decode_utf16(units.iter().copied()).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
        referenced(&scalar, |code| { used.insert(code); });
        let mut free = (FIRST..=u32::from(char::MAX)).rev().filter(|code| !used.contains(code)).filter_map(char::from_u32);
        let mut surrogates = BTreeMap::new();
        let mut stand_ins = BTreeMap::new();
        for surrogate in wanted {
            let stand_in = free.next().ok_or("Markup leaves no character for an unpaired surrogate.")?;
            surrogates.insert(stand_in, surrogate);
            stand_ins.insert(surrogate, stand_in);
        }
        let mut text = String::new();
        text.try_reserve(units.len().saturating_mul(3)).map_err(|_| "Cannot reserve markup with unpaired surrogates.")?;
        text.extend(char::decode_utf16(units.iter().copied()).map(|unit| unit.unwrap_or_else(|error| stand_ins[&error.unpaired_surrogate()])));
        Ok(Self { text, surrogates })
    }

    /// The text with its surrogates, if it has any.
    fn exact(&self, text: &str, available: usize) -> Result<Option<DomString>, String> {
        if !text.contains(|ch| self.surrogates.contains_key(&ch)) { return Ok(None); }
        let mut units = Vec::new();
        units.try_reserve_exact(text.len()).map_err(|_| "Cannot reserve text with unpaired surrogates.")?;
        for ch in text.chars() {
            match self.surrogates.get(&ch) {
                Some(&surrogate) => units.push(surrogate),
                None => units.extend_from_slice(ch.encode_utf16(&mut [0; 2])),
            }
        }
        DomString::from_units(&units, available).map(Some)
    }

    fn restore(&self, text: &mut DomString, available: usize) -> Result<bool, String> {
        let exact = self.exact(text.render_projection(), available)?;
        let found = exact.is_some();
        if let Some(exact) = exact { *text = exact; }
        Ok(found)
    }

    fn holds(&self, kind: &NodeKind) -> bool {
        let has = |text: &str| text.contains(|ch| self.surrogates.contains_key(&ch));
        match kind {
            NodeKind::Element { tag, attrs, .. } => has(tag) || attrs.iter().any(|attr| has(&attr.name.qualified) || has(&attr.value)),
            NodeKind::Text(data) | NodeKind::Cdata(data) | NodeKind::Comment(data) | NodeKind::ProcessingInstruction { data, .. } => has(data),
            NodeKind::DocumentType(names) => has(&names.name) || has(&names.public_id) || has(&names.system_id),
            NodeKind::DocumentFragment => false,
        }
    }

    fn restore_kind(&self, kind: &mut NodeKind, namespace: Namespace, available: usize) -> Result<(), String> {
        match kind {
            NodeKind::Element { tag, expanded_name, id, href, attrs } => {
                if let Some(local) = self.exact(tag, available)? {
                    *tag = local.render_projection().to_owned();
                    match expanded_name.first_mut() {
                        Some(name) => name.local = Some(local),
                        None => {
                            let namespace = match namespace {
                                Namespace::Html => ElementNamespaceValue::Html,
                                Namespace::Svg => ElementNamespaceValue::Svg,
                                _ => return Err("The namespace of a parsed element is unavailable.".into()),
                            };
                            expanded_name.push(ExpandedElementName { namespace, prefix: None, local: Some(local) });
                        }
                    }
                }
                for attr in attrs {
                    // The names that get a namespace have ASCII characters only.
                    self.restore(&mut attr.name.qualified, available)?;
                    if !self.restore(&mut attr.value, available)? { continue; }
                    let shown = || Some(attr.value.render_projection().to_owned());
                    if attr.name.html_is("id") && id.is_some() { *id = shown(); }
                    if attr.name.html_is("href") && href.is_some() { *href = shown(); }
                }
            }
            // The target of an instruction has ASCII characters only.
            NodeKind::Text(data) | NodeKind::Cdata(data) | NodeKind::Comment(data) | NodeKind::ProcessingInstruction { data, .. } => { self.restore(data, available)?; }
            NodeKind::DocumentType(names) => {
                for text in [&mut names.name, &mut names.public_id, &mut names.system_id] { self.restore(text, available)?; }
            }
            NodeKind::DocumentFragment => {}
        }
        Ok(())
    }

    pub(super) fn put_back(&self, document: &mut Document, available: usize) -> Result<(), String> {
        for node in 0..document.nodes.len() {
            if !self.holds(&document.nodes[node].kind) { continue; }
            let namespace = document.nodes[node].namespace;
            let mut record = Node { kind: NodeKind::DocumentFragment, children: Vec::new(), namespace };
            document.nodes.swap_record(node, &mut record);
            let restored = self.restore_kind(&mut record.kind, namespace, available);
            document.nodes.swap_record(node, &mut record);
            restored?;
        }
        if let Some(title) = self.exact(&document.title, available)? { document.title = title.render_projection().to_owned(); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dom_string::DomStringRef, html::{parse_contextual_markup, parse_inert_markup, FragmentContext}};

    fn units(text: &str) -> Vec<u16> {
        // In these tests the letter Z stands for the unpaired surrogate.
        text.encode_utf16().map(|unit| if unit == u16::from(b'Z') { 0xd800 } else { unit }).collect()
    }

    fn fragment(text: &str) -> Document {
        parse_contextual_markup(DomStringRef::Raw(&units(text)), FragmentContext::html("div"), false, usize::MAX).unwrap()
    }

    #[test]
    fn every_kind_of_node_keeps_its_surrogates() {
        let document = fragment("<p id=aZ href=Zb Zc=1 title='&amp;Z'>x&ltZ<!--Zc--><yZ></yZ></p><svg><gZ/></svg><math><mZ></mZ></math><?a bZ?><?cZ d?>");
        let p = document.nodes[0].children[0];
        let NodeKind::Element { id, href, attrs, .. } = &document.nodes[p].kind else { panic!("element") };
        assert_eq!((id.as_deref(), href.as_deref()), (Some("a\u{fffd}"), Some("\u{fffd}b")));
        let values: Vec<_> = attrs.iter().map(|attr| (attr.name.qualified.code_units().collect::<Vec<_>>(), attr.value.code_units().collect::<Vec<_>>())).collect();
        let expected: Vec<_> = [("id", "aZ"), ("href", "Zb"), ("Zc", "1"), ("title", "&Z")].map(|(name, value)| (units(name), units(value))).into();
        assert_eq!(values, expected);
        let children = &document.nodes[p].children;
        for (&child, text) in children.iter().zip(["x<Z", "Zc"]) {
            assert_eq!(document.nodes[child].kind.character_dom_string().unwrap().code_units().collect::<Vec<_>>(), units(text));
            assert_eq!(document.nodes.parent(child), Some(p));
        }
        let svg = document.nodes[document.nodes[0].children[1]].children[0];
        let math = document.nodes[document.nodes[0].children[2]].children[0];
        for (&child, text) in document.nodes[0].children[3..].iter().zip(["bZ", "?cZ d?"]) {
            assert_eq!(document.nodes[child].kind.character_dom_string().unwrap().code_units().collect::<Vec<_>>(), units(text));
        }
        assert!(matches!(&document.nodes[document.nodes[0].children[3]].kind, NodeKind::ProcessingInstruction { target, .. } if target == "a"));
        for (node, name) in [(children[2], "yZ"), (svg, "gZ"), (math, "mZ")] {
            let NodeKind::Element { tag, expanded_name, .. } = &document.nodes[node].kind else { panic!("element") };
            assert_eq!(tag, &name.replace('Z', "\u{fffd}"));
            assert_eq!(expanded_name[0].local.as_ref().unwrap().code_units().collect::<Vec<_>>(), units(name));
        }
    }

    #[test]
    fn a_doctype_and_a_title_keep_their_surrogates() {
        let (document, doctype) = parse_inert_markup(DomStringRef::Raw(&units("<!doctype htmlZ public 'Zp' 'sZ'><title>aZ</title>")), 100, usize::MAX, &|| Ok(())).unwrap();
        let NodeKind::DocumentType(names) = &document.nodes[doctype.unwrap()].kind else { panic!("doctype") };
        for (text, expected) in [(&names.name, "htmlZ"), (&names.public_id, "Zp"), (&names.system_id, "sZ")] {
            assert_eq!(text.code_units().collect::<Vec<_>>(), units(expected));
        }
        assert_eq!(document.title, "a\u{fffd}");
        assert_eq!(document.mode, crate::html::DocumentMode::Quirks);
    }

    #[test]
    fn a_stand_in_is_no_character_of_the_markup() {
        // The first choice is in the markup, and the next two come from references.
        let document = fragment("\u{10ffff}Z&#x10fffe;&#1114109;&#x10FFFC");
        let text = document.nodes[1].kind.character_dom_string().unwrap();
        assert_eq!(text.code_units().collect::<Vec<_>>(), units("\u{10ffff}Z\u{10fffe}\u{10fffd}\u{10fffc}"));
        let all: Vec<u16> = (0xd800..0xdc00).rev().chain(0xdc00..0xe000).collect();
        let document = parse_contextual_markup(DomStringRef::Raw(&all), FragmentContext::html("div"), false, usize::MAX).unwrap();
        assert!(document.nodes[1].kind.character_dom_string().unwrap().code_units().eq(all));
    }

    #[test]
    fn halves_that_meet_become_one_character() {
        let source = [0xd83d, 0, 0xde00];
        let document = parse_contextual_markup(DomStringRef::Raw(&source), FragmentContext::html("div"), false, usize::MAX).unwrap();
        let text = document.nodes[1].kind.character_dom_string().unwrap();
        assert_eq!(text.scalar().unwrap(), "\u{1f600}");
    }
}
