//! XML structure of SVG documents: markup, bounded internal entities and
//! namespaces. Nothing named by a document type is ever fetched.
//! https://www.w3.org/TR/xml/ and https://www.w3.org/TR/xml-names/
use super::*;

pub(super) const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
pub(super) const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";
const MAX_ENTITIES: usize = 256;
const MAX_ENTITY_DEPTH: usize = 16;

pub(in super::super) fn looks_like(data: &[u8]) -> bool {
    // A byte limit must not cut a UTF-8 sequence in half. The outer image
    // loader already caps input; the SVG decoder applies its tighter limit.
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        let ending = if rest.starts_with("<?") {
            "?>"
        } else if rest.starts_with("<!--") {
            "-->"
        } else {
            let name = rest.strip_prefix("<!DOCTYPE").map(str::trim_start).or_else(|| rest.strip_prefix('<'));
            return name.is_some_and(|name| {
                let end = name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/' | '[')).unwrap_or(0);
                &name[..end] == "svg" || name[..end].ends_with(":svg")
            });
        };
        let Some(end) = rest.find(ending) else {
            return false;
        };
        rest = rest[end + ending.len()..].trim_start();
    }
}

fn name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b':' | b'.') || !byte.is_ascii()
}
fn name_start(byte: u8) -> bool {
    name_byte(byte) && !byte.is_ascii_digit() && !matches!(byte, b'-' | b'.')
}
fn name_length(bytes: &[u8]) -> usize {
    if !bytes.first().is_some_and(|&byte| name_start(byte)) {
        return 0;
    }
    bytes.iter().take_while(|&&byte| name_byte(byte)).count()
}

/// A built-in or numeric character reference without its delimiters.
fn character(name: &str) -> Option<char> {
    let number = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        _ => match name.strip_prefix("#x") {
            Some(value) => u32::from_str_radix(value, 16).ok()?,
            None => name.strip_prefix('#')?.parse().ok()?,
        },
    };
    char::from_u32(number).filter(|&c| c != '\0' && (!c.is_control() || matches!(c, '\n' | '\r' | '\t')))
}

/// General entities from the internal subset. External ones have no value.
#[derive(Default)]
struct Entities {
    values: HashMap<String, Option<String>>,
    expanded: usize,
}

impl Entities {
    fn text(&mut self, text: &str, work: &mut Work<'_>) -> ImageResult<String> {
        let mut out = String::with_capacity(text.len());
        self.expand(text, 0, &mut out, work)?;
        Ok(out)
    }

