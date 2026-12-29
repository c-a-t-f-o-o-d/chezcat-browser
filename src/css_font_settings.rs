//! `font-feature-settings`, `font-variation-settings`, `font-language-override`
//! and `font-named-instance`: what a page asks of the rules, the languages and
//! the axes of a font by their names in the file. The variants
//! by meaning are kept with them.
//! https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-rend-props
use super::*;
use super::font_choice::{calculated, plain};
use super::font_variants::{self, Variants};
use math::Kind;
use std::sync::Arc;

pub(super) type Tag = [u8; 4];

/// Each list is in the order of its tags and has every tag once. Zero turns a
/// feature off, and higher numbers choose among several glyphs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FontSettings {
    pub(crate) features: Vec<(Tag, u32)>,
    pub(crate) variations: Arc<[(Tag, f64)]>,
    /// The language system for a text instead of the one of its language.
    pub(crate) language: Option<Tag>,
    /// The instance that a rule for a face names.
    pub(crate) instance: Option<String>,
    /// Nothing if all variants are the usual ones.
    pub(crate) variants: Option<Arc<Variants>>,
}

const FEATURES: &str = "font-feature-settings";
const VARIATIONS: &str = "font-variation-settings";
const LANGUAGE: &str = "font-language-override";
const INSTANCE: &str = "font-named-instance";

pub(crate) fn property(name: &str) -> bool { matches!(name, FEATURES | VARIATIONS | LANGUAGE) || font_variants::property(name) }

/// Those that the rule for a face can have.
pub(super) fn descriptor(name: &str) -> bool { matches!(name, FEATURES | VARIATIONS | LANGUAGE | INSTANCE) }

/// The entries of a value between its commas: a tag and the text after it.
fn entries(value: &str) -> Option<Vec<(Tag, &str)>> {
    let mut out = Vec::new();
    let mut rest = value;
    loop {
        rest = rest.trim_start();
        let quote = rest.chars().next().filter(|first| matches!(first, '"' | '\''))?;
        let mut escaped = false;
        let end = 1 + rest[1..].find(|character| {
            let ends = character == quote && !escaped;
            escaped = character == '\\' && !escaped;
            ends
        })?;
        let tag = css_string(&rest[..=end]).filter(|tag| tag.bytes().all(|byte| (0x20..0x7f).contains(&byte)))?;
        let mut depth = 0i32;
        let after = &rest[end + 1..];
        let comma = after.find(|character| {
            depth += i32::from(character == '(') - i32::from(character == ')');
            character == ',' && depth == 0
        });
        out.push((tag.into_bytes().try_into().ok()?, after[..comma.unwrap_or(after.len())].trim()));
        let Some(comma) = comma else { return Some(out) };
        rest = &after[comma + 1..];
    }
}

fn feature(value: &str) -> Option<u32> {
    if value.is_empty() || value.eq_ignore_ascii_case("on") { return Some(1); }
    if value.eq_ignore_ascii_case("off") { return Some(0); }
    // Higher numbers than these choose nothing in any font.
    if value.contains('(') { return Some(calculated(value, Kind::NUMBER)?.round().clamp(0.0, f64::from(u32::MAX)) as u32); }
    let digits = value.strip_prefix('+').unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    Some(digits.parse().unwrap_or(u32::MAX))
}

fn variation(value: &str) -> Option<f64> {
    if value.contains('(') { return calculated(value, Kind::NUMBER).filter(|number| number.is_finite()); }
    plain(value).filter(|(_, unit)| unit.is_empty()).map(|(number, _)| number)
}

/// The list as it is written. "normal" is an empty one.
fn list<T>(value: &str, read: fn(&str) -> Option<T>) -> Option<Vec<(Tag, T)>> {
    let value = without_comments(value);
    let value = value.trim();
    if value.eq_ignore_ascii_case("normal") { return Some(Vec::new()); }
    entries(value)?.into_iter().map(|(tag, text)| Some((tag, read(text)?))).collect()
}

