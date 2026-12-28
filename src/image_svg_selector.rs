//! Selectors for style sheets inside SVG images. Names are case-sensitive.
//! https://www.w3.org/TR/selectors-4/
use super::*;
use crate::css::{facts, selector_names::Namespaces, syntax::{name_at, name_character, string_at}};

const MAX_NESTING: usize = 8;

/// Why a selector list cannot be used.
pub(super) enum Stop {
    /// Invalid or unknown syntax. CSS drops the complete rule.
    Invalid,
    /// Valid syntax that this renderer does not implement.
    Unsupported(&'static str),
}
type Parsed<T> = Result<T, Stop>;

#[derive(Clone, Copy, PartialEq)]
enum Combinator {
    Descendant,
    Child,
    Next,
    Later,
}

enum Simple {
    Type(String),
    /// The address of a namespace, which is empty for none.
    Within(String),
    Id(String),
    Class(String),
    Attribute { space: Space, name: String, test: u8, value: String, fold: bool },
    Root,
    Empty,
    Link,
    /// The ranges of `:lang()`.
    Language(Vec<String>),
    /// States that a static image never has, and generated content.
    Never,
    /// `of` is the list that chooses the siblings that count.
    Nth { step: i64, offset: i64, last: bool, of_type: bool, of: Option<Box<Counted>> },
    Any(Vec<Selector>),
    Not(Vec<Selector>),
}

/// The list behind `of` in `:nth-child()`. A selector is used for one file, so
/// the places of its elements are counted once.
struct Counted {
    list: Vec<Selector>,
    places: std::cell::OnceCell<Vec<i64>>,
}

impl Counted {
    /// The place of each element among its siblings that match the list, and 0
    /// for the others.
    fn places(&self, nodes: &[Node], places: &[Place], last: bool, work: &mut Work<'_>) -> ImageResult<&[i64]> {
        if let Some(found) = self.places.get() { return Ok(found); }
        let mut found = vec![0; nodes.len()];
        let mut count = |at: usize, place: &mut i64| -> ImageResult<()> {
            if nodes[at].name == "#text" { return Ok(()); }
            for selector in &self.list {
                if selector.matches(nodes, places, at, work)? {
                    *place += 1;
                    found[at] = *place;
                    break;
                }
            }
            Ok(())
        };
        count(0, &mut 0)?;
        for node in nodes {
            let mut place = 0;
            let mut children = node.children.iter();
            while let Some(&child) = if last { children.next_back() } else { children.next() } { count(child, &mut place)?; }
        }
        Ok(self.places.get_or_init(|| found))
    }
}

/// The namespace of an attribute in a selector.
#[derive(Clone)]
enum Space {
    None,
    Any,
    Of(String),
}

/// The part of a name before the local name and its sign, if it ends with them.
fn before<'a>(name: &'a str, sign: char, local: &str) -> Option<&'a str> {
    let rest = name.strip_suffix(local)?;
    // An escape can write the sign into a selector, but no local name has it.
    if local.contains(sign) { return None; }
    if rest.is_empty() { Some(rest) } else { rest.strip_suffix(sign) }
}

/// The name of an element of another namespace: its address and local name with
/// a sign between them that no name in a document can have.
pub(super) fn foreign(address: &str, local: &str) -> String { format!("{address}|{local}") }

/// Take the elements of other namespaces out of the tree. Only selectors see
/// them, because they count as siblings. The text around them is one again.
pub(super) fn drop_foreign(nodes: &mut [Node]) {
    for at in 0..nodes.len() {
        if !nodes[at].children.iter().any(|&child| nodes[child].name.contains('|')) { continue; }
        let mut children = std::mem::take(&mut nodes[at].children);
        children.retain(|&child| !nodes[child].name.contains('|'));
        children.dedup_by(|next, kept| {
            let joined = nodes[*next].name == "#text" && nodes[*kept].name == "#text";
            if joined {
                let text = std::mem::take(&mut nodes[*next].text);
                nodes[*kept].text.push_str(&text);
            }
            joined
        });
        nodes[at].children = children;
    }
}

