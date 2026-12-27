//! What CSS.supports() answers: a declaration counts when a style of a script
//! takes it, and a selector when the browser knows every part of it.
//! https://drafts.csswg.org/css-conditional-3/#dom-css-supports
use super::*;
use crate::css::syntax;

/// A condition, or the part of one between two brackets.
struct Level { not: bool, value: bool, /** Whether `and` joins the terms, or `or`. */ all: Option<bool>, /** Whether a term has to come next. */ waits: bool, broken: bool }

impl Level {
    fn new() -> Self { Self { not: false, value: false, all: None, waits: true, broken: false } }
    fn take(&mut self, term: bool) {
        self.value = match self.all {
            Some(true) => self.value && term,
            Some(false) => self.value || term,
            None => term != self.not,
        };
        self.waits = false;
    }
    /// What does not follow the grammar is free for later standards. It does
    /// not hold, and what is around it still counts.
    fn holds(&self) -> bool { self.value && !self.waits && !self.broken }
}

/// The place behind white space and comments.
fn gap(text: &str, mut at: usize) -> usize {
    while let Some(&byte) = text.as_bytes().get(at) {
        match syntax::comment_end(text.as_bytes(), at) {
            Some(end) => at = end,
            None if syntax::space(byte) => at += 1,
            None => break,
        }
    }
    at
}

fn has(text: &str, sign: u8) -> bool { syntax::find(text, 0, |byte| byte == sign) < text.len() }

impl Bridge<'_> {
    pub(super) fn css_supports(&mut self, text: &str, value: Option<&str>) -> Result<bool, String> {
        self.state.work(1 + text.len().saturating_add(value.map_or(0, str::len)).saturating_mul(8))?;
        self.state.copies(text.len().saturating_add(value.map_or(0, str::len)).saturating_mul(3))?;
        match value {
            // A priority is no part of the value here.
            Some(value) => {
                let value = syntax::given(value);
                Ok(!syntax::priority(&value).1 && self.supports_declaration(text, &value)?)
            }
            None => Ok(self.supports_condition(&syntax::given(text))? || self.supports_condition(&syntax::given(&format!("({text})")))?),
        }
    }

    /// Nesting costs no stack, so that it needs no limit.
    fn supports_condition(&mut self, text: &str) -> Result<bool, String> {
        if !syntax::whole(text) { return Ok(false); }
        let (bytes, mut at) = (text.as_bytes(), 0);
        let mut levels = vec![Level::new()];
        loop {
            at = gap(text, at);
            let inside = levels.len() > 1;
            let level = levels.last_mut().expect("the last level returns");
            if level.broken { at = syntax::find(text, at, |byte| byte == b')'); }
            if at >= bytes.len() || inside && bytes[at] == b')' {
                let value = level.holds();
                levels.pop();
                let Some(outer) = levels.last_mut() else { return Ok(value) };
                outer.take(value);
                at += 1;
                continue;
            }
            let word = syntax::name_at(text, at);
            let call = word.as_ref().is_some_and(|(_, end)| bytes.get(*end) == Some(&b'('));
            if !level.waits {
                let all = match &word {
                    Some((word, _)) if !call && word.eq_ignore_ascii_case("and") => true,
                    Some((word, _)) if !call && word.eq_ignore_ascii_case("or") => false,
                    _ => { level.broken = true; continue; }
                };
                // Both words in one condition need brackets.
                if level.not || level.all.is_some_and(|other| other != all) { level.broken = true; continue; }
                (level.all, level.waits) = (Some(all), true);
                at = word.expect("one of the two words").1;
                continue;
            }
            match word {
                Some((name, open)) if call && !syntax::address(text, open) => {
                    let (end, behind) = syntax::block(text, open);
                    let value = self.supports_function(&name, &text[open + 1..end])?;
                    levels.last_mut().expect("the level of the function").take(value);
                    at = behind;
                }
                Some((word, end)) if !call && word.eq_ignore_ascii_case("not") && !level.not && level.all.is_none() => { level.not = true; at = end; }
                None if bytes[at] == b'(' => {
                    let first = gap(text, at + 1);
                    let nested = match syntax::name_at(text, first) {
                        Some((_, end)) if bytes.get(end) == Some(&b'(') => true,
                        Some((word, end)) => word.eq_ignore_ascii_case("not") && bytes.get(gap(text, end)) != Some(&b':'),
                        None => bytes.get(first) == Some(&b'('),
                    };
                    if nested { levels.push(Level::new()); at += 1; continue; }
                    let (end, behind) = syntax::block(text, at);
                    let value = match syntax::declaration_parts(&text[at + 1..end]) {
                        Some((name, value)) => self.supports_declaration(&syntax::name(name), syntax::priority(value).0)?,
                        None => false,
                    };
                    levels.last_mut().expect("the level of the declaration").take(value);
                    at = behind;
                }
                _ => level.broken = true,
            }
        }
    }

    fn supports_declaration(&mut self, name: &str, value: &str) -> Result<bool, String> {
        if !syntax::whole(value) || has(value, b';') || has(value, b'!') { return Ok(false); }
        // Of this shorthand, styles read the kind of the marker only.
        let name = if name.eq_ignore_ascii_case("list-style") { "list-style-type" } else { name };
        let Some(name) = css_declaration_name(name) else { return Ok(false) };
        match name.as_str() {
            name if name.starts_with("--") => return Ok(crate::css::inline_custom_value(value)),
            // A style keeps these as text, and nothing on the page follows them.
            "vertical-align" | "animation-timing-function" => return Ok(false),
            // Only a drawing reads these, so a style does not check them.
            "fill" | "stroke" if !paint(value) => return Ok(false),
            "text-decoration" if !lines(value) => return Ok(false),
            "color" | "background-color" | "background" => {
                self.state.work(value.len().saturating_mul(16).saturating_add(4096))?;
                self.state.copies(value.len().saturating_mul(16).saturating_add(4096))?;
                if !replaces(&name, value) { return Ok(false); }
            }
            _ => {}
        }
        let declaration = format!("{name}:{value}");
        let mut meter = crate::css::CssBudget::new(&mut self.state.host_work, &mut self.state.copy_work);
        // The longhands are there only when the whole value of a shorthand is valid.
        Ok(!crate::css::inline_declaration_names(&declaration, script_inline_style::PROPERTIES, Some(&mut meter))?.is_empty()
            && !self.css_text_block(&declaration, false)?.is_empty())
    }

    fn supports_function(&mut self, name: &str, content: &str) -> Result<bool, String> {
        let known = |list: &[&str]| syntax::only_name(content).is_some_and(|word| list.iter().any(|name| word.eq_ignore_ascii_case(name)));
        Ok(match name.to_ascii_lowercase().as_str() {
            "selector" => {
                self.state.work(content.len().saturating_mul(32))?;
                self.state.copies(content.len().saturating_mul(2))?;
                supports_selector(content)
            }
            "font-format" => known(&["collection", "opentype", "truetype", "woff", "woff2"]),
            // The reader of font files knows no other one.
            "font-tech" => known(&["variations"]),
            _ => false,
        })
    }
}

