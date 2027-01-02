//! The kind of marker of a list item: `list-style-type` and `list-style`.
//! https://www.w3.org/TR/css-lists-3/#list-style-property
use super::*;
use std::sync::Arc;

/// The styles that most lists have stand for themselves. The names of all
/// others are looked up when a number is written.
#[derive(Clone, Debug, PartialEq)]
pub enum ListStyle {
    Disc,
    Circle,
    Square,
    Decimal,
    DecimalLeadingZero,
    LowerAlpha,
    LowerLatin,
    UpperAlpha,
    UpperLatin,
    LowerRoman,
    UpperRoman,
    None,
    /// Another predefined style or one of the page.
    Named(Arc<str>),
    /// A text that is the whole marker.
    Text(Arc<str>),
    /// A style without a name.
    Symbols(Arc<counter_style::Anonymous>),
}

impl ListStyle {
    fn known(name: &str) -> Option<Self> {
        Some(match name {
            "none" => Self::None,
            "decimal" => Self::Decimal,
            "decimal-leading-zero" => Self::DecimalLeadingZero,
            "lower-alpha" => Self::LowerAlpha,
            "lower-latin" => Self::LowerLatin,
            "upper-alpha" => Self::UpperAlpha,
            "upper-latin" => Self::UpperLatin,
            "lower-roman" => Self::LowerRoman,
            "upper-roman" => Self::UpperRoman,
            "disc" => Self::Disc,
            "circle" => Self::Circle,
            "square" => Self::Square,
            _ => return None,
        })
    }

    /// The name of the style, if it has one.
    pub(crate) fn name(&self) -> Option<&str> {
        Some(match self {
            Self::Disc => "disc",
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Decimal => "decimal",
            Self::DecimalLeadingZero => "decimal-leading-zero",
            Self::LowerAlpha => "lower-alpha",
            Self::LowerLatin => "lower-latin",
            Self::UpperAlpha => "upper-alpha",
            Self::UpperLatin => "upper-latin",
            Self::LowerRoman => "lower-roman",
            Self::UpperRoman => "upper-roman",
            Self::None => "none",
            Self::Named(name) => name,
            Self::Text(_) | Self::Symbols(_) => return None,
        })
    }

    /// Whether the marker is the same for every number.
    pub(crate) fn is_fixed(&self) -> bool { matches!(self, Self::None | Self::Disc | Self::Circle | Self::Square | Self::Text(_)) }

    /// The value that scripts read.
    pub(crate) fn text(&self) -> String {
        match self {
            Self::Text(text) => text_emphasis::written(text),
            Self::Symbols(style) => style.text(),
            _ => syntax::written_name(self.name().unwrap_or_default()).into_owned(),
        }
    }
}

/// The name of a counter style. Names of predefined styles have no case.
/// https://www.w3.org/TR/css-counter-styles-3/#typedef-counter-style-name
pub(super) fn name(text: &str) -> Option<Arc<str>> {
    let name = counters::name(text)?;
    let lower = name.to_ascii_lowercase();
    Some(if counter_style::is_predefined(&lower) { lower.into() } else { name })
}

/// A style for a counter at the beginning of a text, and what is behind it.
/// https://www.w3.org/TR/css-counter-styles-3/#typedef-counter-style
fn first(text: &str) -> Option<(ListStyle, &str)> {
    if let Some((content, end)) = text.starts_with(['"', '\'']).then(|| syntax::string_at(text, 0)).flatten() {
        return Some((ListStyle::Text(content.as_ref().into()), &text[end..]));
    }
    let (_, end) = syntax::name_at(text, 0)?;
    if text[end..].starts_with('(') {
        if !text[..end].eq_ignore_ascii_case("symbols") { return None; }
        let (close, behind) = syntax::block(text, end);
        return Some((ListStyle::Symbols(Arc::new(counter_style::Anonymous::read(&text[end + 1..close])?)), &text[behind..]));
    }
    if text[..end].eq_ignore_ascii_case("none") { return Some((ListStyle::None, &text[end..])); }
    let name = name(&text[..end])?;
    Some((ListStyle::known(&name).unwrap_or(ListStyle::Named(name)), &text[end..]))
}

/// A whole value of `list-style-type`.
pub(super) fn kind(value: &str) -> Option<ListStyle> {
    first(syntax::trim(value)).filter(|(_, rest)| rest.is_empty()).map(|(kind, _)| kind)
}

/// The style of `counter()`, which cannot be a text.
pub(super) fn of_counter(value: &str) -> Option<ListStyle> { kind(value).filter(|kind| !matches!(kind, ListStyle::Text(_))) }

/// The kind of marker that a whole value of the shorthand gives. Its parts
/// stand in any order, each once, and a part that is left out has its first
/// value. Pictures are not loaded, so the marker behind them is used as for a
/// file that is missing.
pub(super) fn shorthand(value: &str) -> Option<ListStyle> {
    let (mut kind, mut image, mut position, mut nones) = (None, false, false, 0);
    let mut rest = syntax::trim(value);
    while !rest.is_empty() {
        let word = syntax::name_at(rest, 0).map_or(0, |(_, end)| end);
        let call = rest[word..].starts_with('(');
        if call && ["url", "src"].iter().any(|name| rest[..word].eq_ignore_ascii_case(name)) {
            if !syntax::whole(rest) || std::mem::replace(&mut image, true) { return None; }
            rest = &rest[syntax::block(rest, word).1..];
        } else if !call && ["inside", "outside"].iter().any(|name| rest[..word].eq_ignore_ascii_case(name)) {
            if std::mem::replace(&mut position, true) { return None; }
            rest = &rest[word..];
        } else {
            let (found, behind) = first(rest)?;
            rest = behind;
            if found == ListStyle::None { nones += 1; } else if kind.replace(found).is_some() { return None; }
        }
        rest = syntax::trim(rest);
    }
    if kind.is_none() && !image && !position && nones == 0 { return None; }
    // Each `none` is for the kind or for the picture, whichever is not given.
    if nones > usize::from(kind.is_none()) + usize::from(!image) { return None; }
    Some(kind.unwrap_or(if nones > 0 { ListStyle::None } else { ListStyle::Disc }))
}

/// The attribute `type` of lists and their items. Letters have a case here.
/// https://html.spec.whatwg.org/multipage/rendering.html#lists
pub(super) fn hints(style: &mut Style, doc: &Document, node: usize, tag: &str) {
    if !matches!(tag, "ol" | "ul" | "li") { return; }
    let Some(value) = doc.attr(node, "type") else { return };
    let ordered = match value {
        "1" => Some(ListStyle::Decimal),
        "a" => Some(ListStyle::LowerAlpha),
        "A" => Some(ListStyle::UpperAlpha),
        "i" => Some(ListStyle::LowerRoman),
        "I" => Some(ListStyle::UpperRoman),
        _ => None,
    };
    let bullet = || ["none", "disc", "circle", "square"].iter().find(|name| value.eq_ignore_ascii_case(name)).and_then(|name| ListStyle::known(name));
    let found = match tag { "ol" => ordered, "ul" => bullet(), _ => ordered.or_else(bullet) };
    if let Some(found) = found { style.list_style = found; }
}