/// The values of the attributes with this local name in the namespace.
fn attributes<'a>(nodes: &'a [Node], index: usize, space: &'a Space, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    nodes[index].attrs.iter().filter(move |(key, _)| {
        before(key, ':', name).is_some_and(|prefix| match space {
            Space::Any => true,
            Space::None => prefix.is_empty() && key != "xmlns",
            Space::Of(wanted) => address(nodes, index, prefix, key).is_some_and(|own| own == wanted),
        })
    }).map(|(_, value)| value.as_str())
}

/// The namespace of an attribute by the declarations around its element.
fn address<'a>(nodes: &'a [Node], index: usize, prefix: &str, key: &str) -> Option<&'a str> {
    match prefix {
        "" if key != "xmlns" => return None,
        "" | "xmlns" => return Some("http://www.w3.org/2000/xmlns/"),
        "xml" => return Some("http://www.w3.org/XML/1998/namespace"),
        _ => {}
    }
    let declared = std::iter::successors(Some(index), |&at| nodes[at].parent)
        .find_map(|at| nodes[at].attrs.iter().find(|(key, _)| key.strip_prefix("xmlns:") == Some(prefix)));
    // The reader gives all names of this namespace the same prefix.
    declared.map(|(_, value)| value.as_str()).or((prefix == "xlink").then_some(XLINK_NAMESPACE))
}

pub(super) struct Selector {
    /// Compounds from left to right with the combinator before each.
    compounds: Vec<(Combinator, Vec<Simple>)>,
    pub(super) specificity: [u32; 3],
}