/// The language system, or nothing for that of the language of the text. A
/// shorter name has spaces behind it.
/// https://www.w3.org/TR/css-fonts-4/#font-language-override-prop
fn language(value: &str) -> Option<Option<Tag>> {
    let value = without_comments(value);
    let value = value.trim();
    if value.eq_ignore_ascii_case("normal") { return Some(None); }
    let name = css_string(value).filter(|name| name.len() <= 4 && name.bytes().all(|byte| (0x20..0x7f).contains(&byte)))?;
    let mut tag = *b"    ";
    tag[..name.len()].copy_from_slice(name.as_bytes());
    Some(Some(tag))
}

fn language_text(tag: &Option<Tag>) -> String {
    let Some(tag) = tag else { return "normal".into() };
    let end = tag.iter().rposition(|&byte| byte != b' ').map_or(0, |last| last + 1);
    format!("\"{}\"", quoted(&tag[..end]))
}

/// The last value of a tag counts.
fn single<T>(mut list: Vec<(Tag, T)>) -> Vec<(Tag, T)> {
    list.reverse();
    list.sort_by_key(|entry| entry.0);
    list.dedup_by_key(|entry| entry.0);
    list
}

fn quoted(tag: &[u8]) -> String { tag.iter().flat_map(|&byte| [Some('\\').filter(|_| matches!(byte, b'"' | b'\\')), Some(char::from(byte))]).flatten().collect() }

fn text<T>(list: &[(Tag, T)], value: impl Fn(&T) -> String) -> String {
    if list.is_empty() { return "normal".into(); }
    list.iter().map(|(tag, number)| {
        format!("\"{}\"{}", quoted(tag), value(number))
    }).collect::<Vec<_>>().join(", ")
}

fn feature_text(list: &[(Tag, u32)]) -> String { text(list, |value| if *value == 1 { String::new() } else { format!(" {value}") }) }
fn variation_text(list: &[(Tag, f64)]) -> String { text(list, |value| format!(" {value}")) }

/// A value in the form that scripts read, without the words that all
/// properties share.
pub(crate) fn specified(name: &str, value: &str) -> Option<String> {
    match name {
        FEATURES => list(value, feature).map(|list| feature_text(&list)),
        VARIATIONS => list(value, variation).map(|list| variation_text(&list)),
        LANGUAGE => language(value).map(|tag| language_text(&tag)),
        _ => font_variants::specified(name, value),
    }
}

pub(super) fn valid(name: &str, value: &str) -> bool { specified(name, value).is_some() }

