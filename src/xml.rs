//! XML documents as trees of ordinary document nodes.
//! https://www.w3.org/TR/xml/ and https://www.w3.org/TR/xml-names/
//!
//! The processor does not validate, and it never retrieves anything that a
//! document names. It reads the whole internal subset of the document type:
//! internal entities, default values and types of attributes take effect. An
//! input that is not well-formed gives an error and no repaired tree.
//!
//! Entities are read from a list of inputs, so neither they nor nested
//! elements use the native stack.
use super::*;
use std::rc::Rc;

#[path = "xml_dtd.rs"]
mod dtd;
#[cfg(test)]
#[path = "xml_tests.rs"]
mod tests;

const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
const ERROR_NAMESPACE: &str = "http://www.mozilla.org/newlayout/xml/parsererror.xml";
const ENDED: &str = "The input ends too early.";

/// Why there is no document.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The input is not well-formed, or its namespaces are not.
    Malformed(Problem),
    /// A limit was reached or the work was cancelled.
    Stopped(String),
}

/// An error and the place in the document where reading stopped.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub(crate) message: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, text: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(text, "XML error on line {} at column {}: {}", self.line, self.column, self.message)
    }
}

type Outcome<T> = Result<T, Failure>;

impl From<String> for Failure {
    fn from(message: String) -> Self { Self::Stopped(message) }
}

fn malformed(message: impl Into<String>) -> Failure {
    Failure::Malformed(Problem { message: message.into(), line: 0, column: 0 })
}

fn bad<T>(message: impl Into<String>) -> Outcome<T> { Err(malformed(message)) }

fn copy(text: &str) -> Outcome<String> {
    let mut owned = String::new();
    append(&mut owned, text)?;
    Ok(owned)
}

fn append(target: &mut String, text: &str) -> Outcome<()> {
    target.try_reserve(text.len()).map_err(|_| Failure::Stopped("Cannot reserve XML text.".into()))?;
    target.push_str(text);
    Ok(())
}

fn push<T>(list: &mut Vec<T>, item: T) -> Outcome<()> {
    list.try_reserve(1).map_err(|_| Failure::Stopped("Cannot reserve an XML record.".into()))?;
    list.push(item);
    Ok(())
}

fn space(byte: u8) -> bool { matches!(byte, b' ' | b'\t' | b'\r' | b'\n') }

pub(crate) fn legal(ch: char) -> bool {
    ch >= ' ' && !matches!(ch, '\u{FFFE}' | '\u{FFFF}') || matches!(ch, '\t' | '\n' | '\r')
}

pub(crate) fn name_start(ch: char) -> bool {
    matches!(ch, ':' | 'A'..='Z' | '_' | 'a'..='z' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}'
        | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}'
        | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}'
        | '\u{10000}'..='\u{EFFFF}')
}

