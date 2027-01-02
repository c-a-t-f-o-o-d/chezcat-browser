//! Where the tokens, blocks, declarations and rules of a style sheet end.
//!
//! Everything that cuts CSS text into parts asks this file, so that a mistake
//! costs the declaration or rule that holds it and nothing behind it.
//! https://www.w3.org/TR/css-syntax-3/
use std::borrow::Cow;

/// White space, also in text whose line breaks are not made uniform yet.
pub(crate) fn space(byte: u8) -> bool { matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c) }
fn line_break(byte: u8) -> bool { matches!(byte, b'\n' | b'\r' | 0x0c) }
pub(crate) fn trim(text: &str) -> &str { text.trim_matches(|c: char| c.is_ascii() && space(c as u8)) }
/// A character of a name. White space, arrows, private characters and signs
/// for the direction of text are none.
/// https://www.w3.org/TR/css-syntax-3/#non-ascii-ident-code-point
pub(crate) fn name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '\u{b7}' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{37d}'
        | '\u{37f}'..='\u{1fff}' | '\u{200c}' | '\u{200d}' | '\u{203f}' | '\u{2040}' | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}'
        | '\u{3001}'..='\u{d7ff}' | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}' | '\u{10000}'..)
}
/// The bytes of the character of a name here, or 0 if there is none.
#[inline]
fn name_width(text: &str, at: usize) -> usize {
    match text.as_bytes().get(at) {
        Some(byte) if byte.is_ascii() => usize::from(byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        Some(_) => wide_name_width(text, at),
        None => 0,
    }
}
/// The same for characters of more than one byte.
#[inline(never)]
fn wide_name_width(text: &str, at: usize) -> usize {
    if !text.is_char_boundary(at) { return 0; }
    text[at..].chars().next().filter(|&character| name_character(character)).map_or(0, char::len_utf8)
}

/// One kind of line break and no null characters, as the standard wants the
/// text before anything reads it.
pub(crate) fn prepared(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.bytes().any(|byte| matches!(byte, b'\r' | 0x0c | 0)) { return text; }
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        out.push(match character {
            '\r' => { characters.next_if_eq(&'\n'); '\n' }
            '\u{c}' => '\n',
            '\0' => '\u{fffd}',
            other => other,
        });
    }
    Cow::Owned(out)
}

/// Whether a backslash stands for a character here.
fn escape(bytes: &[u8], at: usize) -> bool {
    bytes[at] == b'\\' && !bytes.get(at + 1).is_some_and(|&next| line_break(next))
}
/// The character of an escape and the place behind it.
fn escaped(text: &str, at: usize) -> (char, usize) {
    let bytes = text.as_bytes();
    let digits = bytes[at + 1..].iter().take(6).take_while(|byte| byte.is_ascii_hexdigit()).count();
    if digits == 0 {
        return text[at + 1..].chars().next().map_or(('\u{fffd}', at + 1), |character| (character, at + 1 + character.len_utf8()));
    }
    let end = at + 1 + digits;
    let code = u32::from_str_radix(&text[at + 1..end], 16).unwrap_or(0);
    let end = match bytes.get(end) {
        Some(b'\r') if bytes.get(end + 1) == Some(&b'\n') => end + 2,
        Some(&byte) if space(byte) => end + 1,
        _ => end,
    };
    (char::from_u32(code).filter(|&character| character != '\0').unwrap_or('\u{fffd}'), end)
}

