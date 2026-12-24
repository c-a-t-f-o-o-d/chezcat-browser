//! Resumable HTML tokenizer for document and fragment tree builders.
//! https://html.spec.whatwg.org/multipage/parsing.html#tokenization
//!
//! The state machine reads the original decoded text. Newlines are normalized
//! as they are consumed, so offsets always name source positions. A caller may
//! end the input at any character. The tokenizer then reports how much it has
//! consumed and continues when the remaining text is presented again.
use super::{doctype, named_references, svg_namespace, Tag, RAW_TEXT_CHECK_BYTES};
use std::borrow::Cow;
use std::collections::HashSet;

#[path = "html_tokenizer_states.rs"]
mod states;

const CHECK_BYTES: usize = 4096;
/// Attribute lists up to this length find duplicates without a second table.
const INDEXED_ATTRIBUTES: usize = 16;
type Cancel<'a> = Option<&'a dyn Fn() -> Result<(), String>>;

pub(super) fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Text states share one end tag path, so the RCDATA, RAWTEXT, script data and
/// script data escaped versions of it differ only in their return state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Data, Rcdata, Rawtext, Script, Plaintext,
    TagOpen, EndTagOpen, TagName,
    RcdataLess, RawtextLess, ScriptLess, TextEndOpen, TextEndName,
    ScriptEscapeStart, ScriptEscapeStartDash,
    ScriptEscaped, ScriptEscapedDash, ScriptEscapedDashDash, ScriptEscapedLess,
    ScriptDoubleStart, ScriptDouble, ScriptDoubleDash, ScriptDoubleDashDash,
    ScriptDoubleLess, ScriptDoubleEnd,
    BeforeAttributeName, AttributeName, AfterAttributeName, BeforeAttributeValue,
    AttributeQuoted(u8), AttributeUnquoted, AfterAttributeQuoted, SelfClosing,
    BogusComment, MarkupDeclaration,
    CommentStart, CommentStartDash, Comment, CommentLess, CommentLessBang,
    CommentLessBangDash, CommentLessBangDashDash, CommentEndDash, CommentEnd, CommentEndBang,
    Doctype, BeforeDoctypeName, DoctypeName, AfterDoctypeName,
    AfterPublicKeyword, BeforePublicId, PublicId(u8), AfterPublicId, BetweenIds,
    AfterSystemKeyword, BeforeSystemId, SystemId(u8), AfterSystemId, BogusDoctype,
    Cdata, CdataBracket, CdataEnd,
    InstructionOpen, InstructionTarget, AfterInstructionTarget, InstructionData, InstructionQuestion,
    Reference, NamedReference, AmbiguousAmpersand,
    NumericReference, HexStart, Hex, Decimal,
}

/// One coded parse error at a byte offset of the original text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) struct ParseError {
    pub(super) code: &'static str,
    pub(super) offset: usize,
}