impl FontSettings {
    /// Read one of the properties or descriptors. Another value leaves the
    /// settings as they are.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        if name == FEATURES {
            let Some(list) = list(value, feature) else { return false };
            self.features = single(list);
        } else if name == LANGUAGE {
            let Some(tag) = language(value) else { return false };
            self.language = tag;
        } else if name == INSTANCE {
            let value = without_comments(value);
            let value = value.trim();
            self.instance = if value.eq_ignore_ascii_case("auto") { None } else if let Some(name) = css_string(value) { Some(name) } else { return false };
        } else if font_variants::property(name) {
            let mut variants = self.variants().clone();
            if !variants.read(name, value) { return false; }
            self.variants = variants.shared();
        } else {
            let Some(list) = list(value, variation) else { return false };
            self.variations = single(list).into();
        }
        true
    }

    fn take(&mut self, name: &str, from: &Self) {
        match name {
            FEATURES => self.features = from.features.clone(),
            VARIATIONS => self.variations = from.variations.clone(),
            LANGUAGE => self.language = from.language,
            _ => {
                let mut variants = self.variants().clone();
                variants.take(name, from.variants());
                self.variants = variants.shared();
            }
        }
    }

    /// The computed value of one of the properties, or of a descriptor.
    pub(crate) fn text(&self, name: &str) -> Option<String> {
        Some(match name { FEATURES => feature_text(&self.features), VARIATIONS => variation_text(&self.variations), LANGUAGE => language_text(&self.language), name if font_variants::property(name) => self.variants().text(name), _ => return None })
    }

    pub(crate) fn variants(&self) -> &Variants {
        static USUAL: Variants = Variants::USUAL;
        self.variants.as_deref().unwrap_or(&USUAL)
    }

    /// All features for a letter on its own. Those by their name count more.
    pub(crate) fn all(&self) -> std::borrow::Cow<'_, [(Tag, u32)]> {
        let variants = &self.variants().features;
        if variants.is_empty() { return self.features.as_slice().into(); }
        variants.iter().filter(|own| !self.features.iter().any(|other| other.0 == own.0)).chain(&self.features).copied().collect::<Vec<_>>().into()
    }

    /// The memory that the lists take.
    pub(crate) fn bytes(&self) -> usize { 8 * self.features.len() + 16 * self.variations.len() + self.instance.as_ref().map_or(0, String::len) + self.variants.as_ref().map_or(0, |variants| std::mem::size_of_val(&**variants) + variants.bytes()) }

    /// The settings of a face with this font. The values of the instance that
    /// the rule names count before those that it sets for single axes.
    /// https://www.w3.org/TR/css-fonts-4/#feature-variation-precedence
    pub(crate) fn for_font(mut self, font: &crate::font::Font) -> Self {
        if let Some(values) = self.instance.take().and_then(|name| font.named_instance(&name)) {
            self.variations = single(values.into_iter().chain(self.variations.iter().copied()).collect()).into();
        }
        self
    }

    pub(crate) fn shared(self) -> Option<Arc<Self>> { (self != Self::default()).then(|| Arc::new(self)) }
}

/// One declaration for text settings, which have the usual values as nothing.
/// The `font` shorthand resets them all, and can ask for small capitals.
pub(crate) fn apply(own: &mut Option<Arc<FontSettings>>, from: Option<&Option<Arc<FontSettings>>>, name: &str, value: &str) -> bool {
    let whole = name == "font";
    if whole {
        *own = match from {
            Some(from) => from.clone(),
            None => small_capitals(value).then(|| Arc::new(FontSettings { variants: Variants::small().shared(), ..Default::default() })),
        };
        return true;
    }
    let mut settings = own.as_deref().cloned().unwrap_or_default();
    match from {
        Some(from) => settings.take(name, from.as_deref().unwrap_or(&FontSettings::default())),
        None => if !settings.read(name, value) { return false; },
    }
    *own = settings.shared();
    true
}

/// Author declarations in ascending priority.
pub(super) fn cascade<'a>(style: &mut Style, parent: &Style, declarations: impl Iterator<Item = &'a Declaration>,
    variables: &custom_properties::Variables, budget: &mut custom_properties::Budget) {
    let base = style.font_settings.clone();
    for declaration in declarations.filter(|declaration| property(&declaration.name) || declaration.name == "font") {
        let name = declaration.name.as_str();
        let variable = custom_properties::has_var(&declaration.value);
        let substituted;
        let value = if variable {
            match variables.substitute(&declaration.value, budget) {
                Ok(Some(value)) => { substituted = value; substituted.as_str() }
                _ => "unset",
            }
        } else { declaration.value.as_str() }.trim();
        let is = |word: &str| value.eq_ignore_ascii_case(word);
        let known = if name == "font" { font_shorthand(value, 400).is_some() } else { valid(name, value) };
        let from = if is("inherit") || is("unset") { Some(&parent.font_settings) }
            else if is("initial") { Some(&None) }
            else if is("revert") || is("revert-layer") { Some(&base) }
            else if known { None }
            // A substituted value that is not valid is the inherited one.
            else if variable { Some(&parent.font_settings) } else { continue };
        apply(&mut style.font_settings, from, name, value);
    }
}

#[cfg(test)]
#[path = "css_font_settings_tests.rs"]
mod tests;