/// The end of the name bytes and escapes from here.
fn name_end(text: &str, mut at: usize) -> usize {
    let bytes = text.as_bytes();
    loop {
        while bytes.get(at).is_some_and(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) { at += 1; }
        match bytes.get(at) {
            Some(b'\\') if escape(bytes, at) => at = escaped(text, at).1,
            Some(byte) if !byte.is_ascii() => match wide_name_width(text, at) { 0 => return at, width => at += width },
            _ => return at,
        }
    }
}
/// The end of the word that begins here. Without one, the same place.
fn word_end(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let begins = |at: usize| at < bytes.len() && (escape(bytes, at) || bytes[at] != b'-' && !bytes[at].is_ascii_digit() && name_width(text, at) != 0);
    let word = begins(at) || bytes.get(at) == Some(&b'-') && (bytes.get(at + 1) == Some(&b'-') || begins(at + 1));
    if word { name_end(text, at) } else { at }
}
/// The name that begins here, with the characters that its escapes stand for,
/// and the place behind it.
pub(crate) fn name_at(text: &str, at: usize) -> Option<(Cow<'_, str>, usize)> {
    let end = word_end(text, at);
    let source = &text[at..end];
    (end != at).then(|| (if source.contains('\\') { name(source).into() } else { source.into() }, end))
}
/// The content of the string that begins here, and the place behind it. There
/// is none if a line break or the end of the text cuts it off.
pub(crate) fn string_at(text: &str, at: usize) -> Option<(Cow<'_, str>, usize)> {
    let bytes = text.as_bytes();
    let (kind, end) = string_end(bytes, at);
    if kind == Kind::Broken || end < at + 2 || bytes[end - 1] != bytes[at] { return None; }
    let content = &text[at + 1..end - 1];
    if !content.contains('\\') { return Some((content.into(), end)); }
    if content.bytes().rev().take_while(|&byte| byte == b'\\').count() % 2 == 1 { return None; }
    let (mut out, mut at) = (String::with_capacity(content.len()), 0);
    while let Some(character) = content[at..].chars().next() {
        if character != '\\' { out.push(character); at += character.len_utf8(); }
        else if escape(content.as_bytes(), at) {
            let (character, end) = escaped(content, at);
            out.push(character);
            at = end;
        } else { at += if content[at + 1..].starts_with("\r\n") { 3 } else { 2 }; }
    }
    Some((out.into(), end))
}
/// A text that a script gives as a whole, as the reader of a file sees it.
pub(crate) fn given(text: &str) -> Cow<'_, str> {
    match prepared(text.into()) {
        Cow::Borrowed(text) => closed(text),
        Cow::Owned(text) => closed(&text).into_owned().into(),
    }
}
/// A name with the characters that its escapes stand for.
pub(crate) fn name(text: &str) -> String {
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while at < text.len() {
        if escape(text.as_bytes(), at) {
            let (character, end) = escaped(text, at);
            out.push(character);
            at = end;
        } else {
            let character = text[at..].chars().next().unwrap_or('\u{fffd}');
            out.push(character);
            at += character.len_utf8();
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Comment,
    /// A string or an address that ends as it should, or with the text.
    Whole,
    /// A string with a line break in it, or an address that cannot be one.
    Broken,
    Escape,
}

/// The end of the comment that begins here.
pub(crate) fn comment_end(bytes: &[u8], at: usize) -> Option<usize> {
    if !bytes.get(at..)?.starts_with(b"/*") { return None; }
    Some(bytes[at + 2..].windows(2).position(|two| two == b"*/").map_or(bytes.len(), |end| at + end + 4))
}
/// Skip white space and comments.
fn gap_end(bytes: &[u8], mut at: usize) -> usize {
    loop {
        while bytes.get(at).is_some_and(|&byte| space(byte)) { at += 1; }
        match comment_end(bytes, at) { Some(end) => at = end, None => return at }
    }
}

/// The end of a string. A line break ends it too, and stands behind it.
fn string_end(bytes: &[u8], start: usize) -> (Kind, usize) {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += if bytes[at + 1..].starts_with(b"\r\n") { 3 } else { 2 },
            byte if line_break(byte) => return (Kind::Broken, at),
            byte => { at += 1; if byte == bytes[start] { return (Kind::Whole, at); } }
        }
    }
    (Kind::Whole, bytes.len())
}