pub(super) enum Token<'a> {
    Characters(Cow<'a, str>),
    Tag(Tag),
    Comment(Cow<'a, str>),
    Doctype(doctype::Token),
    Instruction { target: String, data: String },
    /// Everything before this many bytes is consumed. The caller presents the
    /// rest again, followed by more text or the end of the stream.
    Suspended(usize),
    End,
}

/// Data collected for the current token. It stays borrowed while it matches
/// one part of the input and is copied when a character has to differ.
#[derive(Default)]
struct Run { owned: String, start: usize, end: usize }

impl Run {
    fn is_empty(&self) -> bool { self.owned.is_empty() && self.start == self.end }

    fn clear(&mut self) {
        // Reuse small storage, but do not hold a large token for the whole parse.
        if self.owned.capacity() > RAW_TEXT_CHECK_BYTES { self.owned = String::new(); } else { self.owned.clear(); }
        (self.start, self.end) = (0, 0);
    }

    fn own(&mut self, input: &str) -> Result<(), String> {
        if self.start != self.end {
            let text = &input[self.start..self.end];
            reserve(&mut self.owned, text.len())?;
            self.owned.push_str(text);
            (self.start, self.end) = (0, 0);
        }
        Ok(())
    }

    fn source(&mut self, input: &str, start: usize, end: usize) -> Result<(), String> {
        if start == end { return Ok(()); }
        if self.start != self.end && self.end == start { self.end = end; return Ok(()); }
        if self.is_empty() { (self.start, self.end) = (start, end); return Ok(()); }
        self.own(input)?;
        reserve(&mut self.owned, end - start)?;
        self.owned.push_str(&input[start..end]);
        Ok(())
    }

    /// Add characters that were read earlier. `position` follows the last one.
    fn text(&mut self, input: &str, position: usize, text: &str) -> Result<(), String> {
        let bytes = input.as_bytes();
        if self.start != self.end && bytes[self.end..].starts_with(text.as_bytes()) {
            self.end += text.len();
            return Ok(());
        }
        if self.is_empty() && bytes[..position].ends_with(text.as_bytes()) {
            (self.start, self.end) = (position - text.len(), position);
            return Ok(());
        }
        self.own(input)?;
        reserve(&mut self.owned, text.len())?;
        self.owned.push_str(text);
        Ok(())
    }

    fn view<'a>(&'a self, input: &'a str) -> &'a str {
        if self.start != self.end { &input[self.start..self.end] } else { &self.owned }
    }

    fn take<'a>(&mut self, input: &'a str) -> Result<Cow<'a, str>, String> {
        let value = if self.start != self.end { Cow::Borrowed(&input[self.start..self.end]) }
            else { Cow::Owned(copy(&self.owned)?) };
        self.clear();
        Ok(value)
    }

    fn string(&mut self, input: &str) -> Result<String, String> {
        let value = copy(self.view(input))?;
        self.clear();
        Ok(value)
    }
}

fn reserve(text: &mut String, more: usize) -> Result<(), String> {
    text.try_reserve(more).map_err(|_| "Cannot reserve HTML token text.".into())
}

pub(super) fn copy(text: &str) -> Result<String, String> {
    let mut value = String::new();
    value.try_reserve_exact(text.len()).map_err(|_| "Cannot reserve HTML token text.")?;
    value.push_str(text);
    Ok(value)
}

/// Own a token's text without extra capacity.
pub(super) fn owned(text: Cow<'_, str>) -> Result<String, String> {
    match text { Cow::Owned(text) => Ok(text), Cow::Borrowed(text) => copy(text) }
}

#[derive(Default)]
struct PendingTag {
    name: String,
    closing: bool,
    self_closing: bool,
    clean: bool,
    duplicates: bool,
    attrs: Vec<(String, String)>,
    seen: HashSet<String>,
    /// A named attribute whose value is still being read, and whether an
    /// earlier attribute already has that name.
    attribute: Option<(String, bool)>,
}

pub(super) struct Tokenizer {
    state: State,
    /// The text state that an unmatched end tag returns to.
    text: State,
    /// The state that a character reference returns to.
    after: State,
    position: usize,
    /// Bytes consumed from input that is no longer presented.
    base: usize,
    skip_line_feed: bool,
    next_check: usize,
    run: Run,
    /// Whether `run` belongs to a token other than character data.
    in_token: bool,
    /// Consumed characters that may turn out to be literal text.
    held: String,
    number: u32,
    tag: PendingTag,
    doctype: doctype::Token,
    target: String,
    last_start: String,
    entered_cdata: bool,
    errors: Option<Vec<ParseError>>,
    /// Input before this position has been checked for invalid characters.
    inspected: usize,
}

