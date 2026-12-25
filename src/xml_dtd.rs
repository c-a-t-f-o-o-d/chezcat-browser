//! The document type of an XML document: the declarations of its internal
//! subset, and what they mean for entities and attribute values.
//! https://www.w3.org/TR/xml/#sec-prolog-dtd
//!
//! An external subset and external entities are known only by name. Names that
//! may be declared there are no error, unless the document stands alone.
use super::*;

#[cfg(test)]
#[path = "xml_dtd_tests.rs"]
mod tests;

#[derive(Clone)]
pub(super) enum Entity {
    Internal(Rc<str>),
    External,
    /// A parameter entity with the names of the references of HTML.
    Names,
    /// Data in another notation.
    Unparsed,
    /// Its declaration may be in a part that is not read.
    Unknown,
}

struct General {
    entity: Entity,
    /// Whether a parameter entity contains the declaration.
    within: bool,
}

pub(super) struct Declared {
    pub(super) name: String,
    /// Whether spaces only separate the tokens of the value.
    pub(super) tokens: bool,
    pub(super) default: Option<String>,
}

#[derive(Default)]
pub(super) struct Declarations {
    pub(super) present: bool,
    pub(super) external: bool,
    pub(super) standalone: bool,
    /// Whether the subset refers to parameter entities.
    parameters: bool,
    /// Whether one of them was not read. It may replace what comes after it.
    ignore: bool,
    general: HashMap<String, General>,
    parameter: HashMap<String, Entity>,
    attributes: HashMap<String, Vec<Declared>>,
}

impl Declarations {
    pub(super) fn of(&self, element: &str) -> &[Declared] { self.attributes.get(element).map_or(&[], Vec::as_slice) }

    pub(super) fn attribute(&self, element: &str, name: &str) -> Option<&Declared> {
        self.of(element).iter().find(|declared| declared.name == name)
    }

    /// Look up an entity. `within` tells whether a parameter entity contains
    /// the reference. https://www.w3.org/TR/xml/#wf-entdeclared
    pub(super) fn general(&self, name: &str, within: bool) -> Outcome<Entity> {
        match self.general.get(name) {
            Some(found) if within || !found.within || !self.standalone => Ok(found.entity.clone()),
            _ if self.standalone || !self.external && !self.parameters => bad(format!("The entity \"{name}\" is not declared.")),
            _ => Ok(Entity::Unknown),
        }
    }

    /// The value that part of a text gives an attribute.
    /// https://www.w3.org/TR/xml/#AVNormalize
    pub(super) fn value(&self, text: &Rc<str>, part: std::ops::Range<usize>, tokens: bool, within: bool,
        charge: &mut dyn FnMut(usize) -> Result<(), String>) -> Outcome<String> {
        let mut value = String::new();
        let mut parts = vec![(text.clone(), part.start, part.end)];
        while let Some((text, at, end)) = parts.last_mut() {
            charge(1)?;
            let rest = &text[*at..*end];
            let length = rest.find(['&', '<', '\t', '\n', '\r']).unwrap_or(rest.len());
            append(&mut value, &rest[..length])?;
            *at += length;
            match rest.as_bytes().get(length) {
                None => { parts.pop(); }
                Some(b'<') => return bad("An attribute value must not contain \"<\"."),
                Some(b'&') => {
                    let (found, length) = reference(&rest[length + 1..])?;
                    *at += length + 1;
                    let entity = match found {
                        Reference::Character(ch) => Err(ch),
                        Reference::Entity(name) => predefined(name).map_or_else(|| self.general(name, within).map(Ok), |ch| Ok(Err(ch)))?,
                    };
                    match entity {
                        Err(ch) => append(&mut value, ch.encode_utf8(&mut [0; 4]))?,
                        Ok(Entity::Unknown) => {}
                        Ok(Entity::External | Entity::Names | Entity::Unparsed) => return bad("An attribute value refers to an entity outside of the document."),
                        Ok(Entity::Internal(next)) => {
                            charge(next.len() + parts.len())?;
                            if parts.iter().any(|(text, ..)| Rc::ptr_eq(text, &next)) { return bad("An entity contains itself."); }
                            let end = next.len();
                            push(&mut parts, (next, 0, end))?;
                        }
                    }
                }
                Some(_) => { append(&mut value, " ")?; *at += 1; }
            }
        }
        if !tokens { return Ok(value); }
        let mut normal = String::new();
        for token in value.split(' ').filter(|token| !token.is_empty()) {
            if !normal.is_empty() { append(&mut normal, " ")?; }
            append(&mut normal, token)?;
        }
        Ok(normal)
    }
}