/// Whether the bracket here belongs to an address without quotes.
pub(crate) fn address(text: &str, open: usize) -> bool {
    let bytes = text.as_bytes();
    let first = bytes[open + 1..].iter().find(|&&byte| !space(byte));
    if matches!(first, Some(b'"' | b'\'')) { return false; }
    let boundary = |start: usize| text[..start].chars().next_back().is_none_or(|before| !name_character(before) && !matches!(before, '#' | '@' | '\\'));
    if open >= 3 && bytes[open - 3..open].eq_ignore_ascii_case(b"url") { return boundary(open - 3); }
    // The longest way to write the three letters has 24 bytes.
    let from = open.saturating_sub(24);
    if !bytes[from..open].contains(&b'\\') { return false; }
    (from..open).any(|start| text.is_char_boundary(start) && boundary(start) && word_end(text, start) == open
        && name(&text[start..open]).eq_ignore_ascii_case("url"))
}
/// The kind of an address, the end of its text and the place behind it.
fn address_end(text: &str, open: usize) -> (Kind, usize, usize) {
    let bytes = text.as_bytes();
    let (mut at, mut kind) = (open + 1, Kind::Whole);
    while bytes.get(at).is_some_and(|&byte| space(byte)) { at += 1; }
    while at < bytes.len() {
        match bytes[at] {
            b')' => return (kind, at, at + 1),
            b'\\' if escape(bytes, at) => { at = escaped(text, at).1; continue; }
            b'"' | b'\'' | b'(' | b'\\' | 0..=8 | 0x0b | 0x0e..=0x1f | 0x7f => kind = Kind::Broken,
            byte if space(byte) => {
                while bytes.get(at + 1).is_some_and(|&byte| space(byte)) { at += 1; }
                if bytes.get(at + 1).is_some_and(|&byte| byte != b')') { kind = Kind::Broken; }
            }
            _ => {}
        }
        at += 1;
    }
    (kind, bytes.len(), bytes.len())
}

/// The token here, if its characters do not stand for themselves.
fn token(text: &str, at: usize) -> Option<(Kind, usize)> {
    let bytes = text.as_bytes();
    match bytes[at] {
        b'/' => comment_end(bytes, at).map(|end| (Kind::Comment, end)),
        b'"' | b'\'' => Some(string_end(bytes, at)),
        b'\\' if escape(bytes, at) => Some((Kind::Escape, escaped(text, at).1)),
        b'(' if address(text, at) => { let (kind, _, end) = address_end(text, at); Some((kind, end)) }
        _ => None,
    }
}

/// The brackets that are open, two bits for each.
#[derive(Default)]
struct Open { last: u64, count: usize, more: Vec<u64> }
impl Open {
    fn push(&mut self, bracket: u8) {
        if self.count != 0 && self.count % 32 == 0 { self.more.push(self.last); }
        self.last = self.last << 2 | match bracket { b'(' => 1, b'[' => 2, _ => 3 };
        self.count += 1;
    }
    /// Close the innermost block, if this is its bracket.
    fn close(&mut self, bracket: u8) -> bool {
        if self.count == 0 || self.last & 3 != match bracket { b')' => 1, b']' => 2, _ => 3 } { return false; }
        self.last >>= 2;
        self.count -= 1;
        if self.count != 0 && self.count % 32 == 0 { self.last = self.more.pop().unwrap_or(0); }
        true
    }
    fn missing(mut self) -> String {
        let mut out = String::new();
        while self.count != 0 {
            let bracket = match self.last & 3 { 1 => b')', 2 => b']', _ => b'}' };
            out.push(char::from(bracket));
            self.close(bracket);
        }
        out
    }
}