/// Whether a value is a paint of a drawing: a color or a reference in the page.
fn paint(value: &str) -> bool {
    let value = syntax::trim(value);
    ["inherit", "initial", "unset"].iter().any(|word| value.eq_ignore_ascii_case(word))
        || syntax::function(value, 0, "var").is_some() || crate::css::inline_color_value(value) || crate::svg_reference::effect(value).is_ok()
}

/// Whether a color or a background replaces an earlier one. The reader of whole
/// styles also names the parts of values that the page does not show, such as
/// layers, gradients and translucent colors.
fn replaces(name: &str, value: &str) -> bool {
    let value = value.replace('&', "&amp;").replace('"', "&quot;");
    ["#010203", "#040506"].iter().zip([0x010203, 0x040506]).any(|(earlier, kept)| {
        let doc = crate::html::parse(&format!("<body><p style=\"{name}:{earlier};{name}:{value}\">"));
        let styles = crate::css::compute(&doc, &std::collections::HashMap::new());
        styles.last().is_some_and(|style| if name == "color" { style.color != kept } else { style.background != Some(kept) })
    })
}

/// Whether the text gets the lines of a value. Only the one below it is drawn.
fn lines(value: &str) -> bool {
    syntax::function(value, 0, "var").is_some() || !value.split(|sign: char| sign.is_ascii_whitespace()).any(|item|
        ["overline", "line-through", "blink", "spelling-error", "grammar-error", "double", "dotted", "dashed", "wavy", "from-font"].iter().any(|word| item.eq_ignore_ascii_case(word)))
}

/// Whether the browser knows every part of one selector. A list in `:is()` or
/// `:where()` leaves out what it does not know, so it is read as the list of
/// `:not()`, which takes the same members and leaves out none.
fn supports_selector(source: &str) -> bool {
    if has(source, b',') { return false; }
    let bytes = source.as_bytes();
    let (mut strict, mut at) = (String::with_capacity(source.len() + 8), 0);
    while at < bytes.len() {
        let start = at;
        let end = if let Some(end) = syntax::comment_end(bytes, at) { end }
            else if let Some((_, end)) = if matches!(bytes[at], b'"' | b'\'') { syntax::string_at(source, at) } else { syntax::name_at(source, at) } { end }
            else { at + source[at..].chars().next().map_or(1, char::len_utf8) };
        at = end;
        if bytes[start] == b':' {
            let element = bytes.get(at) == Some(&b':');
            if let Some((name, end)) = syntax::name_at(source, at + usize::from(element)) {
                let is = |names: [&str; 2]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
                if !element && bytes.get(end) == Some(&b'(') && is(["is", "where"]) { strict.push_str(":not"); at = end; continue; }
                // A pseudo-element is the end of a selector, where a query for
                // elements has no use for it.
                if is(["before", "after"]) && gap(source, end) == bytes.len() { strict.push_str(":hover"); at = bytes.len(); continue; }
            }
        }
        strict.push_str(&source[start..end]);
    }
    crate::css::valid_query_selector(&strict)
}

#[cfg(test)]
#[path = "script_css_supports_tests.rs"]
mod tests;