pub(crate) fn name_part(ch: char) -> bool {
    name_start(ch) || matches!(ch, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

/// https://www.w3.org/TR/xml/#NT-PubidChar
pub(crate) fn public_character(ch: char) -> bool { ch.is_ascii_alphanumeric() || " \r\n-'()+,./:=?;!*#@$_%".contains(ch) }

/// The prefix and local part of a name in a document with namespaces.
fn split(name: &str) -> Outcome<(Option<&str>, &str)> {
    let Some((prefix, local)) = name.split_once(':') else { return Ok((None, name)) };
    if prefix.is_empty() || !local.starts_with(name_start) || local.contains(':') {
        return bad(format!("\"{name}\" is not a name with one prefix."));
    }
    Ok((Some(prefix), local))
}

/// Entities, notations and targets of processing instructions have no prefix.
fn unprefixed(name: &str) -> Outcome<()> {
    if name.contains(':') { bad(format!("The name \"{name}\" must not contain a colon.")) } else { Ok(()) }
}

/// Text and the position in it.
struct Scanner { text: Rc<str>, at: usize }

impl Scanner {
    fn new(text: Rc<str>) -> Self { Self { text, at: 0 } }
    fn rest(&self) -> &str { &self.text[self.at..] }
    fn next(&self) -> Option<u8> { self.text.as_bytes().get(self.at).copied() }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.rest().starts_with(text);
        if found { self.at += text.len(); }
        found
    }

    fn expect(&mut self, text: &str) -> Outcome<()> {
        if self.eat(text) { return Ok(()); }
        if text.starts_with(self.rest()) { return bad(ENDED); }
        bad(format!("\"{text}\" is missing."))
    }

    /// Skip white space and tell whether there was any.
    fn space(&mut self) -> bool {
        let count = self.rest().bytes().take_while(|&byte| space(byte)).count();
        self.at += count;
        count > 0
    }

    fn need_space(&mut self) -> Outcome<()> {
        if self.space() { Ok(()) } else if self.next().is_none() { bad(ENDED) } else { bad("White space is missing.") }
    }

    /// Characters that names consist of, of which there is at least one.
    fn token(&mut self) -> Outcome<&str> {
        let rest = &self.text[self.at..];
        let length = rest.find(|ch| !name_part(ch)).unwrap_or(rest.len());
        if length == 0 { return if rest.is_empty() { bad(ENDED) } else { bad("A name is missing.") }; }
        self.at += length;
        Ok(&rest[..length])
    }

    fn name(&mut self) -> Outcome<&str> {
        let token = self.token()?;
        if token.starts_with(name_start) { Ok(token) } else { bad(format!("\"{token}\" is not a name.")) }
    }

    /// The text before `end`, which is skipped as well.
    fn until(&mut self, end: &str) -> Outcome<&str> {
        let rest = &self.text[self.at..];
        let Some(length) = rest.find(end) else { self.at = self.text.len(); return bad(ENDED) };
        self.at += length + end.len();
        Ok(&rest[..length])
    }

    fn quoted(&mut self) -> Outcome<&str> {
        match self.next() {
            Some(b'"') => { self.at += 1; self.until("\"") }
            Some(b'\'') => { self.at += 1; self.until("'") }
            None => bad(ENDED),
            Some(_) => bad("A quoted value is missing."),
        }
    }

    fn equals(&mut self) -> Outcome<()> {
        self.space();
        self.expect("=")?;
        self.space();
        Ok(())
    }

    fn comment(&mut self) -> Outcome<&str> {
        let start = self.at;
        let end = start + self.until("--")?.len();
        // The first two hyphens must be those of the end.
        if self.next().is_none() { return bad(ENDED); }
        if !self.eat(">") { return bad("A comment must not contain \"--\"."); }
        Ok(&self.text[start..end])
    }

    /// The target and data of a processing instruction.
    fn instruction(&mut self) -> Outcome<(String, String)> {
        let target = copy(self.name()?)?;
        if target.eq_ignore_ascii_case("xml") { return bad("An XML declaration is allowed only at the start."); }
        unprefixed(&target)?;
        if self.eat("?>") { return Ok((target, String::new())); }
        self.need_space()?;
        let data = copy(self.until("?>")?)?;
        Ok((target, data))
    }

    /// A system identifier, with a public one before it.
    fn external(&mut self) -> Outcome<Option<(String, String)>> {
        let public = if self.eat("PUBLIC") {
            self.need_space()?;
            self.public()?
        } else if self.eat("SYSTEM") {
            String::new()
        } else {
            return Ok(None);
        };
        self.need_space()?;
        let system = copy(self.quoted()?)?;
        Ok(Some((public, system)))
    }

    fn public(&mut self) -> Outcome<String> {
        let text = self.quoted()?;
        if !text.chars().all(public_character) {
            return bad("A public identifier contains a character that is not allowed.");
        }
        copy(text)
    }
}

enum Reference<'a> { Character(char), Entity(&'a str) }