/// The next wanted byte outside of strings, addresses, comments and blocks, or
/// the end of the text. A wanted bracket is found before its block is entered.
pub(crate) fn find(text: &str, mut at: usize, wanted: impl Fn(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut open = Open::default();
    while at < bytes.len() {
        let byte = bytes[at];
        if let b'/' | b'"' | b'\'' | b'\\' | b'(' = byte {
            if let Some((_, end)) = token(text, at) { at = end; continue; }
        }
        if open.count == 0 && wanted(byte) { return at; }
        match byte {
            b'(' | b'[' | b'{' => open.push(byte),
            b')' | b']' | b'}' => { open.close(byte); }
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

/// The end of the content of the block that opens here, and the place behind
/// the block. The end of the text closes it too.
pub(crate) fn block(text: &str, open: usize) -> (usize, usize) {
    if text.as_bytes()[open] == b'(' && address(text, open) {
        let (_, end, behind) = address_end(text, open);
        return (end, behind);
    }
    let closing = match text.as_bytes()[open] { b'(' => b')', b'[' => b']', _ => b'}' };
    let end = find(text, open + 1, |byte| byte == closing);
    (end, (end + 1).min(text.len()))
}

/// The parts of a value between the wanted bytes, or nothing if a string, an
/// address or a bracket is broken.
pub(crate) fn split(text: &str, wanted: impl Fn(u8) -> bool + Copy) -> Option<Vec<&str>> {
    if !whole(text) { return None; }
    let (mut out, mut start) = (Vec::new(), 0);
    loop {
        let end = find(text, start, wanted);
        out.push(&text[start..end]);
        if end == text.len() { return Some(out); }
        start = end + 1;
    }
}

fn check(text: &str) -> (bool, Open, bool) {
    let bytes = text.as_bytes();
    let (mut open, mut at, mut sound) = (Open::default(), 0, true);
    while at < bytes.len() {
        if let Some((kind, end)) = token(text, at) {
            sound &= kind != Kind::Broken;
            at = end;
            continue;
        }
        match bytes[at] {
            byte @ (b'(' | b'[' | b'{') => open.push(byte),
            byte @ (b')' | b']' | b'}') => sound &= open.close(byte),
            b';' | b'!' if open.count == 0 => sound = false,
            _ => {}
        }
        at += 1;
    }
    let closed = open.count == 0;
    (sound, open, closed)
}
/// Whether the text can be the value of a declaration: every string and address
/// can be read, brackets match, and no semicolon or exclamation mark is loose.
/// https://www.w3.org/TR/css-syntax-3/#any-value
pub(crate) fn whole(text: &str) -> bool {
    if !text.bytes().any(|byte| matches!(byte, b'"' | b'\'' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b';' | b'!' | b'\\' | b'/')) { return true; }
    let (sound, _, closed) = check(text);
    sound && closed && unfinished(text).is_none()
}
/// What a string, address or escape at the end of the text lacks.
fn unfinished(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let Some((_, end)) = token(text, at) else { at += 1; continue };
        if end >= bytes.len() {
            // The same token with something behind it shows whether it is over.
            let first = bytes[at];
            if first == b'/' { return (bytes.len() - at < 4 || !text.ends_with("*/")).then_some("*/"); }
            if first == b'\\' { return (at + 1 == bytes.len()).then_some("\u{fffd}"); }
            if first == b'(' { return (address_end(text, at).1 == bytes.len()).then_some(")"); }
            let longer = format!("{}x", &text[at..]);
            if string_end(longer.as_bytes(), 0).1 < longer.len() { return None; }
            return Some(if first == b'"' { "\"" } else { "'" });
        }
        at = end;
    }
    None
}
/// A value that the end of the text cuts off, with everything closed.
pub(crate) fn closed(text: &str) -> Cow<'_, str> {
    let (_, open, _) = check(text);
    let end = unfinished(text);
    if open.count == 0 && end.is_none() { return Cow::Borrowed(text); }
    // A backslash at the end stands for nothing in a string, and for an
    // unknown character in an address.
    let loose = text.bytes().rev().take_while(|&byte| byte == b'\\').count() % 2 == 1;
    let (text, sign) = match end {
        Some("\"" | "'") if loose => (&text[..text.len() - 1], ""),
        Some(")") if loose => (text, "\u{fffd}"),
        _ => (text, ""),
    };
    Cow::Owned(format!("{text}{sign}{}{}", end.unwrap_or(""), open.missing()))
}

/// The text with a space for each comment, which keeps the words next to it
/// apart. Around the signs of a calculation there is none, because white space
/// has a meaning there and a comment has not.
pub(crate) fn without_comments(text: &str) -> String {
    if !text.contains("/*") { return text.to_owned(); }
    let bytes = text.as_bytes();
    let (mut out, mut start, mut at) = (String::with_capacity(text.len()), 0, 0);
    // The last token, the one before a sign, and whether white space was
    // before the sign and is before this token.
    let (mut last, mut before) = (Piece::Other, Piece::Other);
    let (mut spaced, mut blank, mut gap) = (false, true, false);
    // For each open bracket whether it is one of a calculation.
    let mut open: Vec<bool> = Vec::new();
    let sign = |piece: Piece| matches!(piece, Piece::Sign(b'+' | b'-'));
    while at < text.len() {
        if let Some(end) = comment_end(bytes, at) {
            out.push_str(&text[start..at]);
            (start, at, gap) = (end, end, true);
            continue;
        }
        let (next, end) = piece(text, at);
        if gap {
            let math = open.last() == Some(&true);
            let operand = matches!(before, Piece::Word | Piece::Number | Piece::Percentage | Piece::Dimension | Piece::Sign(b')'));
            // `1px +` with a number right behind it stays as wrong as it is.
            let tight = math && (sign(next) && !blank || sign(last) && spaced && operand);
            // The plus sign of An+B belongs to its n.
            if !tight && !(last == Piece::Sign(b'+') && next == Piece::Word) { out.push(' '); }
        }
        match next {
            Piece::Call if bytes[end - 1] == b'(' => open.push(super::math::is_function(&text[at..end - 1])),
            Piece::Sign(b'(') => open.push(open.last() == Some(&true)),
            Piece::Sign(b')') => { open.pop(); }
            _ => {}
        }
        if sign(next) { spaced = blank; } else if !space(bytes[at]) { before = next; }
        (last, blank, gap, at) = (next, space(bytes[at]), false, end);
    }
    out.push_str(&text[start..]);
    if gap { out.push(' '); }
    out
}

/// The number at the start of a text, and what stands behind it. A number that
/// is larger than any that styles can hold is the largest one.
/// https://www.w3.org/TR/css-syntax-3/#consume-number
pub(crate) fn number(text: &str) -> Option<(f64, &str)> {
    let end = super::translate::number_end(text)?;
    let limit = f64::from(f32::MAX);
    Some((text[..end].parse::<f64>().ok()?.clamp(-limit, limit), &text[end..]))
}
/// The text as one number.
pub(crate) fn whole_number(text: &str) -> Option<f64> {
    number(text).filter(|(_, rest)| rest.is_empty()).map(|(value, _)| value)
}

/// The text with words written out that have escapes in them. A word that
/// would be something else without its escapes stays as it is.
pub(crate) fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') { return Cow::Borrowed(text); }
    let bytes = text.as_bytes();
    let (mut out, mut start, mut at) = (String::with_capacity(text.len()), 0, 0);
    while at < bytes.len() {
        if name_width(text, at) == 0 && !escape(bytes, at) {
            at = token(text, at).map_or(at + 1, |(_, end)| end);
            continue;
        }
        let end = name_end(text, at);
        if text[at..end].contains('\\') {
            if let Some(word) = written_out(&text[at..end], at != 0 && bytes[at - 1] == b'#') {
                out.push_str(&text[start..at]);
                out.push_str(&word);
                start = end;
            }
        }
        at = end;
    }
    out.push_str(&text[start..]);
    Cow::Owned(out)
}
fn written_out(source: &str, hash: bool) -> Option<String> {
    let word = name(source);
    if !word.chars().all(name_character) { return None; }
    if hash || word_end(&word, 0) == word.len() { return Some(word); }
    // A unit stays one only if its first letters cannot be an exponent.
    let sign = usize::from(source.starts_with('-'));
    let digits = sign + source[sign..].bytes().take_while(u8::is_ascii_digit).count();
    if digits == sign { return None; }
    let unit = &word.as_bytes()[digits..];
    let exponent = matches!(unit, [b'e' | b'E', b'0'..=b'9', ..] | [b'e' | b'E', b'-', b'0'..=b'9', ..]);
    (word_end(&word, digits) == word.len() && digits < word.len() && !exponent).then_some(word)
}

/// The next use of a function with this name, also inside of other functions,
/// and its opening bracket.
pub(crate) fn function(text: &str, at: usize, wanted: &str) -> Option<(usize, usize)> {
    one_function(text, at, &[wanted]).map(|(_, begin, open)| (begin, open))
}
/// The first use of one of several functions: its place in the list, its
/// begin and its bracket.
pub(crate) fn one_function(text: &str, mut at: usize, wanted: &[&str]) -> Option<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    while at < bytes.len() {
        if name_width(text, at) == 0 && !escape(bytes, at) {
            at = token(text, at).map_or(at + 1, |(_, end)| end);
            continue;
        }
        let end = name_end(text, at);
        let source = &text[at..end];
        if bytes.get(end) == Some(&b'(') && (at == 0 || !matches!(bytes[at - 1], b'#' | b'@')) {
            let is = |wanted: &&str| source.eq_ignore_ascii_case(wanted) || source.contains('\\') && name(source).eq_ignore_ascii_case(wanted);
            if let Some(which) = wanted.iter().position(is) { return Some((which, at, end)); }
        }
        at = end;
    }
    None
}
/// The functions that another text takes the place of.
pub(crate) const SUBSTITUTED: [&str; 2] = ["var", "env"];
/// Whether another text comes into this one before it has a meaning.
/// https://www.w3.org/TR/css-values-5/#substitution
pub(crate) fn substituted(text: &str) -> bool {
    replaced(text) || super::tree_counting::counts(text)
}
/// The same for `var()` and `env()`, which can bring any text. A number of
/// siblings is a number in every place.
pub(crate) fn replaced(text: &str) -> bool {
    text.contains('(') && one_function(text, 0, &SUBSTITUTED).is_some()
}
/// The one name in a text, if there is nothing else but space around it.
pub(crate) fn only_name(text: &str) -> Option<Cow<'_, str>> {
    let first = gap_end(text.as_bytes(), 0);
    let (name, end) = name_at(text, first)?;
    (gap_end(text.as_bytes(), end) == text.len()).then_some(name)
}
/// A name as a style sheet has to write it.
/// https://www.w3.org/TR/cssom-1/#serialize-an-identifier
pub(crate) fn written_name(name: &str) -> Cow<'_, str> {
    if word_end(name, 0) == name.len() && !name.contains('\\') { return name.into(); }
    let mut out = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        let first = index == 0 || index == 1 && name.starts_with('-');
        match character {
            '\0' => out.push('\u{fffd}'),
            '\u{1}'..='\u{1f}' | '\u{7f}' => out.push_str(&format!("\\{:x} ", u32::from(character))),
            '0'..='9' if first => out.push_str(&format!("\\{:x} ", u32::from(character))),
            '-' if name.len() == 1 => out.push_str("\\-"),
            // The standard leaves out the escape of the last ones, but the name
            // could not be read again then.
            _ if !name_character(character) => { out.push('\\'); out.push(character); }
            _ => out.push(character),
        }
    }
    out.into()
}

