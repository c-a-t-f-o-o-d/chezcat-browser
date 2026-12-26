//! Where the lines of a text can end as the page asks: `word-break` and
//! `line-break`.
//! https://www.w3.org/TR/css-text-4/#word-break-property
//! https://www.w3.org/TR/css-text-4/#line-break-property
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordBreak { #[default] Normal, BreakAll, KeepAll, Manual, AutoPhrase, BreakWord }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineBreak { #[default] Auto, Loose, Normal, Strict, Anywhere }

/// Both properties of an element.
pub(super) type Values = (WordBreak, LineBreak);

/// The names of the values, alone and with their priority.
const WORDS: [(&str, &str, WordBreak); 6] = [
    ("normal", "normal !important", WordBreak::Normal), ("break-all", "break-all !important", WordBreak::BreakAll), ("keep-all", "keep-all !important", WordBreak::KeepAll),
    ("manual", "manual !important", WordBreak::Manual), ("auto-phrase", "auto-phrase !important", WordBreak::AutoPhrase), ("break-word", "break-word !important", WordBreak::BreakWord),
];
const LINES: [(&str, &str, LineBreak); 5] = [
    ("auto", "auto !important", LineBreak::Auto), ("loose", "loose !important", LineBreak::Loose), ("normal", "normal !important", LineBreak::Normal),
    ("strict", "strict !important", LineBreak::Strict), ("anywhere", "anywhere !important", LineBreak::Anywhere),
];

fn find<T: Copy>(values: &[(&'static str, &'static str, T)], text: &str) -> Option<(&'static str, &'static str, T)> {
    values.iter().copied().find(|value| text.eq_ignore_ascii_case(value.0))
}

impl WordBreak {
    pub(crate) fn text(self) -> &'static str { WORDS.iter().find(|value| value.2 == self).map_or("normal", |value| value.0) }
}

impl LineBreak {
    pub(crate) fn text(self) -> &'static str { LINES.iter().find(|value| value.2 == self).map_or("auto", |value| value.0) }
}

impl Style {
    /// `overflow-wrap`, as far as `break-word` leaves it to the page.
    pub(crate) fn dividing(&self) -> OverflowWrap {
        if self.word_break == WordBreak::BreakWord { OverflowWrap::Anywhere } else { self.overflow_wrap }
    }
}

pub(crate) fn property(name: &str) -> bool { matches!(name, "word-break" | "line-break") }

/// The own name of a value of one of the properties.
pub(crate) fn keyword(name: &str, value: &str) -> Option<&'static str> { written(name, value, false) }

/// The same, with the priority of its declaration.
pub(crate) fn written(name: &str, value: &str, important: bool) -> Option<&'static str> {
    let value = easing_trim(value);
    let (plain, with_priority) = match name {
        "word-break" => find(&WORDS, value).map(|found| (found.0, found.1)),
        "line-break" => find(&LINES, value).map(|found| (found.0, found.1)),
        _ => None,
    }?;
    Some(if important { with_priority } else { plain })
}

pub(super) fn valid(name: &str, source: &str) -> bool {
    let value = easing_trim(source);
    keyword(name, value).is_some() || ["initial", "inherit", "unset", "revert", "revert-layer"].iter().any(|wide| value.eq_ignore_ascii_case(wide))
        || custom_properties::has_var(value) && custom_properties::valid_syntax(value)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply(style: &mut Style, parent: &Style, declaration: &Declaration, inline: bool, sheet: &mut Values, variables: &custom_properties::Variables, budget: &mut custom_properties::Budget, has_parent: bool) -> Result<bool, ()> {
    let source = &declaration.value;
    let charge = |text: &str, budget: &mut custom_properties::Budget| {
        budget.work(text.len().max(1).div_ceil(64).saturating_mul(512))?;
        budget.copy(text.len().saturating_mul(64))
    };
    charge(source, budget)?;
    let word = declaration.name == "word-break";
    let inherited = if has_parent { (parent.word_break, parent.line_break) } else { Values::default() };
    let variable = custom_properties::has_var(source);
    let substituted;
    let raw = if variable {
        match variables.substitute(source, budget)? {
            Some(value) => { substituted = value; substituted.as_str() }
            None => "unset",
        }
    } else { source.as_str() };
    charge(raw, budget)?;
    let value = easing_trim(raw);
    let is = |name: &str| value.eq_ignore_ascii_case(name);
    let found = if is("initial") { Some(Values::default()) }
        else if is("inherit") || is("unset") || is("revert") { Some(inherited) }
        else if is("revert-layer") { Some(if inline { *sheet } else { inherited }) }
        else if word { find(&WORDS, value).map(|found| (found.2, inherited.1)) }
        else { find(&LINES, value).map(|found| (inherited.0, found.2)) };
    // A value that is wrong only after its variables are known counts as `unset`.
    let Some(value) = found.or_else(|| variable.then_some(inherited)) else { return Ok(false) };
    if word { style.word_break = value.0 } else { style.line_break = value.1 }
    if !inline { if word { sheet.0 = value.0 } else { sheet.1 = value.1 } }
    Ok(true)
}