/// A name that the subject of a selector must have.
pub(super) enum Key<'a> {
    Id(&'a str),
    Class(&'a str),
    Type(&'a str),
    Any,
}

/// The position of an element among its element siblings.
#[derive(Clone, Copy, Default)]
pub(super) struct Place {
    previous: Option<usize>,
    index: [i64; 2],
    index_of_type: [i64; 2],
}

pub(super) fn places(nodes: &[Node]) -> Vec<Place> {
    let mut out = vec![Place { index: [1; 2], index_of_type: [1; 2], ..Place::default() }; nodes.len()];
    for node in nodes {
        let elements: Vec<usize> = node.children.iter().copied().filter(|&at| nodes[at].name != "#text").collect();
        let mut previous = None;
        for last in [0, 1] {
            let mut types = HashMap::<&str, i64>::new();
            let mut position = 0;
            let mut visit = |at: usize| {
                position += 1;
                let of_type = types.entry(nodes[at].name.as_str()).or_default();
                *of_type += 1;
                out[at].index[last] = position;
                out[at].index_of_type[last] = *of_type;
            };
            if last == 0 {
                elements.iter().copied().for_each(&mut visit);
            } else {
                elements.iter().rev().copied().for_each(&mut visit);
            }
        }
        for at in elements {
            out[at].previous = previous.replace(at);
        }
    }
    out
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    names: &'a Namespaces,
    /// Whether the default namespace leaves a subject without a type alone, as
    /// in the arguments of `:is()`, `:not()` and `:where()`.
    free: bool,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }
    fn next(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.at += next.len_utf8();
        Some(next)
    }
    fn eat(&mut self, expected: char) -> bool {
        let found = self.peek() == Some(expected);
        if found {
            self.at += expected.len_utf8();
        }
        found
    }
    fn spaces(&mut self) -> bool {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
        self.at != start
    }
    fn ident(&mut self) -> Parsed<String> {
        let (name, end) = name_at(self.text, self.at).ok_or(Stop::Invalid)?;
        self.at = end;
        Ok(name.into_owned())
    }
    /// The rest of a string whose first quote was read.
    fn string(&mut self) -> Parsed<String> {
        let (text, end) = string_at(self.text, self.at - 1).ok_or(Stop::Invalid)?;
        self.at = end;
        Ok(text.into_owned())
    }
    /// The text of a functional argument whose opening parenthesis was read.
    fn argument(&mut self) -> Parsed<String> {
        let start = self.at;
        let mut depth = 0;
        loop {
            match self.next().ok_or(Stop::Invalid)? {
                '\\' => {
                    self.next();
                }
                '"' | '\'' => {
                    self.string()?;
                }
                '(' => depth += 1,
                ')' if depth == 0 => return Ok(self.text[start..self.at - 1].to_owned()),
                ')' => depth -= 1,
                _ => {}
            }
        }
    }

    fn attribute(&mut self) -> Parsed<Simple> {
        self.spaces();
        let (mut space, mut name) = (Space::None, String::new());
        if self.eat('*') {
            space = Space::Any;
        } else if self.peek() != Some('|') {
            name = self.ident()?;
        }
        let rest = &self.text[self.at..];
        if rest.starts_with('|') && !rest.starts_with("|=") {
            self.at += 1;
            if !name.is_empty() {
                space = Space::Of(self.names.prefix(&name).ok_or(Stop::Invalid)?.to_owned());
                if matches!(&space, Space::Of(address) if address.is_empty()) { space = Space::None; }
            }
            name = self.ident()?;
        } else if name.is_empty() {
            return Err(Stop::Invalid);
        }
        self.spaces();
        if self.eat(']') {
            return Ok(Simple::Attribute { space, name, test: b' ', value: String::new(), fold: false });
        }
        let test = match self.next().ok_or(Stop::Invalid)? {
            '=' => b'=',
            '|' if self.peek() != Some('=') => return Err(Stop::Invalid),
            c @ ('~' | '|' | '^' | '$' | '*') if self.eat('=') => c as u8,
            _ => return Err(Stop::Invalid),
        };
        self.spaces();
        let value = match self.peek() {
            Some('"' | '\'') => {
                self.at += 1;
                self.string()?
            }
            _ => self.ident()?,
        };
        self.spaces();
        let fold = self.peek() != Some(']') && match self.ident()?.as_str() {
            "i" | "I" => true,
            "s" | "S" => false,
            _ => return Err(Stop::Invalid),
        };
        self.spaces();
        if !self.eat(']') {
            return Err(Stop::Invalid);
        }
        Ok(Simple::Attribute { space, name, test, value, fold })
    }

    fn pseudo(&mut self, depth: usize, specificity: &mut [u32; 3]) -> Parsed<Simple> {
        let element = self.eat(':');
        let name = self.ident()?.to_ascii_lowercase();
        let argument = if self.eat('(') { Some(self.argument()?) } else { None };
        if element || matches!(name.as_str(), "before" | "after" | "first-line" | "first-letter") {
            let known = matches!(name.as_str(), "before" | "after" | "first-line" | "first-letter" | "selection" | "marker"
                | "placeholder" | "backdrop" | "cue" | "file-selector-button" | "target-text" | "highlight" | "part" | "slotted")
                || name.starts_with("-webkit-");
            specificity[2] += 1;
            return if known { Ok(Simple::Never) } else { Err(Stop::Invalid) };
        }
        let nth = |step, offset, last, of_type| Simple::Nth { step, offset, last, of_type, of: None };
        let Some(argument) = argument else {
            specificity[1] += 1;
            return Ok(match name.as_str() {
                "root" => Simple::Root,
                "empty" => Simple::Empty,
                "link" | "any-link" => Simple::Link,
                "first-child" => nth(0, 1, false, false),
                "last-child" => nth(0, 1, true, false),
                "first-of-type" => nth(0, 1, false, true),
                "last-of-type" => nth(0, 1, true, true),
                "only-child" | "only-of-type" => {
                    let of_type = name == "only-of-type";
                    let pair = [false, true].map(|last| (Combinator::Descendant, vec![nth(0, 1, last, of_type)]));
                    let [first, last] = pair.map(|compound| Selector { compounds: vec![compound], specificity: [0; 3] });
                    // Both conditions hold when neither negation does.
                    let not = |selector| Selector { compounds: vec![(Combinator::Descendant, vec![Simple::Not(vec![selector])])], specificity: [0; 3] };
                    Simple::Not(vec![not(first), not(last)])
                }
                "hover" | "active" | "focus" | "focus-visible" | "focus-within" | "visited" | "target" | "checked" | "unchecked"
                | "disabled" | "enabled" | "indeterminate" | "default" | "required" | "optional" | "valid" | "invalid"
                | "user-valid" | "user-invalid" | "-webkit-autofill" | "in-range" | "out-of-range" | "read-write" | "read-only" | "placeholder-shown" | "autofill" | "fullscreen"
                | "target-within" | "open" | "modal" | "playing" | "paused" => Simple::Never,
                _ => return Err(Stop::Invalid),
            });
        };
        if depth >= MAX_NESTING {
            return Err(Stop::Unsupported("SVG selector nesting limit reached."));
        }
        let last = name.starts_with("nth-last-");
        match name.as_str() {
            "lang" | "dir" => {
                specificity[1] += 1;
                let words = facts::words(&format!("{argument})"), &mut 0, name == "lang").map_err(|_| Stop::Invalid)?;
                Ok(match facts::direction(&words[0]) {
                    _ if name == "lang" => Simple::Language(words),
                    // A drawing has no direction of its own, which counts as left to right.
                    Some(false) => Simple::Not(Vec::new()),
                    _ => Simple::Never,
                })
            }
            "not" => {
                let list = parse_at(&argument, depth + 1, self.names)?;
                add_most_specific(specificity, &list);
                Ok(Simple::Not(list))
            }
            "is" | "where" | "matches" | "-webkit-any" => {
                // These lists drop their invalid members.
                let mut list = Vec::new();
                for part in split(&argument) {
                    match parse_at(part, depth + 1, self.names) {
                        Ok(selectors) => list.extend(selectors),
                        Err(Stop::Invalid) => {}
                        Err(stop) => return Err(stop),
                    }
                }
                if name != "where" {
                    add_most_specific(specificity, &list);
                }
                Ok(Simple::Any(list))
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                specificity[1] += 1;
                let of_type = name.ends_with("of-type");
                let (end, listed) = crate::css::formula_end(&argument, 0).unwrap_or((argument.len(), false));
                let (step, offset) = formula(argument[..end].to_ascii_lowercase().trim()).ok_or(Stop::Invalid)?;
                if !listed { return Ok(nth(step, offset, last, of_type)); }
                if of_type { return Err(Stop::Invalid); }
                let (_, behind) = name_at(&argument, end).ok_or(Stop::Invalid)?;
                let mut reader = Reader { text: &argument, at: behind, names: self.names, free: false };
                let list = reader.list(depth + 1)?;
                add_most_specific(specificity, &list);
                Ok(Simple::Nth { step, offset, last, of_type, of: Some(Box::new(Counted { list, places: std::cell::OnceCell::new() })) })
            }
            // Selectors 4 treats a selector without support as invalid.
            _ => Err(Stop::Invalid),
        }
    }

    fn compound(&mut self, depth: usize, specificity: &mut [u32; 3]) -> Parsed<Vec<Simple>> {
        let mut out = Vec::new();
        let start = self.at;
        let name = |reader: &mut Self| -> Parsed<Option<String>> {
            if reader.eat('*') { return Ok(None); }
            reader.ident().map(Some)
        };
        let begins = |c: char| matches!(c, '*' | '\\') || name_character(c);
        let mut local = if self.peek().is_some_and(begins) { Some(name(self)?) } else { None };
        // Nothing before a name stands for the default namespace.
        let mut space = self.names.unnamed().map(str::to_owned);
        let typed = local.is_some() || self.peek() == Some('|');
        if self.eat('|') {
            space = match local {
                None => Some(String::new()),
                Some(None) => None,
                Some(Some(prefix)) => Some(self.names.prefix(&prefix).ok_or(Stop::Invalid)?.to_owned()),
            };
            local = Some(name(self)?);
        }
        if let Some(Some(local)) = local {
            out.push(Simple::Type(local));
            specificity[2] += 1;
        }
        let whole = out.len();
        loop {
            match self.peek() {
                Some('#') => {
                    self.at += 1;
                    out.push(Simple::Id(self.ident()?));
                    specificity[0] += 1;
                }
                Some('.') => {
                    self.at += 1;
                    out.push(Simple::Class(self.ident()?));
                    specificity[1] += 1;
                }
                Some('[') => {
                    self.at += 1;
                    out.push(self.attribute()?);
                    specificity[1] += 1;
                }
                Some(':') => {
                    self.at += 1;
                    out.push(self.pseudo(depth, specificity)?);
                }
                _ => break,
            }
        }
        if self.at == start { return Err(Stop::Invalid); }
        if let Some(space) = space {
            let subject = matches!(self.text[self.at..].trim_start().chars().next(), None | Some(','));
            if typed || !(self.free && subject) { out.insert(whole, Simple::Within(space)); }
        }
        Ok(out)
    }

    fn list(&mut self, depth: usize) -> Parsed<Vec<Selector>> {
        let mut out = Vec::new();
        loop {
            out.push(self.selector(depth)?);
            if !self.eat(',') { return Ok(out); }
        }
    }

    fn selector(&mut self, depth: usize) -> Parsed<Selector> {
        let mut specificity = [0; 3];
        self.spaces();
        let mut compounds = vec![(Combinator::Descendant, self.compound(depth, &mut specificity)?)];
        loop {
            let spaced = self.spaces();
            let combinator = match self.peek() {
                None | Some(',') => return Ok(Selector { compounds, specificity }),
                Some('>') => Combinator::Child,
                Some('+') => Combinator::Next,
                Some('~') => Combinator::Later,
                _ if spaced => Combinator::Descendant,
                _ => return Err(Stop::Invalid),
            };
            if combinator != Combinator::Descendant {
                self.at += 1;
                self.spaces();
            }
            compounds.push((combinator, self.compound(depth, &mut specificity)?));
        }
    }
}

fn add_most_specific(specificity: &mut [u32; 3], list: &[Selector]) {
    if let Some(most) = list.iter().map(|selector| selector.specificity).max() {
        for (total, part) in specificity.iter_mut().zip(most) {
            *total += part;
        }
    }
}

/// Split a list at its top-level commas.
fn split(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut depth, mut quote, mut escaped) = (0, 0usize, None, false);
    for (at, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if quote.is_some() => {
                if quote == Some(c) {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(c),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// The step and offset of an+b notation in lowercase.
fn formula(text: &str) -> Option<(i64, i64)> {
    let number = |text: &str| {
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        (!digits.is_empty() && digits.len() < 10 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse::<i64>().ok())?
    };
    match text {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((step, offset)) = text.split_once('n') else {
        return Some((0, number(text)?));
    };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        step => number(step)?,
    };
    let offset = offset.trim();
    if offset.is_empty() {
        return Some((step, 0));
    }
    let sign = offset.chars().next().filter(|c| matches!(c, '+' | '-'))?;
    let digits = offset[1..].trim_start();
    Some((step, number(&format!("{sign}{digits}"))?))
}

pub(super) fn parse(text: &str, names: &Namespaces) -> Parsed<Vec<Selector>> {
    parse_at(text, 0, names)
}

fn parse_at(text: &str, depth: usize, names: &Namespaces) -> Parsed<Vec<Selector>> {
    Reader { text, at: 0, names, free: depth != 0 }.list(depth)
}

impl Selector {
    pub(super) fn key(&self) -> Key<'_> {
        let subject = self.compounds.last().map_or(&[][..], |(_, simple)| simple.as_slice());
        let mut key = Key::Any;
        for simple in subject {
            match simple {
                Simple::Id(name) => return Key::Id(name),
                Simple::Class(name) => key = Key::Class(name),
                Simple::Type(name) if matches!(key, Key::Any) => key = Key::Type(name),
                _ => {}
            }
        }
        key
    }

    pub(super) fn matches(&self, nodes: &[Node], places: &[Place], index: usize, work: &mut Work<'_>) -> ImageResult<bool> {
        self.matches_at(self.compounds.len() - 1, nodes, places, index, work)
    }

    /// Whether one compound matches an element.
    fn fits(&self, at: usize, nodes: &[Node], places: &[Place], index: usize, work: &mut Work<'_>) -> ImageResult<bool> {
        let compound = &self.compounds[at].1;
        work.tick(compound.len() + 1)?;
        for simple in compound {
            if !simple.matches(nodes, places, index, work)? { return Ok(false); }
        }
        Ok(true)
    }

    /// Goes from the subject to the left. A compound that fails sends the search
    /// back to an earlier sibling and then to a higher ancestor of the last step
    /// that has a choice.
    fn matches_at(&self, mut at: usize, nodes: &[Node], places: &[Place], mut index: usize, work: &mut Work<'_>) -> ImageResult<bool> {
        let (mut ancestors, mut siblings) = (None, None);
        loop {
            let mut next = None;
            if self.fits(at, nodes, places, index, work)? {
                if at == 0 { return Ok(true); }
                let combinator = self.compounds[at].0;
                at -= 1;
                next = match combinator {
                    Combinator::Descendant | Combinator::Child => nodes[index].parent,
                    Combinator::Next | Combinator::Later => places[index].previous,
                };
                match (combinator, next) {
                    (Combinator::Descendant | Combinator::Child, None) => return Ok(false),
                    (Combinator::Descendant, Some(found)) => (ancestors, siblings) = (Some((at, found)), None),
                    (Combinator::Later, Some(found)) => siblings = Some((at, found)),
                    _ => {}
                }
            }
            if next.is_none() {
                if let Some((from, last)) = siblings {
                    next = places[last].previous;
                    siblings = next.map(|found| (from, found));
                    at = from;
                }
            }
            if next.is_none() {
                let Some((from, last)) = ancestors else { return Ok(false) };
                next = nodes[last].parent;
                ancestors = next.map(|found| (from, found));
                at = from;
            }
            let Some(found) = next else { return Ok(false) };
            index = found;
        }
    }
}

impl Simple {
    fn matches(&self, nodes: &[Node], places: &[Place], index: usize, work: &mut Work<'_>) -> ImageResult<bool> {
        let node = &nodes[index];
        Ok(match self {
            Self::Type(name) => before(&node.name, '|', name).is_some(),
            Self::Within(space) => node.name.rsplit_once('|').map_or(SVG_NAMESPACE, |(address, _)| address) == space,
            Self::Id(name) => node.attr("id") == Some(name),
            Self::Class(name) => {
                let classes = node.attr("class").unwrap_or("");
                work.tick(classes.len() / 16)?;
                classes.split_ascii_whitespace().any(|class| class == name)
            }
            Self::Attribute { space, name, test, value, fold } => {
                work.tick(node.attrs.len() / 4)?;
                for actual in attributes(nodes, index, space, name) {
                    work.tick(actual.len() / 16)?;
                    let equal = |a: &str, b: &str| if *fold { a.eq_ignore_ascii_case(b) } else { a == b };
                    let (text, wanted) = if *fold { (actual.to_ascii_lowercase(), value.to_ascii_lowercase()) } else { (actual.to_owned(), value.clone()) };
                    let found = match test {
                        b' ' => true,
                        b'=' => equal(actual, value),
                        b'~' => actual.split_ascii_whitespace().any(|word| equal(word, value)),
                        b'|' => text.strip_prefix(&wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
                        _ if wanted.is_empty() => false,
                        b'^' => text.starts_with(&wanted),
                        b'$' => text.ends_with(&wanted),
                        _ => text.contains(&wanted),
                    };
                    if found { return Ok(true); }
                }
                false
            }
            Self::Root => index == 0,
            Self::Empty => {
                // White space that only sets out the source does not count.
                let blank = |text: &str| text.bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\n'));
                work.tick(node.text.len() / 64 + node.children.len())?;
                blank(&node.text) && node.children.iter().all(|&child| nodes[child].name == "#text" && blank(&nodes[child].text))
            }
            Self::Link => node.name == "a" && (node.attr("href").is_some() || node.attr("xlink:href").is_some()),
            Self::Language(ranges) => {
                let (mut at, mut depth) = (Some(index), 0);
                let own = loop {
                    let Some(here) = at else { break "" };
                    depth += 1;
                    if let Some(own) = nodes[here].attr("xml:lang").or_else(|| nodes[here].attr("lang")) { break own; }
                    at = nodes[here].parent;
                };
                work.tick(depth + ranges.len())?;
                ranges.iter().any(|range| facts::in_range(range, own))
            }
            Self::Never => false,
            Self::Nth { step, offset, last, of_type, of } => {
                let place = &places[index];
                let mut position = if *of_type { place.index_of_type } else { place.index }[usize::from(*last)];
                if let Some(list) = of {
                    position = list.places(nodes, places, *last, work)?[index];
                    if position == 0 { return Ok(false); }
                }
                let distance = position - offset;
                if *step == 0 { distance == 0 } else { distance % step == 0 && distance / step >= 0 }
            }
            Self::Any(list) | Self::Not(list) => {
                let mut found = false;
                for selector in list {
                    if selector.matches(nodes, places, index, work)? {
                        found = true;
                        break;
                    }
                }
                found != matches!(self, Self::Not(_))
            }
        })
    }
}