/// What a token is, as far as it matters for the token next to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece { Word, Call, At, Hash, Number, Percentage, Dimension, Arrow, Sign(u8), Other }
impl Piece {
    /// Whether two tokens would become others without a comment between them.
    /// https://www.w3.org/TR/css-syntax-3/#serialization
    pub(crate) fn joins(self, next: Self) -> bool {
        use Piece::*;
        let word = matches!(next, Word | Call | Arrow);
        let number = matches!(next, Number | Percentage | Dimension);
        match self {
            Word => word || number || matches!(next, Sign(b'-' | b'(')),
            At | Hash | Dimension | Sign(b'#' | b'-') => word || number || next == Sign(b'-'),
            Number => word || number || next == Sign(b'%'),
            Sign(b'@') => word || next == Sign(b'-'),
            Sign(b'.' | b'+') => number,
            Sign(b'/') => next == Sign(b'*'),
            _ => false,
        }
    }
}
fn piece(text: &str, at: usize) -> (Piece, usize) {
    let bytes = text.as_bytes();
    if let Some((kind, end)) = token(text, at).filter(|(kind, _)| *kind != Kind::Escape) {
        return (if kind != Kind::Comment && bytes[at] == b'(' { Piece::Call } else { Piece::Other }, end);
    }
    if bytes[at..].starts_with(b"-->") { return (Piece::Arrow, at + 3); }
    if let Some(end) = matches!(bytes[at], b'0'..=b'9' | b'+' | b'-' | b'.').then(|| super::translate::number_end(&text[at..])).flatten() {
        let end = at + end;
        if bytes.get(end) == Some(&b'%') { return (Piece::Percentage, end + 1); }
        let unit = word_end(text, end);
        return (if unit == end { Piece::Number } else { Piece::Dimension }, unit);
    }
    // A dot without digits is no part of the number before it.
    let first = at + usize::from(matches!(bytes[at], b'+' | b'-'));
    let digits = bytes[first..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    if digits != 0 { return (Piece::Number, first + digits); }
    let end = word_end(text, at);
    if end != at {
        if bytes.get(end) != Some(&b'(') { return (Piece::Word, end); }
        return (Piece::Call, if address(text, end) { address_end(text, end).2 } else { end + 1 });
    }
    match bytes[at] {
        b'@' if word_end(text, at + 1) != at + 1 => (Piece::At, word_end(text, at + 1)),
        b'#' if name_end(text, at + 1) != at + 1 => (Piece::Hash, name_end(text, at + 1)),
        byte if space(byte) => (Piece::Other, at + 1),
        byte => (Piece::Sign(byte), at + 1),
    }
}
/// The first and the last token of a text.
pub(crate) fn pieces(text: &str) -> Option<(Piece, Piece)> {
    if text.is_empty() { return None; }
    let (first, mut at) = piece(text, 0);
    let mut last = first;
    while at < text.len() { (last, at) = piece(text, at); }
    // An address closes itself, and a function is still open.
    if last == Piece::Call { last = if text.ends_with('(') { Piece::Sign(b'(') } else { Piece::Other }; }
    Some((first, last))
}

/// The value without `!important`, and whether that was there.
pub(crate) fn priority(value: &str) -> (&str, bool) {
    let value = trim(value);
    if let Some(mark) = value.rfind('!') {
        let word = &value[mark + 1..];
        if trim(word).eq_ignore_ascii_case("important") || word.contains('\\') && trim(&plain(word)).eq_ignore_ascii_case("important") {
            return (trim(&value[..mark]), true);
        }
    }
    (value, false)
}

/// The declarations of a block, one after the other, without the rules and the
/// unreadable text between them. Names and values are not checked.
/// https://www.w3.org/TR/css-syntax-3/#consume-block-contents
pub(crate) struct DeclarationItems<'a> { source: &'a str, start: usize, finished: bool }
pub(crate) fn declaration_items(source: &str) -> DeclarationItems<'_> { DeclarationItems { source, start: 0, finished: false } }