/// Read what follows an ampersand. Also gives the length with the semicolon.
fn reference(text: &str) -> Outcome<(Reference<'_>, usize)> {
    if let Some(number) = text.strip_prefix('#') {
        let (digits, radix) = number.strip_prefix('x').map_or((number, 10), |digits| (digits, 16));
        let length = digits.bytes().take_while(|&byte| (byte as char).is_digit(radix)).count();
        if length == 0 || !digits[length..].starts_with(';') { return bad("A character reference is not complete."); }
        // A value that does not fit is no character either.
        let ch = u32::from_str_radix(&digits[..length], radix).ok().and_then(char::from_u32).filter(|&ch| legal(ch));
        let Some(ch) = ch else { return bad("A character reference names a character that is not allowed.") };
        return Ok((Reference::Character(ch), text.len() - digits.len() + length + 1));
    }
    let length = text.find(|ch| !name_part(ch)).unwrap_or(text.len());
    let name = &text[..length];
    if !name.starts_with(name_start) { return bad("An ampersand must begin a reference."); }
    if !text[length..].starts_with(';') { return bad(format!("The reference to \"{name}\" has no semicolon.")); }
    unprefixed(name)?;
    Ok((Reference::Entity(name), length + 1))
}

fn predefined(name: &str) -> Option<char> {
    Some(match name { "amp" => '&', "lt" => '<', "gt" => '>', "apos" => '\'', "quot" => '"', _ => return None })
}

/// The document or the replacement text of an entity.
struct Input {
    scanner: Scanner,
    /// Open elements when it began. It must end with the same number.
    open: usize,
}

struct Open { node: usize, name: String, bindings: usize }

/// A prefix, or none for the default, and its namespace. An empty namespace
/// stands for no namespace.
struct Binding { prefix: Option<String>, uri: String }

struct Parser<'a> {
    document: Document,
    /// The largest number of nodes.
    limit: usize,
    charge: &'a mut dyn FnMut(usize) -> Result<(), String>,
    inputs: Vec<Input>,
    open: Vec<Open>,
    bindings: Vec<Binding>,
    /// Characters that are not in a node yet.
    text: String,
    root: bool,
    declarations: dtd::Declarations,
    /// Write down the changes after the first script, for a page.
    scripts: bool,
}