/// The text that replaces an entity with this literal value. References to
/// other entities stay in it. https://www.w3.org/TR/xml/#intern-replacement
fn replacement(literal: &str) -> Outcome<Rc<str>> {
    let mut text = String::new();
    let mut rest = literal;
    while let Some(at) = rest.find(['%', '&']) {
        append(&mut text, &rest[..at])?;
        if rest.as_bytes()[at] == b'%' { return bad("A parameter entity must not be used inside of a declaration."); }
        let (found, length) = reference(&rest[at + 1..])?;
        let end = at + 1 + length;
        match found {
            Reference::Character(ch) => append(&mut text, ch.encode_utf8(&mut [0; 4]))?,
            Reference::Entity(_) => append(&mut text, &rest[at..end])?,
        }
        rest = &rest[end..];
    }
    append(&mut text, rest)?;
    Ok(text.into())
}

/// The public identifiers of document types that declare the names of the
/// character references of HTML.
/// https://html.spec.whatwg.org/multipage/xhtml.html#parsing-xhtml-documents
const WITH_NAMES: [&str; 11] = [
    "-//W3C//DTD XHTML 1.0 Transitional//EN",
    "-//W3C//DTD XHTML 1.1//EN",
    "-//W3C//DTD XHTML 1.0 Strict//EN",
    "-//W3C//DTD XHTML 1.0 Frameset//EN",
    "-//W3C//DTD XHTML Basic 1.0//EN",
    "-//W3C//DTD XHTML 1.1 plus MathML 2.0//EN",
    "-//W3C//DTD XHTML 1.1 plus MathML 2.0 plus SVG 1.1//EN",
    "-//W3C//DTD MathML 2.0//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.0//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.1//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.2//EN",
];

/// White space in public identifiers does not count.
pub(super) fn has_names(public: &str) -> bool {
    WITH_NAMES.iter().any(|known| public.split(|ch: char| ch.is_ascii() && space(ch as u8)).filter(|word| !word.is_empty()).eq(known.split(' ')))
}

/// A default value that is not used must still have the right form.
fn check(literal: &str) -> Outcome<()> {
    if literal.contains('<') { return bad("An attribute value must not contain \"<\"."); }
    for (at, _) in literal.match_indices('&') { reference(&literal[at + 1..])?; }
    Ok(())
}

impl Scanner {
    /// Names or tokens between parentheses.
    fn choices(&mut self, names: bool) -> Outcome<()> {
        self.expect("(")?;
        loop {
            self.space();
            if names { unprefixed(self.name()?)?; } else { self.token()?; }
            self.space();
            if self.eat(")") { return Ok(()); }
            self.expect("|")?;
        }
    }

    fn repeat(&mut self) { if matches!(self.next(), Some(b'?' | b'*' | b'+')) { self.at += 1; } }

    /// https://www.w3.org/TR/xml/#NT-contentspec
    fn content(&mut self) -> Outcome<()> {
        if self.eat("EMPTY") || self.eat("ANY") { return Ok(()); }
        self.expect("(")?;
        self.space();
        if self.eat("#PCDATA") {
            let mut names = false;
            loop {
                self.space();
                if self.eat(")") { break; }
                self.expect("|")?;
                self.space();
                split(self.name()?)?;
                names = true;
            }
            return if names { self.expect("*") } else { self.eat("*"); Ok(()) };
        }
        // For each open group what separates its members.
        let mut groups = vec![None];
        loop {
            self.space();
            if self.eat("(") { push(&mut groups, None)?; continue; }
            split(self.name()?)?;
            self.repeat();
            loop {
                self.space();
                let next = self.next();
                match (next, groups.last_mut()) {
                    (None, _) => return bad(ENDED),
                    (Some(b')'), _) => {
                        self.at += 1;
                        self.repeat();
                        groups.pop();
                        if groups.is_empty() { return Ok(()); }
                    }
                    (Some(b'|' | b','), Some(group)) if group.is_none() || *group == next => { *group = next; self.at += 1; break; }
                    _ => return bad("The content of an element is not declared correctly."),
                }
            }
        }
    }
}