/// The name and the value of a declaration.
pub(crate) fn declaration_parts(item: &str) -> Option<(&str, &str)> {
    let bytes = item.as_bytes();
    let first = gap_end(bytes, 0);
    let end = word_end(item, first);
    let colon = gap_end(bytes, end);
    (end != first && bytes.get(colon) == Some(&b':')).then(|| (&item[first..end], &item[colon + 1..]))
}

/// Where a part of a text begins in it.
pub(crate) fn offset(source: &str, part: &str) -> usize { (part.as_ptr() as usize).saturating_sub(source.as_ptr() as usize).min(source.len()) }

fn declaration_end(byte: u8) -> bool { matches!(byte, b';' | b'}') }
fn rule_end(byte: u8) -> bool { matches!(byte, b';' | b'{' | b'}') }

impl<'a> Iterator for DeclarationItems<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<&'a str> {
        let (text, bytes) = (self.source, self.source.as_bytes());
        while !self.finished {
            let (start, first) = (self.start, gap_end(bytes, self.start));
            let end = match bytes.get(first) {
                None | Some(b';' | b'}') => first,
                _ => match declaration(text, first) {
                    Ok(end) => end,
                    Err(end) => { self.start = end; continue; }
                },
            };
            self.finished = bytes.get(end) != Some(&b';');
            self.start = end + 1;
            return Some(&text[start..end]);
        }
        None
    }
}