    fn expand(&mut self, text: &str, depth: usize, out: &mut String, work: &mut Work<'_>) -> ImageResult<()> {
        let mut rest = text;
        while let Some(at) = rest.find('&') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let end = rest.find(';').filter(|&end| end <= 64).ok_or("Invalid SVG XML character reference.")?;
            let name = &rest[..end];
            rest = &rest[end + 1..];
            if let Some(character) = character(name) {
                out.push(character);
                continue;
            }
            let value = match self.values.get(name) {
                Some(Some(value)) => value.clone(),
                Some(None) => return Err("SVG external entities are never fetched.".into()),
                None => return Err("SVG only supports built-in, internal and Unicode character references.".into()),
            };
            if value.contains('<') {
                return Err("SVG entities that contain markup are not implemented.".into());
            }
            if depth >= MAX_ENTITY_DEPTH {
                return Err("SVG entity nesting limit or cycle reached.".into());
            }
            self.expanded += value.len();
            if self.expanded > MAX_EXPANDED {
                return Err("SVG entity expansion limit reached (1 MiB).".into());
            }
            work.tick(value.len() + 1)?;
            self.expand(&value, depth + 1, out, work)?;
        }
        out.push_str(rest);
        Ok(())
    }

    /// Read a document type and return its length.
    fn doctype(&mut self, text: &str, work: &mut Work<'_>) -> ImageResult<usize> {
        const TRUNCATED: &str = "Unterminated SVG document type.";
        let bytes = text.as_bytes();
        let mut at = "<!DOCTYPE".len();
        loop {
            work.tick(1)?;
            match bytes.get(at).ok_or(TRUNCATED)? {
                b'>' => return Ok(at + 1),
                b'[' => at = self.subset(text, at + 1, work)?,
                b'<' => return Err("Invalid SVG document type.".into()),
                quote @ (b'"' | b'\'') => at += 2 + text[at + 1..].find(*quote as char).ok_or(TRUNCATED)?,
                _ => at += 1,
            }
        }
    }

    /// Read an internal subset and return the position after its bracket.
    fn subset(&mut self, text: &str, mut at: usize, work: &mut Work<'_>) -> ImageResult<usize> {
        const TRUNCATED: &str = "Unterminated SVG document type.";
        // Declarations after an unread parameter entity must not be used.
        let mut complete = true;
        loop {
            work.tick(1)?;
            let rest = &text[at..];
            let trimmed = rest.trim_start();
            at += rest.len() - trimmed.len();
            let rest = trimmed;
            if rest.starts_with(']') {
                return Ok(at + 1);
            }
            let length = if rest.starts_with('%') {
                complete = false;
                rest.find(';').ok_or(TRUNCATED)? + 1
            } else if rest.starts_with("<!--") {
                rest[4..].find("-->").ok_or(TRUNCATED)? + 7
            } else if rest.starts_with("<?") {
                rest.find("?>").ok_or(TRUNCATED)? + 2
            } else if rest.starts_with("<!") {
                let mut end = 2;
                loop {
                    match rest.as_bytes().get(end).ok_or(TRUNCATED)? {
                        b'>' => break,
                        quote @ (b'"' | b'\'') => end += 2 + rest[end + 1..].find(*quote as char).ok_or(TRUNCATED)?,
                        _ => end += 1,
                    }
                }
                if let Some(entity) = rest[..end].strip_prefix("<!ENTITY").filter(|_| complete) {
                    self.declare(entity)?;
                }
                end + 1
            } else if rest.is_empty() {
                return Err(TRUNCATED.into());
            } else {
                return Err("Invalid SVG document type.".into());
            };
            work.tick(length)?;
            at += length;
        }
    }

    fn declare(&mut self, declaration: &str) -> ImageResult<()> {
        let declaration = declaration.trim_start();
        // Parameter entities only matter inside the document type.
        if declaration.starts_with('%') {
            return Ok(());
        }
        let end = name_length(declaration.as_bytes());
        if end == 0 {
            return Err("Invalid SVG entity declaration.".into());
        }
        let (name, value) = declaration.split_at(end);
        let value = value.trim_start();
        let value = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let mut rest = &value[1..1 + value[1..].find(quote).ok_or("Invalid SVG entity declaration.")?];
                // Character references expand here and others on use.
                let mut out = String::with_capacity(rest.len());
                while let Some(at) = rest.find("&#") {
                    out.push_str(&rest[..at]);
                    let end = rest[at..].find(';').ok_or("Invalid SVG XML character reference.")? + at;
                    out.push(character(&rest[at + 1..end]).ok_or("Invalid SVG XML character reference.")?);
                    rest = &rest[end + 1..];
                }
                out.push_str(rest);
                Some(out)
            }
            _ => None,
        };
        // The first declaration of a name applies.
        if !self.values.contains_key(name) {
            if self.values.len() >= MAX_ENTITIES {
                return Err("SVG entity declaration limit reached (256).".into());
            }
            self.values.insert(name.into(), value);
        }
        Ok(())
    }
}