impl Parser<'_> {
    /// Read the internal subset with its closing bracket.
    pub(super) fn subset(&mut self) -> Outcome<()> {
        let level = self.inputs.len();
        loop {
            (self.charge)(1)?;
            let within = self.inputs.len() > level;
            let scanner = self.scanner();
            scanner.space();
            match scanner.next() {
                None if within => { self.inputs.pop(); }
                None => return bad(ENDED),
                Some(b']') if !within => { scanner.at += 1; return Ok(()); }
                Some(b'%') => {
                    scanner.at += 1;
                    let name = copy(scanner.name()?)?;
                    unprefixed(&name)?;
                    scanner.expect(";")?;
                    self.declarations.parameters = true;
                    match self.declarations.parameter.get(&name).cloned() {
                        Some(Entity::Internal(text)) => self.include(text)?,
                        Some(Entity::Names) => self.declare_names()?,
                        _ => self.declarations.ignore = !self.declarations.standalone,
                    }
                }
                Some(_) => self.declare(within)?,
            }
        }
    }

    /// Declare the names of the character references of HTML. They come from a
    /// table, so nothing is fetched.
    pub(super) fn declare_names(&mut self) -> Outcome<()> {
        if self.declarations.ignore { return Ok(()); }
        for (name, text) in named_references::names() {
            (self.charge)(1)?;
            // A character that begins markup stands for itself.
            let text = if text.contains(['&', '<']) { text.replace('&', "&#38;").replace('<', "&#60;") } else { text.to_owned() };
            self.declarations.general.entry(name.to_owned()).or_insert(General { entity: Entity::Internal(text.into()), within: true });
        }
        Ok(())
    }

    fn declare(&mut self, within: bool) -> Outcome<()> {
        let scanner = self.scanner();
        if scanner.eat("<!--") { return scanner.comment().map(|_| ()); }
        if scanner.eat("<?") { return scanner.instruction().map(|_| ()); }
        if scanner.eat("<!ENTITY") { return self.declare_entity(within); }
        if scanner.eat("<!ATTLIST") { return self.declare_attributes(within); }
        if scanner.eat("<!ELEMENT") {
            scanner.need_space()?;
            split(scanner.name()?)?;
            scanner.need_space()?;
            scanner.content()?;
        } else if scanner.eat("<!NOTATION") {
            scanner.need_space()?;
            unprefixed(scanner.name()?)?;
            scanner.need_space()?;
            if scanner.eat("PUBLIC") {
                scanner.need_space()?;
                scanner.public()?;
                if scanner.space() && scanner.next() != Some(b'>') { scanner.quoted()?; }
            } else if scanner.external()?.is_none() {
                return bad("A notation needs an identifier.");
            }
        } else if scanner.rest().starts_with("<![") {
            return bad("A conditional section is allowed only outside of the document.");
        } else {
            return bad("The document type contains something that is not a declaration.");
        }
        scanner.space();
        scanner.expect(">")
    }

    /// https://www.w3.org/TR/xml/#sec-entity-decl
    fn declare_entity(&mut self, within: bool) -> Outcome<()> {
        let scanner = self.scanner();
        scanner.need_space()?;
        let parameter = scanner.eat("%");
        if parameter { scanner.need_space()?; }
        let name = copy(scanner.name()?)?;
        unprefixed(&name)?;
        scanner.need_space()?;
        let external = scanner.external()?;
        let entity = if external.is_none() {
            Entity::Internal(replacement(scanner.quoted()?)?)
        } else if parameter && external.is_some_and(|(public, _)| has_names(&public)) {
            Entity::Names
        } else if scanner.space() && !parameter && scanner.eat("NDATA") {
            scanner.need_space()?;
            unprefixed(scanner.name()?)?;
            Entity::Unparsed
        } else {
            Entity::External
        };
        scanner.space();
        scanner.expect(">")?;
        let declarations = &mut self.declarations;
        if declarations.ignore { return Ok(()); }
        // The first declaration of a name counts.
        if parameter {
            declarations.parameter.entry(name).or_insert(entity);
        } else {
            declarations.general.entry(name).or_insert(General { entity, within });
        }
        Ok(())
    }

    /// https://www.w3.org/TR/xml/#attdecls
    fn declare_attributes(&mut self, within: bool) -> Outcome<()> {
        let scanner = self.scanner();
        scanner.need_space()?;
        let element = copy(scanner.name()?)?;
        split(&element)?;
        loop {
            let scanner = self.scanner();
            let spaced = scanner.space();
            if scanner.eat(">") { return Ok(()); }
            if !spaced { return if scanner.next().is_none() { bad(ENDED) } else { bad("White space is missing.") }; }
            let name = copy(scanner.name()?)?;
            split(&name)?;
            scanner.need_space()?;
            let tokens = if scanner.next() == Some(b'(') { scanner.choices(false)?; true } else {
                match scanner.name()? {
                    "CDATA" => false,
                    "ID" | "IDREF" | "IDREFS" | "ENTITY" | "ENTITIES" | "NMTOKEN" | "NMTOKENS" => true,
                    "NOTATION" => { scanner.need_space()?; scanner.choices(true)?; true }
                    other => return bad(format!("\"{other}\" is not a type of attributes.")),
                }
            };
            scanner.need_space()?;
            let default = if scanner.eat("#REQUIRED") || scanner.eat("#IMPLIED") { None } else {
                if scanner.eat("#FIXED") { scanner.need_space()?; }
                let length = scanner.quoted()?.len();
                Some((scanner.text.clone(), scanner.at - 1 - length..scanner.at - 1))
            };
            if self.declarations.ignore {
                if let Some((text, part)) = default { check(&text[part])?; }
                continue;
            }
            let default = default.map(|(text, part)| self.declarations.value(&text, part, tokens, within, self.charge)).transpose()?;
            (self.charge)(self.declarations.of(&element).len())?;
            if self.declarations.attribute(&element, &name).is_some() { continue; }
            push(self.declarations.attributes.entry(copy(&element)?).or_default(), Declared { name, tokens, default })?;
        }
    }
}