/// The end of the declaration that begins here, or the place behind the rule
/// or the text that stands here instead.
fn declaration(text: &str, first: usize) -> Result<usize, usize> {
    let bytes = text.as_bytes();
    let word = word_end(text, first);
    let colon = gap_end(bytes, word);
    if word != first && bytes.get(colon) == Some(&b':') {
        let custom = bytes[first..].starts_with(b"--") || text[first..word].contains('\\') && name(&text[first..word]).starts_with("--");
        if custom { return Ok(find(text, colon + 1, declaration_end)); }
        let end = find(text, colon + 1, rule_end);
        if bytes.get(end) != Some(&b'{') { return Ok(end); }
        let behind = block(text, end).1;
        // A block can only be the whole value. Otherwise this is a rule.
        return if gap_end(bytes, colon + 1) == end && matches!(bytes.get(gap_end(bytes, behind)), None | Some(b';' | b'}' | b'!')) {
            Ok(find(text, behind, declaration_end))
        } else { Err(behind) };
    }
    let end = find(text, first, rule_end);
    match bytes.get(end) {
        Some(b'{') => Err(block(text, end).1),
        Some(b';') => Err(end + 1),
        _ => Err(end),
    }
}

/// One rule of a style sheet or of a block that holds rules.
pub(crate) enum Rule {
    /// The block around these rules ends here.
    Close(usize),
    /// An at-rule without a block, or an unfinished rule, and the place behind it.
    Statement(usize, usize, usize),
    /// The start, the opening bracket, and whether it can be a rule at all.
    Block(usize, usize, bool),
}