/// Character data keeps its place among the children of text content. Other
/// elements only need their combined text.
fn append_text(nodes: &mut Vec<Node>, parent: usize, text: &str) -> ImageResult<()> {
    let content = matches!(nodes[parent].name.as_str(), "text" | "tspan" | "textPath" | "a")
        && std::iter::successors(Some(parent), |&at| nodes[at].parent).any(|at| nodes[at].name == "text");
    if !content {
        nodes[parent].text.push_str(text);
        return Ok(());
    }
    if let Some(&last) = nodes[parent].children.last().filter(|&&last| nodes[last].name == "#text") {
        nodes[last].text.push_str(text);
        return Ok(());
    }
    if nodes.len() >= MAX_NODES {
        return Err("SVG element or nesting limit reached.".into());
    }
    let index = nodes.len();
    nodes.push(Node { name: "#text".into(), attrs: Attributes::new(), children: Vec::new(), parent: Some(parent), text: text.into() });
    nodes[parent].children.push(index);
    Ok(())
}

/// The XML declaration may name any encoding whose bytes decode the same way.
fn check_encoding(declaration: &str, text: &str) -> ImageResult<()> {
    let Some((_, value)) = declaration.split_once("encoding") else {
        return Ok(());
    };
    let value = value.trim_start().trim_start_matches('=').trim_start();
    let value = value.trim_start_matches(['"', '\'']);
    let value = value[..value.find(['"', '\'']).unwrap_or(value.len())].to_ascii_lowercase();
    let ascii = ["us-ascii", "ascii", "iso-8859-", "windows-125"].iter().any(|name| value.starts_with(name));
    if matches!(value.as_str(), "utf-8" | "utf8") || ascii && text.is_ascii() {
        Ok(())
    } else {
        Err("SVG XML must use UTF-8.".into())
    }
}

struct Open<'a> {
    name: &'a str,
    /// None inside content from another namespace, which never renders.
    node: Option<usize>,
    /// The element of another namespace whose content this is.
    outside: Option<usize>,
    scopes: usize,
}