impl Tokenizer {
    pub(super) fn new() -> Self {
        Self { state: State::Data, text: State::Rawtext, after: State::Data, position: 0, base: 0,
            skip_line_feed: false, next_check: CHECK_BYTES, run: Run::default(), in_token: false,
            held: String::new(), number: 0, tag: PendingTag::default(), doctype: doctype::Token::default(),
            target: String::new(), last_start: String::new(), entered_cdata: false, errors: None, inspected: 0 }
    }

    /// Start in the state that a tree builder or fragment context selects.
    pub(super) fn set_state(&mut self, state: State) { self.state = state; }

    /// Record every parse error from here on.
    #[cfg(test)]
    pub(super) fn record_errors(&mut self) { self.errors = Some(Vec::new()); }
    #[cfg(test)]
    pub(super) fn errors(&self) -> &[ParseError] { self.errors.as_deref().unwrap_or(&[]) }
    #[cfg(test)]
    pub(super) fn set_last_start_tag(&mut self, name: &str) { self.last_start = name.to_owned(); }

    /// The name of a tag that the end of input left unfinished.
    pub(super) fn unfinished_tag(&self) -> Option<&str> {
        (self.in_token && !self.tag.name.is_empty()).then_some(self.tag.name.as_str())
    }

    /// Whether a CDATA section was opened since the last call.
    pub(super) fn take_cdata(&mut self) -> bool { std::mem::take(&mut self.entered_cdata) }

    /// Read one token. `last` tells whether the input ends the stream and
    /// `foreign` whether the adjusted current node is outside HTML.
    pub(super) fn next<'a>(&mut self, input: &'a str, last: bool, foreign: bool, check: Cancel<'_>)
        -> Result<Token<'a>, String>
    {
        let bytes = input.as_bytes();
        loop {
            if self.position >= self.next_check { self.poll(check)?; }
            if self.skip_line_feed && self.position < bytes.len() {
                self.skip_line_feed = false;
                if bytes[self.position] == b'\n' { self.position += 1; continue; }
            }
            let current = match bytes.get(self.position) {
                Some(b'\r') => Some(b'\n'),
                Some(&byte) => Some(byte),
                None if last => None,
                None => return self.suspend(input),
            };
            if self.errors.is_some() && current.is_some() && self.position >= self.inspected {
                let end = input.ceil_char_boundary(self.position + 1);
                self.inspect(input, end)?;
            }
            if let Some(token) = self.step(input, current, last, foreign, check)? { return Ok(token); }
        }
    }

    fn poll(&mut self, check: Cancel<'_>) -> Result<(), String> {
        self.next_check = self.position.saturating_add(CHECK_BYTES);
        check.map_or(Ok(()), |check| check())
    }

