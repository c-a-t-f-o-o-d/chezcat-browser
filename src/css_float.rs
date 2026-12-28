//! The sides of `float` and `clear`.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#floats
//! https://drafts.csswg.org/css-logical/#float-clear
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Side { #[default] None, Left, Right, Both, InlineStart, InlineEnd }

impl Side {
    const VALUES: [(Self, &'static str); 6] = [(Self::None, "none"), (Self::Left, "left"), (Self::Right, "right"),
        (Self::Both, "both"), (Self::InlineStart, "inline-start"), (Self::InlineEnd, "inline-end")];

    pub(crate) fn text(self) -> &'static str {
        Self::VALUES.iter().find(|(value, _)| *value == self).map_or("none", |(_, text)| text)
    }

    /// The value of `float` or `clear`, in lower case.
    pub(super) fn parse(name: &str, value: &str) -> Option<Self> {
        Self::VALUES.iter().find(|(_, text)| *text == value).map(|(found, _)| *found)
            .filter(|&found| name == "clear" || found != Self::Both)
    }

    /// Whether the left and the right side are meant, in a container with the
    /// given direction.
    pub(crate) fn sides(self, rtl: bool) -> [bool; 2] {
        match self {
            Self::None => [false; 2],
            Self::Left => [true, false],
            Self::Right => [false, true],
            Self::Both => [true; 2],
            Self::InlineStart => [!rtl, rtl],
            Self::InlineEnd => [rtl, !rtl],
        }
    }
}

pub(super) fn property(name: &str) -> bool { matches!(name, "float" | "clear") }

/// A CSS-wide keyword or a side.
pub(super) fn valid(name: &str, value: &str) -> bool {
    ["inherit", "initial", "unset", "revert", "revert-layer"].contains(&value) || Side::parse(name, value).is_some()
}

pub(super) fn apply(style: &mut Style, parent: &Style, name: &str, value: &str, substituted: bool) {
    let field = |style: &Style| if name == "float" { style.float } else { style.clear };
    let value = match value {
        "inherit" => field(parent),
        "initial" | "unset" | "revert" | "revert-layer" => Side::None,
        _ => match Side::parse(name, value) {
            Some(side) => side,
            None if substituted => Side::None,
            None => return,
        },
    };
    *(if name == "float" { &mut style.float } else { &mut style.clear }) = value;
}

/// The attributes of older pages.
/// https://html.spec.whatwg.org/multipage/rendering.html#images-3
pub(super) fn hints(style: &mut Style, doc: &Document, node: usize, tag: &str) {
    if doc.nodes[node].namespace != crate::html::Namespace::Html { return; }
    let side = |name: &str, tag_allows: bool| {
        doc.attr(node, name).filter(|_| tag_allows).map(|value| value.to_ascii_lowercase())
    };
    let picture = tag == "input" && doc.attr(node, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("image"));
    match side("align", picture || matches!(tag, "table" | "img" | "iframe" | "embed" | "object")).as_deref() {
        Some("left") => style.float = Side::Left,
        Some("right") => style.float = Side::Right,
        _ => {}
    }
    match side("clear", tag == "br").as_deref() {
        Some("left") => style.clear = Side::Left,
        Some("right") => style.clear = Side::Right,
        Some("all" | "both") => style.clear = Side::Both,
        _ => {}
    }
}

/// What the other properties of the element make of its float, and what the
/// float makes of its display.
/// https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#dis-pos-flo
pub(super) fn settle(style: &mut Style, item: bool, in_table: bool) {
    if style.float == Side::None { return; }
    if matches!(style.position, Position::Absolute | Position::Fixed) { style.float = Side::None; return; }
    // The box of a floating cell or row would be a cell around the float. The
    // table makes no such cell, so the element stays one itself.
    if in_table && matches!(style.display, Display::TableRowGroup | Display::TableRow | Display::TableCell) { style.float = Side::None; return; }
    // Items of flex and grid containers do not float, and have been changed
    // by their container.
    if item { return; }
    match style.display {
        Display::InlineFlex => style.display = Display::Flex,
        Display::Inline | Display::InlineBlock | Display::TableRowGroup | Display::TableRow | Display::TableCell => {
            style.display = Display::Block;
            style.display_alias = None;
        }
        _ => {}
    }
}

/// Whether the rule lets an `::after` box clear floats.
pub(super) fn clears_after(rule: &Rule) -> bool {
    rule.selectors.iter().any(|selector| selector.target == SelectorTarget::After)
        && rule.declarations.iter().any(|declaration| declaration.name == "clear")
}

/// The sides that an `::after` box clears, from its declarations in the order
/// of the cascade. Its content is not drawn, so it is an empty block.
pub(super) fn after_clear<'a>(declarations: impl Iterator<Item = &'a Declaration>) -> Side {
    let (mut content, mut block, mut clear) = (false, false, Side::None);
    for declaration in declarations {
        let value = declaration.value.trim().to_ascii_lowercase();
        match declaration.name.as_str() {
            "all" => (content, block, clear) = (false, false, Side::None),
            "content" => content = !matches!(value.as_str(), "none" | "normal" | "initial" | "inherit" | "unset" | "revert" | "revert-layer"),
            "display" => block = matches!(value.as_str(), "block" | "table" | "flex" | "grid" | "list-item" | "flow-root"),
            "clear" => clear = Side::parse("clear", &value).unwrap_or(Side::None),
            _ => {}
        }
    }
    if content && block { clear } else { Side::None }
}
