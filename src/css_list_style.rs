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

/// A whole value of the shorthand.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct List { pub(super) kind: ListStyle, image: Option<Arc<str>>, inside: bool }

impl List {
    /// Set all parts. `sheet` is the style sheet with the declaration, which
    /// addresses are relative to.
    pub(super) fn apply(&self, style: &mut Style, sheet: Option<usize>) {
        style.list_style.clone_from(&self.kind);
        style.list_image = self.image.as_ref().map(|url| Arc::new(BackgroundImage { url: url.to_string(), stylesheet: sheet }));
        style.list_inside = self.inside;
    }
}

/// Take all parts of the shorthand from another style.
pub(super) fn take(style: &mut Style, from: &Style) {
    style.list_style.clone_from(&from.list_style);
    style.list_image.clone_from(&from.list_image);
    style.list_inside = from.list_inside;
}

/// The address of a picture at the beginning of a text, and what is behind it.
/// https://www.w3.org/TR/css-values-4/#urls
fn address(text: &str) -> Option<(Option<String>, &str)> {
    let (_, end) = syntax::name_at(text, 0)?;
    if !text[end..].starts_with('(') { return None; }
    let plain = text[..end].eq_ignore_ascii_case("url");
    if !plain && !text[..end].eq_ignore_ascii_case("src") { return None; }
    let (close, behind) = syntax::block(text, end);
    let inside = &text[end + 1..close];
    Some((if plain { css_address(inside) } else { css_string(syntax::trim(inside)) }, &text[behind..]))
}

/// A valid value of the shorthand. Its parts stand in any order, each once,
/// and a part that is left out has its first value.
pub(super) fn shorthand(value: &str) -> Option<List> {
    let Read { kind, image, inside, nones } = read(value)?;
    let kind = kind.map_or(if nones > 0 { ListStyle::None } else { ListStyle::Disc }, |kind| kind.0);
    Some(List { kind, image: image.and_then(|image| image.0), inside: inside.is_some_and(|inside| inside.0) })
}

/// The values of the position, the picture and the kind as they are written.
pub(super) fn pieces(value: &str) -> Option<[String; 3]> {
    let Read { kind, image, inside, nones } = read(value)?;
    let text = |own: Option<&str>, first: &str| own.unwrap_or(first).to_owned();
    Some([text(inside.map(|inside| inside.1), "outside"), text(image.map(|image| image.1), "none"),
        text(kind.map(|kind| kind.1), if nones > 0 { "none" } else { "disc" })])
}

/// What a value names, each with its own text, and how often it has `none`.
struct Read<'a> { kind: Option<(ListStyle, &'a str)>, image: Option<(Option<Arc<str>>, &'a str)>, inside: Option<(bool, &'a str)>, nones: usize }

fn read(value: &str) -> Option<Read<'_>> {
    let (mut kind, mut image, mut inside, mut nones) = (None, None, None, 0);
    let mut rest = syntax::trim(value);
    if !syntax::whole(rest) { return None; }
    while !rest.is_empty() {
        let word = syntax::name_at(rest, 0).map_or(0, |(_, end)| end);
        let place = || if rest[word..].starts_with('(') { None } else { position(&rest[..word]) };
        if let Some((url, behind)) = address(rest) {
            if image.replace((Some(url?.into()), syntax::trim(&rest[..rest.len() - behind.len()]))).is_some() { return None; }
            rest = behind;
        } else if let Some(place) = place() {
            if inside.replace((place, &rest[..word])).is_some() { return None; }
            rest = &rest[word..];
        } else {
            let (found, behind) = first(rest)?;
            let text = syntax::trim(&rest[..rest.len() - behind.len()]);
            rest = behind;
            if found == ListStyle::None { nones += 1; } else if kind.replace((found, text)).is_some() { return None; }
        }
        rest = syntax::trim(rest);
    }
    if kind.is_none() && image.is_none() && inside.is_none() && nones == 0 { return None; }
    // Each `none` is for the kind or for the picture, whichever is not given.
    if nones > usize::from(kind.is_none()) + usize::from(image.is_none()) { return None; }
    Some(Read { kind, image, inside, nones })
}

/// Whether the marker stands inside of its item.
fn position(word: &str) -> Option<bool> {
    if word.eq_ignore_ascii_case("inside") { Some(true) } else if word.eq_ignore_ascii_case("outside") { Some(false) } else { None }
}