/// Build the element tree. Inline fragments come from an HTML tree that has
/// already assigned namespaces, so only documents resolve them here.
pub(super) fn parse_xml(text: &str, document: bool, work: &mut Work<'_>) -> ImageResult<Vec<Node>> { read_xml(text, document, None, work) }

/// Also copy a document with the elements of other namespaces.
pub(super) fn read_xml(text: &str, document: bool, mut tree: Option<&mut foreign::Tree>, work: &mut Work<'_>) -> ImageResult<Vec<Node>> {
    let text = text.trim_start_matches('\u{feff}');
    let bytes = text.as_bytes();
    let mut nodes = Vec::<Node>::new();
    let mut stack = Vec::<Open>::new();
    let mut scopes = Vec::<(&str, String)>::new();
    let mut entities = Entities::default();
    let mut at = 0usize;
    let (mut declared, mut typed) = (false, false);
    // A document without any namespace declaration for its root is read as SVG.
    let mut implied = false;
    // Only a file with rules needs the elements of other namespaces.
    let ruled = document && (text.contains("<style") || text.contains(":style"));
    while at < bytes.len() {
        work.tick(1)?;
        if bytes[at] != b'<' {
            let end = at + text[at..].find('<').unwrap_or(bytes.len() - at);
            if let Some(open) = stack.last() {
                let content = entities.text(&text[at..end], work)?;
                if let Some(tree) = tree.as_deref_mut() { tree.text(&content)?; }
                if let Some(parent) = open.node {
                    append_text(&mut nodes, parent, &content)?;
                } else if let Some(at) = open.outside.filter(|_| content.contains(|c| !matches!(c, ' ' | '\t' | '\n'))) {
                    nodes[at].text = "x".into();
                }
            } else if !text[at..end].trim().is_empty() {
                return Err("SVG text occurs outside the root element.".into());
            }
            at = end;
            continue;
        }
        if text[at..].starts_with("<!--") {
            let end = text[at + 4..].find("-->").ok_or("Unterminated SVG XML comment.")?;
            if text[at + 4..at + 4 + end].contains("--") {
                return Err("Invalid SVG XML comment.".into());
            }
            at += 4 + end + 3;
            continue;
        }
        if text[at..].starts_with("<![CDATA[") {
            let end = text[at + 9..].find("]]>").ok_or("Unterminated SVG CDATA.")?;
            let open = stack.last().ok_or("SVG CDATA needs a containing element.")?;
            if let Some(tree) = tree.as_deref_mut() { tree.text(&text[at + 9..at + 9 + end])?; }
            if let Some(parent) = open.node {
                append_text(&mut nodes, parent, &text[at + 9..at + 9 + end])?;
            } else if let Some(at) = open.outside.filter(|_| text[at + 9..at + 9 + end].contains(|c| !matches!(c, ' ' | '\t' | '\n'))) {
                nodes[at].text = "x".into();
            }
            at += 9 + end + 3;
            continue;
        }
        if text[at..].starts_with("<?") {
            let end = text[at + 2..].find("?>").ok_or("Unterminated SVG XML processing instruction.")?;
            let instruction = &text[at + 2..at + 2 + end];
            let target = &instruction[..name_length(instruction.as_bytes())];
            if target.eq_ignore_ascii_case("xml") {
                if !nodes.is_empty() || declared || typed {
                    return Err("Invalid SVG XML declaration or processing instruction.".into());
                }
                check_encoding(instruction, text)?;
                declared = true;
            } else if target.is_empty() {
                return Err("Invalid SVG XML processing instruction.".into());
            }
            // Other instructions, such as external style sheets, are not
            // resources that an image document may load.
            at += 2 + end + 2;
            continue;
        }
        if text[at..].starts_with("<!DOCTYPE") && nodes.is_empty() && !typed {
            typed = true;
            at += entities.doctype(&text[at..], work)?;
            continue;
        }
        if text[at..].starts_with("<!") {
            return Err("Invalid SVG document type or markup declaration.".into());
        }
        at += 1;
        let closing = bytes.get(at) == Some(&b'/');
        if closing {
            at += 1;
        }
        let length = name_length(&bytes[at..]);
        if length == 0 {
            return Err("Invalid SVG XML element name.".into());
        }
        let name = &text[at..at + length];
        at += length;
        let mut attrs: Vec<(&str, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            let separated = bytes.get(at).is_some_and(u8::is_ascii_whitespace);
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            match bytes.get(at) {
                Some(b'>') => {
                    at += 1;
                    break;
                }
                Some(b'/') if !closing && bytes.get(at + 1) == Some(&b'>') => {
                    at += 2;
                    self_closing = true;
                    break;
                }
                None => return Err("Truncated SVG XML tag.".into()),
                _ if closing => return Err("Invalid SVG closing tag.".into()),
                _ => {}
            }
            if !separated {
                return Err("SVG XML attributes require whitespace separation.".into());
            }
            if attrs.len() >= 64 {
                return Err("SVG attribute limit reached (64 per element).".into());
            }
            let length = name_length(&bytes[at..]);
            if length == 0 {
                return Err("Invalid SVG XML attribute name.".into());
            }
            let key = &text[at..at + length];
            at += length;
            if attrs.iter().any(|(old, _)| *old == key) {
                return Err("Duplicate SVG XML attribute.".into());
            }
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            if bytes.get(at) != Some(&b'=') {
                return Err("SVG XML attributes require values.".into());
            }
            at += 1;
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            let quote = *bytes
                .get(at)
                .filter(|&&b| matches!(b, b'\'' | b'"'))
                .ok_or("SVG attribute values must be quoted.")?;
            at += 1;
            let start = at;
            while bytes.get(at).is_some_and(|&b| b != quote) {
                if bytes[at] == b'<' {
                    return Err("Invalid '<' in SVG attribute.".into());
                }
                at += 1;
            }
            if at == bytes.len() {
                return Err("Truncated SVG attribute value.".into());
            }
            attrs.push((key, entities.text(&text[start..at], work)?));
            at += 1;
        }
        if closing {
            let open = stack.pop().ok_or("Unexpected SVG closing tag.")?;
            if open.name != name {
                return Err("Mismatched SVG XML closing tag.".into());
            }
            scopes.truncate(open.scopes);
            if let Some(tree) = tree.as_deref_mut() { tree.close(); }
            continue;
        }
        if stack.len() >= MAX_DEPTH {
            return Err("SVG XML node or nesting limit reached.".into());
        }
        if stack.is_empty() && !nodes.is_empty() {
            return Err("SVG needs exactly one root element.".into());
        }
        let outer = scopes.len();
        let mut local = name;
        let mut other = "";
        let mut drawn = stack.last().is_none_or(|open| open.node.is_some());
        if document {
            for (key, value) in &attrs {
                if let Some(prefix) = key.strip_prefix("xmlns:").or_else(|| (*key == "xmlns").then_some("")) {
                    scopes.push((prefix, value.clone()));
                }
            }
            work.tick(scopes.len())?;
            let namespace = |prefix: &str| scopes.iter().rev().find(|(name, _)| *name == prefix).map(|(_, uri)| uri.as_str());
            let (prefix, rest) = name.split_once(':').unwrap_or(("", name));
            local = rest;
            if stack.is_empty() {
                implied = prefix.is_empty() && namespace("").is_none();
            }
            let own = namespace(prefix).or((implied && prefix.is_empty()).then_some(SVG_NAMESPACE));
            drawn &= own == Some(SVG_NAMESPACE);
            other = own.unwrap_or("");
            if stack.is_empty() && !drawn {
                return Err("Unsupported SVG namespace.".into());
            }
            if let Some(tree) = tree.as_deref_mut() {
                tree.open(local, own, &attrs, &namespace, drawn)?;
                if self_closing { tree.close(); }
            }
        }
        let xlink = |key: &str| {
            let (prefix, local) = key.split_once(':')?;
            let (_, uri) = scopes.iter().rev().find(|(name, _)| *name == prefix)?;
            (uri == XLINK_NAMESPACE).then(|| format!("xlink:{local}"))
        };
        let seen = drawn || ruled && stack.last().is_some_and(|open| open.node.is_some());
        let mut others: Attributes = attrs.into_iter().filter(|_| seen).map(|(key, value)| (xlink(key).unwrap_or_else(|| key.to_owned()), value)).collect();
        let node = if drawn {
            if nodes.len() >= MAX_NODES {
                return Err("SVG XML node or nesting limit reached.".into());
            }
            let attrs = std::mem::take(&mut others);
            let index = nodes.len();
            let parent = stack.last().and_then(|open| open.node);
            nodes.push(Node { name: local.into(), attrs, children: Vec::new(), parent, text: String::new() });
            if let Some(parent) = parent {
                nodes[parent].children.push(index);
            }
            Some(index)
        } else {
            None
        };
        // Selectors see the outermost element of other content as a sibling.
        let outside = match stack.last() {
            Some(Open { node: Some(parent), .. }) if node.is_none() && ruled => {
                if nodes.len() >= MAX_NODES {
                    return Err("SVG XML node or nesting limit reached.".into());
                }
                let index = nodes.len();
                nodes.push(Node { name: selector::foreign(other, local), attrs: others, children: Vec::new(), parent: Some(*parent), text: String::new() });
                nodes[*parent].children.push(index);
                Some(index)
            }
            Some(Open { outside: Some(at), .. }) => {
                nodes[*at].text = "x".into();
                None
            }
            _ => None,
        };
        if self_closing {
            scopes.truncate(outer);
        } else {
            stack.push(Open { name, node, outside, scopes: outer });
        }
    }
    if !stack.is_empty() || nodes.first().is_none_or(|n| n.name != "svg") {
        return Err("SVG root element is missing or unclosed.".into());
    }
    if !document && nodes[0].attr("xmlns").is_some_and(|value| value != SVG_NAMESPACE) {
        return Err("Unsupported SVG namespace.".into());
    }
    Ok(nodes)
}