/// The rule from here on.
/// https://www.w3.org/TR/css-syntax-3/#consume-stylesheet-contents
pub(crate) fn rule(text: &str, mut at: usize, nested: bool) -> Option<Rule> {
    let bytes = text.as_bytes();
    loop {
        at = gap_end(bytes, at);
        let rest = &bytes[at..];
        if rest.is_empty() { return None; }
        if nested && rest[0] == b'}' { return Some(Rule::Close(at + 1)); }
        if nested && rest[0] == b';' { at += 1; }
        else if !nested && rest.starts_with(b"<!--") { at += 4; }
        else if !nested && rest.starts_with(b"-->") { at += 3; }
        else { break; }
    }
    let at_rule = bytes[at] == b'@' && word_end(text, at + 1) != at + 1;
    let open = find(text, at, |byte| byte == b'{' || byte == b';' && (nested || at_rule) || byte == b'}' && nested);
    match bytes.get(open) {
        Some(b'{') => {}
        Some(b';') => return Some(Rule::Statement(at, open, open + 1)),
        _ => return Some(Rule::Statement(at, open, open)),
    }
    let word = word_end(text, at);
    if word != at && bytes.get(gap_end(bytes, word)) == Some(&b':') && plain(&text[at..word]).starts_with("--") {
        // A custom property, which has the form of a rule by its value alone.
        if nested {
            let end = find(text, at, declaration_end);
            return Some(Rule::Statement(at, end, end));
        }
        return Some(Rule::Block(at, open, false));
    }
    Some(Rule::Block(at, open, true))
}

#[cfg(test)]
#[path = "css_grammar_tests.rs"]
mod grammar_tests;
#[cfg(test)]
#[path = "css_number_tests.rs"]
mod number_tests;
#[cfg(test)]
#[path = "css_syntax_tests.rs"]
mod tests;