/// Whether the parent decides on which side a marker outside stands.
/// https://www.w3.org/TR/css-lists-3/#marker-side
fn side(word: &str) -> Option<bool> {
    if word.eq_ignore_ascii_case("match-parent") { Some(true) } else if word.eq_ignore_ascii_case("match-self") { Some(false) } else { None }
}

const POSITION: &str = "list-style-position";
pub(super) const IMAGE: &str = "list-style-image";
const SIDE: &str = "marker-side";

/// The properties that say where a marker stands and which picture it is.
pub(crate) fn property(name: &str) -> bool { matches!(name, POSITION | IMAGE | SIDE) }

fn image(text: &str) -> Option<Option<String>> {
    if text.eq_ignore_ascii_case("none") { return Some(None); }
    if !syntax::whole(text) { return None; }
    let (url, behind) = address(text)?;
    if syntax::trim(behind).is_empty() { Some(Some(url?)) } else { None }
}

pub(super) fn valid(name: &str, text: &str) -> bool {
    match name { POSITION => position(text).is_some(), SIDE => side(text).is_some(), _ => image(text).is_some() }
}

/// Take one of these from the parent, or its first value.
pub(super) fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    match name {
        POSITION => style.list_inside = parent.is_some_and(|parent| parent.list_inside),
        SIDE => style.marker_by_parent = parent.is_some_and(|parent| parent.marker_by_parent),
        _ => style.list_image = parent.and_then(|parent| parent.list_image.clone()),
    }
}

/// Set a value as it is written.
pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, text: &str, sheet: Option<usize>) -> bool {
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    if word("initial") { reset(style, None, name); return true; }
    if word("unset") || word("inherit") { reset(style, parent, name); return true; }
    match name {
        POSITION => position(text).map(|inside| style.list_inside = inside),
        SIDE => side(text).map(|parent| style.marker_by_parent = parent),
        _ => image(text).map(|url| style.list_image = url.map(|url| Arc::new(BackgroundImage { url, stylesheet: sheet }))),
    }.is_some()
}

/// The place, the side and the picture of a marker.
pub(super) type Marks = (bool, bool, Option<Arc<BackgroundImage>>);

/// The value that scripts read.
pub(super) fn text(marks: &Marks, name: &str) -> String {
    match name {
        POSITION => if marks.0 { "inside" } else { "outside" }.into(),
        SIDE => if marks.1 { "match-parent" } else { "match-self" }.into(),
        _ => marks.2.as_ref().map_or_else(|| "none".into(), |image| format!("url({})", text_emphasis::written(&image.url))),
    }
}

/// How many lists are around each element, as far as it matters, and whether
/// an item is around it that no list holds.
/// https://html.spec.whatwg.org/multipage/rendering.html#lists
#[derive(Clone, Copy, Debug, Default, PartialEq, Hash)]
pub(super) struct Around { lists: u8, item: bool }

impl Around {
    /// What the children of an element have around them.
    pub(super) fn inside(self, tag: &str) -> Self {
        Self { lists: if is_list(tag) { (self.lists + 1).min(2) } else { self.lists }, item: self.item || tag == "li" }
    }
}

pub(super) fn is_list(tag: &str) -> bool { matches!(tag, "dir" | "menu" | "ol" | "ul") }

/// The markers of lists in lists, and in quirks mode those of items without a
/// list.
pub(super) fn defaults(style: &mut Style, tag: &str, around: Around, quirks: bool) {
    if matches!(tag, "dir" | "menu" | "ul") {
        style.list_style = [ListStyle::Disc, ListStyle::Circle, ListStyle::Square][usize::from(around.lists.min(2))].clone();
    }
    if quirks && around.lists == 0 {
        if tag == "li" { style.list_inside = true; } else if is_list(tag) && around.item { style.list_inside = false; }
    }
}

/// The first `summary` of `details` is an item with a triangle.
/// https://html.spec.whatwg.org/multipage/rendering.html#the-details-and-summary-elements
pub(super) fn summary(style: &mut Style, doc: &Document, node: usize) {
    let Some(parent) = doc.nodes.parent(node).filter(|&parent| doc.is_details(parent)) else { return };
    if doc.nodes[parent].children.iter().copied().find(|&child| doc.is_summary(child)) != Some(node) { return; }
    style.display_alias = Some("list-item");
    style.list_style = ListStyle::Named(if doc.attr(parent, "open").is_some() { "disclosure-open" } else { "disclosure-closed" }.into());
    (style.list_inside, style.list_image) = (true, None);
    counters::uncounted(style);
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