/// Parse the document of a page. An input that is not well-formed gives the
/// document that shows the error, and the error. `broken` tells where the
/// decoder found one, and what it is.
pub(crate) fn parse_page(input: &str, broken: Option<(usize, String)>, scripting: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(Document, Option<Problem>), String> {
    let mut work = 0usize;
    let mut charge = |units: usize| {
        work = work.checked_add(units).filter(|&work| work <= crate::javascript::limits::BROWSER.host_work)
            .ok_or("XML document work limit reached.")?;
        check()
    };
    let (mut document, problem) = match read(input, None, broken, MAX_LOADED_DOCUMENT_NODES, scripting, &mut charge) {
        Ok(document) => (document, None),
        Err(Failure::Malformed(problem)) => (error_document(&problem)?, Some(problem)),
        Err(Failure::Stopped(message)) => return Err(message),
    };
    document.scripting_enabled = scripting;
    if scripting {
        // Only the HTML syntax leaves out the content of this element.
        let kept = document.nodes.iter().enumerate().filter(|(_, node)| html_name(node) == "noscript").map(|(node, _)| node).collect::<Vec<_>>();
        document.ordinary_templates.extend(kept);
    }
    tree_builder::close_details_groups(&mut document, scripting, check)?;
    if let Some(node) = document.title_element(&mut |_| Ok(()))? { document.title = tree_builder::title_text(&document, node); }
    Ok((document, problem))
}

/// Parse a complete document. `limit` is the largest number of nodes with the
/// document itself, and `charge` counts work and copied bytes.
pub(crate) fn parse(input: &str, limit: usize, charge: &mut dyn FnMut(usize) -> Result<(), String>) -> Outcome<Document> {
    read(input, None, None, limit, false, charge)
}

/// The element that a fragment is the content of.
pub(crate) struct Context {
    pub(crate) name: String,
    /// The namespaces of the prefixes in scope, and of names without a prefix.
    pub(crate) bindings: Vec<(Option<String>, String)>,
}

/// Parse the content of an element. The root record holds the nodes in place
/// of the context. No declarations of a document apply.
/// https://html.spec.whatwg.org/multipage/xhtml.html#parsing-xhtml-fragments
pub(crate) fn parse_fragment(input: &str, context: &Context, limit: usize, charge: &mut dyn FnMut(usize) -> Result<(), String>) -> Outcome<Document> {
    read(input, Some(context), None, limit, false, charge)
}

fn read(input: &str, context: Option<&Context>, broken: Option<(usize, String)>, limit: usize, scripts: bool, charge: &mut dyn FnMut(usize) -> Result<(), String>) -> Outcome<Document> {
    let (valid, reason) = broken.map_or((input.len(), None), |(length, reason)| (length, Some(reason)));
    let input = &input[..valid];
    // This mark belongs to the encoding, not to the document.
    let input = input.strip_prefix('\u{FEFF}').filter(|_| context.is_none()).unwrap_or(input);
    let end = input.char_indices().find(|&(_, ch)| !legal(ch)).map(|(at, _)| at);
    let reason = if end.is_some() { Some("The input contains a character that is not allowed.".to_owned()) } else { reason };
    let input = &input[..end.unwrap_or(input.len())];
    charge(input.len())?;
    let text: Rc<str> = if input.contains('\r') { input.replace("\r\n", "\n").replace('\r', "\n").into() } else { input.into() };
    let mut parser = Parser::new(text, limit, charge)?;
    parser.scripts = scripts;
    let failure = match context.map_or(Ok(()), |context| parser.enter(context)).and_then(|()| parser.run()) {
        Ok(()) if reason.is_none() => return Ok(parser.document),
        Ok(()) => malformed(ENDED),
        Err(failure) => failure,
    };
    let Failure::Malformed(Problem { mut message, .. }) = failure else { return Err(failure) };
    if message == ENDED { message = reason.unwrap_or(message); }
    let scanner = &parser.inputs[0].scanner;
    let read = &scanner.text[..scanner.at];
    let line = read.rsplit('\n').next().unwrap_or(read);
    Err(Failure::Malformed(Problem { message, line: read.matches('\n').count() + 1, column: line.chars().count() + 1 }))
}

/// The document that stands for an input that is not well-formed.
/// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-domparser-parsefromstring
pub(crate) fn error_document(problem: &Problem) -> Result<Document, String> {
    let mut free = |_| Ok(());
    let mut parser = match Parser::new("".into(), 3, &mut free) { Ok(parser) => parser, Err(failure) => return Err(failure.text()) };
    let text = problem.to_string();
    let made = parser.element("parsererror", Some(ERROR_NAMESPACE), Vec::new())
        .and_then(|node| parser.add(NodeKind::Text(text.into()), Namespace::None, node));
    match made { Ok(_) => Ok(parser.document), Err(failure) => Err(failure.text()) }
}

impl Failure {
    fn text(self) -> String { match self { Self::Stopped(text) => text, Self::Malformed(problem) => problem.message } }
}

impl<'a> Parser<'a> {
    fn new(text: Rc<str>, limit: usize, charge: &'a mut dyn FnMut(usize) -> Result<(), String>) -> Outcome<Self> {
        let mut document = empty_document("#document", DocumentMode::NoQuirks)?;
        document.kind = DocumentKind::Xml;
        document.content_type = "application/xml".into();
        Ok(Self {
            document, limit, charge, inputs: vec![Input { scanner: Scanner::new(text), open: 0 }], open: Vec::new(),
            bindings: Vec::new(), text: String::new(), root: false, declarations: Default::default(),
            scripts: false,
        })
    }

    fn scanner(&mut self) -> &mut Scanner { &mut self.inputs.last_mut().expect("The document stays in the list.").scanner }

    /// Continue inside of the context of a fragment, as after its start tag.
    fn enter(&mut self, context: &Context) -> Outcome<()> {
        let mut scanner = Scanner::new(context.name.as_str().into());
        scanner.name()?;
        if scanner.next().is_some() { return bad(format!("\"{}\" is not a name.", context.name)); }
        if split(&context.name)?.0 == Some("xmlns") { return bad("An element must not have the prefix \"xmlns\"."); }
        for (prefix, uri) in &context.bindings {
            (self.charge)(uri.len() + 1)?;
            let named = prefix.as_deref().is_none_or(|prefix| prefix.starts_with(name_start) && prefix.chars().all(|ch| ch != ':' && name_part(ch)));
            if !named || !uri.chars().all(legal) { return bad("The context declares a prefix or a namespace that is not allowed."); }
            self.bind(prefix.as_deref(), uri)?;
        }
        self.root = true;
        self.inputs[0].open = 1;
        push(&mut self.open, Open { node: 0, name: copy(&context.name)?, bindings: 0 })
    }

    fn run(&mut self) -> Outcome<()> {
        if self.open.is_empty() { self.declaration()?; }
        loop {
            (self.charge)(1)?;
            let (level, open) = (self.inputs.len(), self.open.len());
            let input = self.inputs.last_mut().expect("The document stays in the list.");
            match input.scanner.next() {
                None if level > 1 => {
                    if open != input.open { return bad("An element must end in the entity that it begins in."); }
                    self.inputs.pop();
                }
                None if open != input.open || !self.root => return bad(ENDED),
                None => return self.flush(),
                Some(b'<') => self.markup()?,
                Some(b'&') => self.reference()?,
                Some(_) => self.characters()?,
            }
        }
    }

    /// https://www.w3.org/TR/xml/#NT-XMLDecl
    fn declaration(&mut self) -> Outcome<()> {
        let scanner = self.scanner();
        if !scanner.rest().strip_prefix("<?xml").is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii() && space(ch as u8))) {
            return Ok(());
        }
        scanner.at += 5;
        scanner.space();
        scanner.expect("version")?;
        scanner.equals()?;
        let version = scanner.quoted()?;
        let minor = version.strip_prefix("1.").filter(|minor| !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit()));
        match minor {
            None => return bad(format!("\"{version}\" is not a version of XML.")),
            // Its characters and line ends differ from those of XML 1.0.
            Some("1") => return bad("XML 1.1 is not supported."),
            Some(_) => {}
        }
        let mut spaced = scanner.space();
        if spaced && scanner.eat("encoding") {
            scanner.equals()?;
            let name = scanner.quoted()?;
            if !name.starts_with(|ch: char| ch.is_ascii_alphabetic())
                || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')) {
                return bad(format!("\"{name}\" is not the name of an encoding."));
            }
            spaced = scanner.space();
        }
        let mut standalone = false;
        if spaced && scanner.eat("standalone") {
            scanner.equals()?;
            standalone = match scanner.quoted()? {
                "yes" => true,
                "no" => false,
                _ => return bad("The standalone declaration must be \"yes\" or \"no\"."),
            };
            scanner.space();
        }
        scanner.expect("?>")?;
        self.declarations.standalone = standalone;
        Ok(())
    }

    fn characters(&mut self) -> Outcome<()> {
        let inside = !self.open.is_empty();
        let scanner = &mut self.inputs.last_mut().expect("The document stays in the list.").scanner;
        let rest = scanner.rest();
        let length = rest.find(['<', '&']).unwrap_or(rest.len());
        let text = &rest[..length];
        if inside {
            if text.contains("]]>") { return bad("Text must not contain \"]]>\"."); }
            append(&mut self.text, text)?;
        } else if let Some(at) = text.bytes().position(|byte| !space(byte)) {
            scanner.at += at;
            return bad("Text is allowed only inside of the document element.");
        }
        scanner.at += length;
        Ok(())
    }

    fn reference(&mut self) -> Outcome<()> {
        if self.open.is_empty() { return bad("A reference is allowed only inside of the document element."); }
        let scanner = &mut self.inputs.last_mut().expect("The document stays in the list.").scanner;
        let (found, length) = reference(&scanner.rest()[1..])?;
        let entity = match found {
            Reference::Character(ch) => Err(ch),
            Reference::Entity(name) => match predefined(name) {
                Some(ch) => Err(ch),
                None => Ok(self.declarations.general(name, false)?),
            },
        };
        match entity {
            Err(ch) => { scanner.at += length + 1; append(&mut self.text, ch.encode_utf8(&mut [0; 4])) }
            // What an entity outside of the document contains stays unknown.
            Ok(dtd::Entity::External | dtd::Entity::Names | dtd::Entity::Unknown) => { scanner.at += length + 1; Ok(()) }
            Ok(dtd::Entity::Unparsed) => bad("A reference names an entity that is not XML."),
            Ok(dtd::Entity::Internal(text)) => { scanner.at += length + 1; self.include(text) }
        }
    }

    /// Continue with the replacement text of an entity.
    fn include(&mut self, text: Rc<str>) -> Outcome<()> {
        (self.charge)(text.len() + self.inputs.len())?;
        if self.inputs.iter().any(|input| Rc::ptr_eq(&input.scanner.text, &text)) { return bad("An entity contains itself."); }
        let open = self.open.len();
        push(&mut self.inputs, Input { scanner: Scanner::new(text), open })
    }

    fn markup(&mut self) -> Outcome<()> {
        let inside = !self.open.is_empty();
        let scanner = self.scanner();
        if scanner.eat("<!--") {
            let text = copy(scanner.comment()?)?;
            return self.leaf(NodeKind::Comment(text.into()));
        }
        if scanner.eat("<?") {
            let (target, data) = scanner.instruction()?;
            return self.leaf(NodeKind::ProcessingInstruction { target, data: data.into() });
        }
        if scanner.rest().starts_with("<![CDATA[") {
            if !inside { return bad("Text is allowed only inside of the document element."); }
            scanner.at += 9;
            let text = copy(scanner.until("]]>")?)?;
            return self.leaf(NodeKind::Cdata(text.into()));
        }
        if scanner.rest().starts_with("<!DOCTYPE") {
            if self.root || self.declarations.present { return bad("A document type must come once and before the document element."); }
            self.scanner().at += 9;
            return self.document_type();
        }
        if scanner.eat("</") { return self.end_tag(); }
        if scanner.rest().starts_with("<!") {
            let cut = ["<!--", "<![CDATA[", "<!DOCTYPE"].iter().any(|start| start.starts_with(scanner.rest()));
            return bad(if cut { ENDED } else { "A declaration is not allowed here." });
        }
        if self.root && !inside { return bad("A document has only one document element."); }
        self.scanner().at += 1;
        self.start_tag()
    }

    /// Put the collected characters into a node.
    fn flush(&mut self) -> Outcome<()> {
        if self.text.is_empty() { return Ok(()); }
        let text = std::mem::take(&mut self.text);
        let parent = self.parent();
        self.add(NodeKind::Text(text.into()), Namespace::None, parent).map(|_| ())
    }

    fn parent(&self) -> usize { self.open.last().map_or(0, |open| open.node) }

    fn leaf(&mut self, kind: NodeKind) -> Outcome<()> {
        self.flush()?;
        let parent = self.parent();
        self.add(kind, Namespace::None, parent).map(|_| ())
    }

    fn add(&mut self, kind: NodeKind, namespace: Namespace, parent: usize) -> Outcome<usize> {
        let nodes = &mut self.document.nodes;
        if nodes.len() >= self.limit { return Err(Failure::Stopped(format!("XML document node limit reached ({} nodes).", self.limit))); }
        let node = nodes.create(kind, namespace)?;
        let moved = nodes.insert(node, parent, None, self.charge)?;
        if let Some(log) = &mut nodes.log { log.moved(moved)?; }
        Ok(node)
    }

    /// The parser has all children of an element. If it is a script, the
    /// script runs with the document as it is now.
    fn finish(&mut self, node: usize) -> Outcome<()> {
        let nodes = &mut self.document.nodes;
        if self.scripts && resource_name(&nodes[node]) == "script" { nodes.log.get_or_insert_default().script(node)?; }
        Ok(())
    }

    fn element(&mut self, name: &str, namespace: Option<&str>, attrs: Vec<Attribute>) -> Outcome<usize> {
        let namespace = namespace.map(|uri| copy(uri).map(DomString::from)).transpose()?;
        let (tag, expanded_name, class) = element_names::prepare(namespace, copy(name)?)?;
        let value = |name: &str| attrs.iter().find(|attr| attr.name.html_is(name)).map(|attr| copy(attr.value.as_str())).transpose();
        let (id, href) = (value("id")?, value("href")?);
        let parent = self.parent();
        self.add(NodeKind::Element { tag, expanded_name, id, href, attrs }, class, parent)
    }

    fn end_tag(&mut self) -> Outcome<()> {
        let input = self.inputs.last_mut().expect("The document stays in the list.");
        let Some(open) = self.open.last() else { return bad("An end tag has no start tag.") };
        if self.open.len() == input.open {
            return bad(if self.inputs.len() > 1 { "An element must end in the entity that it begins in." } else { "An end tag has no start tag." });
        }
        let input = self.inputs.last_mut().expect("The document stays in the list.");
        let name = input.scanner.name()?;
        if name != open.name { return bad(format!("The end tag \"{name}\" does not match the start tag \"{}\".", open.name)); }
        input.scanner.space();
        input.scanner.expect(">")?;
        self.flush()?;
        let Some(open) = self.open.pop() else { return Ok(()) };
        self.bindings.truncate(open.bindings);
        self.finish(open.node)
    }

    fn start_tag(&mut self) -> Outcome<()> {
        let name = copy(self.scanner().name()?)?;
        let (prefix, _) = split(&name)?;
        let mut given = Vec::<(String, String)>::new();
        let mut known = HashSet::new();
        let empty = loop {
            let scanner = self.scanner();
            let spaced = scanner.space();
            if scanner.eat(">") { break false; }
            if scanner.next() == Some(b'/') { scanner.expect("/>")?; break true; }
            if scanner.next().is_none() { return bad(ENDED); }
            if !spaced { return bad("White space is missing between attributes."); }
            let attribute = copy(scanner.name()?)?;
            scanner.equals()?;
            let length = scanner.quoted()?.len();
            let (text, end) = (scanner.text.clone(), scanner.at - 1);
            (self.charge)(self.declarations.of(&name).len())?;
            let declared = self.declarations.attribute(&name, &attribute);
            let tokens = declared.is_some_and(|declared| declared.tokens);
            let value = self.declarations.value(&text, end - length..end, tokens, false, self.charge)?;
            known.try_reserve(1).map_err(|_| Failure::Stopped("Cannot reserve XML attribute names.".into()))?;
            if !known.insert(copy(&attribute)?) { return bad(format!("The attribute \"{attribute}\" is given twice.")); }
            push(&mut given, (attribute, value))?;
        };
        for declared in self.declarations.of(&name) {
            (self.charge)(1)?;
            let Some(value) = declared.default.as_deref().filter(|_| !known.contains(&declared.name)) else { continue };
            (self.charge)(value.len())?;
            push(&mut given, (copy(&declared.name)?, copy(value)?))?;
        }
        let bindings = self.bindings.len();
        for (attribute, uri) in &given {
            let prefix = match split(attribute)? {
                (None, "xmlns") => None,
                (Some("xmlns"), local) => Some(local),
                _ => continue,
            };
            self.bind(prefix, uri)?;
        }
        if prefix == Some("xmlns") { return bad("An element must not have the prefix \"xmlns\"."); }
        let namespace = self.namespace(prefix)?;
        let mut attrs = Vec::new();
        attrs.try_reserve_exact(given.len()).map_err(|_| Failure::Stopped("Cannot reserve XML attributes.".into()))?;
        let mut expanded = HashSet::new();
        for (attribute, value) in given {
            let (prefix, local) = split(&attribute)?;
            let uri = match prefix {
                Some("xmlns") => Some(XMLNS.to_owned()),
                None if local == "xmlns" => Some(XMLNS.to_owned()),
                None => None,
                Some(_) => self.namespace(prefix)?,
            };
            // Names without a prefix are known to differ.
            if let (Some(_), Some(uri)) = (prefix, &uri) {
                expanded.try_reserve(1).map_err(|_| Failure::Stopped("Cannot reserve XML attribute names.".into()))?;
                if !expanded.insert((copy(uri)?, copy(local)?)) { return bad(format!("The attribute \"{local}\" is given twice in one namespace.")); }
            }
            let namespace = match uri {
                Some(uri) => Some(AttributeNamespace {
                    uri: uri.into(), prefix: prefix.map(|prefix| copy(prefix).map(DomString::from)).transpose()?, local: copy(local)?.into(),
                }),
                None => None,
            };
            attrs.push(Attribute { name: AttributeName { namespace: AttributeName::namespace_storage(namespace)?, qualified: attribute.into() }, value: value.into() });
        }
        self.flush()?;
        // The root record counts as one of the nested nodes.
        if self.open.len() + 1 >= MAX_DEPTH { return Err(Failure::Stopped(format!("XML document nesting limit reached ({MAX_DEPTH} open nodes)."))); }
        let node = self.element(&name, namespace.as_deref(), attrs)?;
        self.root = true;
        if empty { self.bindings.truncate(bindings); self.finish(node) } else { push(&mut self.open, Open { node, name, bindings }) }
    }

    /// Bind a prefix, or names without one, to a namespace.
    fn bind(&mut self, prefix: Option<&str>, uri: &str) -> Outcome<()> {
        let reserved = match (prefix, uri) {
            (Some("xmlns"), _) | (_, XMLNS) => true,
            (prefix, uri) => (prefix == Some("xml")) != (uri == XML),
        };
        if reserved || prefix.is_some() && uri.is_empty() {
            let (colon, prefix) = (if prefix.is_some() { ":" } else { "" }, prefix.unwrap_or_default());
            let reason = if reserved { "uses a reserved prefix or namespace" } else { "names no namespace" };
            return bad(format!("The declaration \"xmlns{colon}{prefix}\" {reason}."));
        }
        let binding = Binding { prefix: prefix.map(copy).transpose()?, uri: copy(uri)? };
        push(&mut self.bindings, binding)
    }

    /// The namespace of a prefix, or the default one without a prefix.
    fn namespace(&mut self, prefix: Option<&str>) -> Outcome<Option<String>> {
        if prefix == Some("xml") { return Ok(Some(XML.into())); }
        for binding in self.bindings.iter().rev() {
            (self.charge)(1)?;
            if binding.prefix.as_deref() == prefix { return if binding.uri.is_empty() { Ok(None) } else { copy(&binding.uri).map(Some) }; }
        }
        match prefix { Some(prefix) => bad(format!("The prefix \"{prefix}\" has no namespace.")), None => Ok(None) }
    }

    /// https://www.w3.org/TR/xml/#NT-doctypedecl
    fn document_type(&mut self) -> Outcome<()> {
        let scanner = self.scanner();
        scanner.need_space()?;
        let name = copy(scanner.name()?)?;
        split(&name)?;
        let external = if scanner.space() { scanner.external()? } else { None };
        scanner.space();
        self.declarations.present = true;
        let names = external.as_ref().is_some_and(|(public, _)| dtd::has_names(public));
        // What these document types declare is known.
        self.declarations.external = external.is_some() && !names;
        let (public_id, system_id) = external.unwrap_or_default();
        self.leaf(NodeKind::DocumentType(DocumentTypeData { name: name.into(), public_id: public_id.into(), system_id: system_id.into() }))?;
        if self.scanner().eat("[") {
            self.subset()?;
            self.scanner().space();
        }
        // The declarations of the document itself come first.
        if names { self.declare_names()?; }
        self.scanner().expect(">")
    }
}