    /// Stop at a boundary that is not the end of the stream. Finished text is
    /// delivered first, because it no longer depends on later input.
    fn suspend<'a>(&mut self, input: &'a str) -> Result<Token<'a>, String> {
        if !self.in_token && !self.run.is_empty() { return Ok(Token::Characters(self.run.take(input)?)); }
        self.run.own(input)?;
        let consumed = self.position;
        self.base += consumed;
        self.inspected = self.inspected.saturating_sub(consumed);
        self.next_check = self.next_check.saturating_sub(consumed);
        self.position = 0;
        Ok(Token::Suspended(consumed))
    }

    fn error(&mut self, code: &'static str) -> Result<(), String> {
        let offset = self.base + self.position;
        let Some(errors) = &mut self.errors else { return Ok(()) };
        errors.try_reserve(1).map_err(|_| "Cannot reserve an HTML parse error.")?;
        errors.push(ParseError { code, offset });
        Ok(())
    }

    /// An error that also makes a tag unsuitable for strict consumers.
    fn tag_error(&mut self, code: &'static str) -> Result<(), String> {
        self.tag.clean = false;
        self.error(code)
    }

    /// Report input characters that HTML allows but calls errors.
    fn inspect(&mut self, input: &str, end: usize) -> Result<(), String> {
        let start = self.inspected.min(end);
        self.inspected = end;
        let Some(errors) = &mut self.errors else { return Ok(()) };
        for (index, ch) in input[start..end].char_indices() {
            let code = if noncharacter(u32::from(ch)) { "noncharacter-in-input-stream" }
                else if ch.is_control() && !matches!(ch, '\0' | '\t' | '\n' | '\x0c' | '\r') { "control-character-in-input-stream" }
                else { continue };
            errors.try_reserve(1).map_err(|_| "Cannot reserve an HTML parse error.")?;
            errors.push(ParseError { code, offset: self.base + start + index });
        }
        Ok(())
    }

    /// Consume the current character.
    fn bump(&mut self, bytes: &[u8]) {
        self.skip_line_feed = bytes[self.position] == b'\r';
        self.position += 1;
    }

    /// Consume the current ASCII character and add it to the run.
    fn append(&mut self, input: &str) -> Result<(), String> {
        let start = self.position;
        self.bump(input.as_bytes());
        if self.skip_line_feed { self.run.text(input, start, "\n") } else { self.run.source(input, start, self.position) }
    }

    /// Add characters up to the next one that the state handles by itself.
    /// NULL and carriage return always stop because their data may differ.
    /// Each block is kept before a cancellation check, so a cancelled read can
    /// continue without losing or repeating characters.
    fn collect(&mut self, input: &str, check: Cancel<'_>, stop: impl Fn(u8) -> bool) -> Result<(), String> {
        let bytes = input.as_bytes();
        if bytes[self.position] == b'\r' { return self.append(input); }
        while self.position < bytes.len() {
            let start = self.position;
            // A block may end inside a character. Its other bytes follow at once.
            let limit = input.ceil_char_boundary(start.saturating_add(CHECK_BYTES));
            let found = bytes[start..limit].iter().position(|&byte| matches!(byte, 0 | b'\r') || stop(byte));
            let end = found.map_or(limit, |found| start + found);
            if self.errors.is_some() && end > self.inspected { self.inspect(input, end)?; }
            self.run.source(input, start, end)?;
            self.position = end;
            if found.is_some() { break; }
            self.poll(check)?;
        }
        Ok(())
    }

    /// Consume a literal NULL and add its replacement.
    fn replace_null(&mut self, input: &str) -> Result<(), String> {
        self.error("unexpected-null-character")?;
        self.position += 1;
        self.run.text(input, self.position, "\u{fffd}")
    }

    /// Deliver character data that precedes a new token.
    fn flush<'a>(&mut self, input: &'a str) -> Result<Option<Token<'a>>, String> {
        if self.run.is_empty() { return Ok(None); }
        Ok(Some(Token::Characters(self.run.take(input)?)))
    }

    fn end<'a>(&mut self, input: &'a str) -> Result<Option<Token<'a>>, String> {
        Ok(Some(self.flush(input)?.unwrap_or(Token::End)))
    }

    fn open_tag(&mut self, closing: bool) {
        self.in_token = true;
        self.tag = PendingTag { closing, clean: true, ..PendingTag::default() };
    }

    fn name_tag(&mut self, input: &str) -> Result<(), String> {
        self.tag.clean &= !self.run.view(input).contains('\x0b');
        self.tag.name = self.run.string(input)?;
        self.tag.name.make_ascii_lowercase();
        Ok(())
    }

    fn name_attribute(&mut self, input: &str) -> Result<(), String> {
        self.tag.clean &= !self.run.view(input).contains('\x0b');
        let mut name = self.run.string(input)?;
        name.make_ascii_lowercase();
        let duplicate = if self.tag.attrs.len() < INDEXED_ATTRIBUTES {
            self.tag.attrs.iter().any(|(other, _)| *other == name)
        } else {
            if self.tag.seen.is_empty() {
                self.tag.seen.try_reserve(self.tag.attrs.len()).map_err(|_| "Cannot reserve HTML attribute names.")?;
                for (other, _) in &self.tag.attrs { self.tag.seen.insert(copy(other)?); }
            }
            self.tag.seen.contains(&name)
        };
        if duplicate {
            self.tag.duplicates = true;
            self.error("duplicate-attribute")?;
        }
        self.tag.attribute = Some((name, duplicate));
        Ok(())
    }

    /// Finish the attribute whose value is in the run.
    fn commit_attribute(&mut self, input: &str) -> Result<(), String> {
        let Some((name, duplicate)) = self.tag.attribute.take() else { return Ok(()) };
        self.tag.clean &= !self.run.view(input).contains('\x0b');
        if duplicate { self.run.clear(); return Ok(()); }
        let value = self.run.string(input)?;
        self.tag.attrs.try_reserve(1).map_err(|_| "Cannot reserve HTML token attributes.")?;
        if !self.tag.seen.is_empty() {
            self.tag.seen.try_reserve(1).map_err(|_| "Cannot reserve HTML attribute names.")?;
            self.tag.seen.insert(copy(&name)?);
        }
        self.tag.attrs.push((name, value));
        Ok(())
    }

    /// Emit the current tag at its closing '>'.
    fn emit_tag<'a>(&mut self, input: &'a str) -> Result<Option<Token<'a>>, String> {
        self.commit_attribute(input)?;
        if self.tag.closing {
            if !self.tag.attrs.is_empty() { self.error("end-tag-with-attributes")?; }
            if self.tag.self_closing { self.error("end-tag-with-trailing-solidus")?; }
        } else {
            self.last_start.clear();
            reserve(&mut self.last_start, self.tag.name.len())?;
            self.last_start.push_str(&self.tag.name);
        }
        let cached = |name: &str| self.tag.attrs.iter().find(|(key, _)| key == name).map(|(_, value)| copy(value)).transpose();
        let (id, href) = (cached("id")?, cached("href")?);
        self.position += 1;
        self.state = State::Data;
        self.in_token = false;
        let tag = std::mem::take(&mut self.tag);
        Ok(Some(Token::Tag(Tag { name: tag.name, id, href, attrs: tag.attrs, closing: tag.closing,
            self_closing: tag.self_closing, clean_syntax: tag.clean && !tag.duplicates,
            duplicate_attributes: tag.duplicates })))
    }

    fn emit_comment<'a>(&mut self, input: &'a str) -> Result<Option<Token<'a>>, String> {
        self.state = State::Data;
        self.in_token = false;
        Ok(Some(Token::Comment(self.run.take(input)?)))
    }

    fn emit_doctype(&mut self) -> Result<Option<Token<'static>>, String> {
        self.state = State::Data;
        self.in_token = false;
        Ok(Some(Token::Doctype(std::mem::take(&mut self.doctype))))
    }

    /// Drop a token that the end of input left incomplete. The pending tag name
    /// stays available to a consumer that refuses unfinished markup.
    fn abandon(&mut self) -> Option<Token<'static>> {
        self.run.clear();
        Some(Token::End)
    }
}

pub(super) fn noncharacter(code: u32) -> bool { matches!(code, 0xfdd0..=0xfdef) || code & 0xfffe == 0xfffe }

/// Whether later input could still complete one of these ASCII words.
fn incomplete(rest: &[u8], last: bool, words: &[&[u8]]) -> bool {
    !last && words.iter().any(|word| rest.len() < word.len() && word[..rest.len()].eq_ignore_ascii_case(rest))
}

fn starts(rest: &[u8], word: &[u8]) -> bool {
    rest.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word))
}

/// Elements whose syntax the tree builder admits only without recovery.
pub(super) fn strict(name: &str, checked: bool) -> bool {
    svg_namespace::shape_element(name) || !checked && name == "title" || checked && matches!(name, "table" | "textarea")
}

#[cfg(test)]
#[path = "html_tokenizer_tests.rs"]
pub(super) mod tests;
