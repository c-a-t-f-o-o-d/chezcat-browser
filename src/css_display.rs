//! The values of `display`, and the changes that the place of a box makes.
//! https://www.w3.org/TR/2026/CRD-css-display-3-20260605/
use super::*;
use crate::html::Namespace;

impl Display {
    pub fn flex_container(self) -> bool { matches!(self, Self::Flex | Self::InlineFlex) }
    pub fn grid(self) -> bool { matches!(self, Self::Grid | Self::InlineGrid) }
    pub fn table(self) -> bool { matches!(self, Self::Table | Self::InlineTable) }
    /// Whether the children are flex or grid items.
    pub fn holds_items(self) -> bool { self.flex_container() || self.grid() }
    pub fn atomic_inline(self) -> bool { matches!(self, Self::InlineBlock | Self::InlineFlex | Self::InlineGrid | Self::InlineTable) }
    pub fn block_level(self) -> bool {
        matches!(self, Self::Block | Self::Flex | Self::Grid | Self::Table | Self::TableRowGroup | Self::TableRow | Self::TableCell)
    }
    /// Whether the element makes no box of its own.
    pub fn boxless(self) -> bool { matches!(self, Self::None | Self::Contents) }

    /// The value for a place that takes blocks only.
    /// https://www.w3.org/TR/2026/CRD-css-display-3-20260605/#transformations
    pub fn blockified(self) -> Self {
        match self {
            Self::InlineFlex => Self::Flex,
            Self::InlineGrid => Self::Grid,
            Self::InlineTable => Self::Table,
            Self::Inline | Self::InlineBlock | Self::TableRowGroup | Self::TableRow | Self::TableCell => Self::Block,
            other => other,
        }
    }

    pub(super) fn text(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Contents => "contents",
            Self::Block => "block",
            Self::Inline => "inline",
            Self::InlineBlock => "inline-block",
            Self::InlineFlex => "inline-flex",
            Self::InlineGrid => "inline-grid",
            Self::InlineTable => "inline-table",
            Self::Flex => "flex",
            Self::Grid => "grid",
            Self::Table => "table",
            Self::TableRowGroup => "table-row-group",
            Self::TableRow => "table-row",
            Self::TableCell => "table-cell",
        }
    }
}

/// The names that need no display type of their own in the layout.
const NAMES: [&str; 8] = ["list-item", "flow-root list-item", "flow-root", "table-caption", "table-header-group", "table-footer-group", "inline math", "block math"];

/// A value with one word for each part, in any order. `run-in` and columns
/// are not laid out and are refused.
pub(super) fn parse(value: &str) -> Option<(Display, Option<&'static str>)> {
    let single = match value {
        "none" => Display::None,
        "contents" => Display::Contents,
        "inline-block" => Display::InlineBlock,
        "inline-flex" => Display::InlineFlex,
        "inline-grid" => Display::InlineGrid,
        "inline-table" => Display::InlineTable,
        "table-row-group" | "table-header-group" | "table-footer-group" => Display::TableRowGroup,
        "table-row" => Display::TableRow,
        "table-cell" => Display::TableCell,
        "table-caption" => Display::Block,
        _ => return ruby::named(value).map(|name| (Display::Inline, Some(name))).or_else(|| words(value)),
    };
    Some((single, NAMES.into_iter().find(|&name| name == value)))
}

fn words(value: &str) -> Option<(Display, Option<&'static str>)> {
    let (mut outside, mut inside, mut item) = (None, None, false);
    for word in value.split_ascii_whitespace() {
        match word {
            "block" | "inline" if outside.is_none() => outside = Some(word == "inline"),
            "flow" | "flow-root" | "flex" | "grid" | "table" | "math" | "ruby" if inside.is_none() => inside = Some(word),
            "list-item" if !item => item = true,
            _ => return None,
        }
    }
    if outside.is_none() && inside.is_none() && !item { return None; }
    // https://www.w3.org/TR/mathml-core/#new-display-math-value
    let inline = outside.unwrap_or(matches!(inside, Some("math" | "ruby")));
    if item {
        return match inside {
            None | Some("flow") if inline => Some((Display::Inline, Some("inline list-item"))),
            Some("flow-root") if inline => Some((Display::InlineBlock, Some("inline flow-root list-item"))),
            None | Some("flow") => Some((Display::Block, Some("list-item"))),
            Some("flow-root") => Some((Display::Block, Some("flow-root list-item"))),
            _ => None,
        };
    }
    Some(match (inside.unwrap_or("flow"), inline) {
        ("flow", false) => (Display::Block, None),
        ("flow", true) => (Display::Inline, None),
        ("flow-root", false) => (Display::Block, Some("flow-root")),
        ("flow-root", true) => (Display::InlineBlock, None),
        ("flex", false) => (Display::Flex, None),
        ("flex", true) => (Display::InlineFlex, None),
        ("grid", false) => (Display::Grid, None),
        ("grid", true) => (Display::InlineGrid, None),
        ("table", false) => (Display::Table, None),
        ("table", true) => (Display::InlineTable, None),
        ("math", false) => (Display::Block, Some("block math")),
        ("ruby", false) => (Display::Block, Some(ruby::BLOCK)),
        ("ruby", true) => (Display::Inline, Some("ruby")),
        (_, true) => (Display::Inline, Some("inline math")),
        _ => return None,
    })
}

impl Style {
    pub(crate) fn list_item(&self) -> bool {
        matches!(self.display, Display::Block | Display::Inline | Display::InlineBlock) && self.display_alias.is_some_and(|alias| alias.ends_with("list-item"))
    }
    /// Whether the marker of an item stands in its first line.
    pub(crate) fn marker_inside(&self) -> bool { self.list_inside || self.display == Display::Inline }
    /// Whether the value alone gives a block a flow of its own.
    pub(crate) fn flow_root(&self) -> bool {
        self.display == Display::Block && matches!(self.display_alias, Some("flow-root" | "flow-root list-item"))
    }
}

/// The only element at the top of a document.
pub(super) fn root(doc: &Document) -> Option<usize> {
    let mut elements = doc.nodes.first()?.children.iter().copied()
        .filter(|&node| matches!(doc.nodes[node].kind, NodeKind::Element { .. }));
    elements.next().filter(|_| elements.next().is_none())
}

/// Whether the children cannot stand for the element, so that it is hidden.
/// https://www.w3.org/TR/2026/CRD-css-display-3-20260605/#unbox
fn unusual(doc: &Document, node: usize) -> bool {
    let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return false };
    match doc.nodes[node].namespace {
        Namespace::Html => matches!(tag.as_str(), "br" | "wbr" | "meter" | "progress" | "canvas" | "embed" | "object" | "audio"
            | "iframe" | "img" | "video" | "frame" | "frameset" | "input" | "textarea" | "select"),
        Namespace::Svg => {
            let outer = doc.nodes.parent(node).is_none_or(|parent| doc.nodes[parent].namespace != Namespace::Svg);
            outer || !matches!(tag.as_str(), "svg" | "g" | "a" | "switch" | "use" | "tspan" | "textPath")
        }
        _ => crate::mathml::element(doc, node).is_some(),
    }
}

/// Give a block a box for a line.
/// https://www.w3.org/TR/css-ruby-1/#anon-gen-inlinize
fn inlinify(style: &mut Style) {
    (style.display, style.display_alias) = match style.display {
        Display::Block if style.display_alias == Some("block math") => (Display::Inline, Some("inline math")),
        Display::Block if style.ruby_block() => (Display::Inline, Some("ruby")),
        Display::Block if style.list_item() => (Display::InlineBlock, Some("inline flow-root list-item")),
        Display::Block => (Display::InlineBlock, None),
        Display::Flex => (Display::InlineFlex, None),
        Display::Grid => (Display::InlineGrid, None),
        Display::Table => (Display::InlineTable, None),
        other => (other, style.display_alias),
    };
}

/// Give the element the display type for its place. `parent` is the style of
/// the element around it.
pub(super) fn settle(style: &mut Style, doc: &Document, node: usize, parent: &Style, root: bool) {
    let around = parent.box_around;
    if style.display == Display::Contents {
        if root { (style.display, style.display_alias) = (Display::Block, None); }
        else if unusual(doc, node) || generated_content::replacement(doc, node, style).is_some() { style.display = Display::None; }
    }
    if matches!(style.position, Position::Absolute | Position::Fixed) { style.float = FloatSide::None; }
    let part = matches!(style.display, Display::TableRowGroup | Display::TableRow | Display::TableCell);
    // The box of a floating cell or row would be a cell around the float. The
    // table makes no such cell, so the element stays one itself.
    if part && matches!(around, Display::Table | Display::InlineTable | Display::TableRowGroup | Display::TableRow) { style.float = FloatSide::None; }
    if root || around.holds_items() || style.float != FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) {
        let display = style.display.blockified();
        if style.display_alias == Some("inline math") { style.display_alias = Some("block math"); }
        else if style.ruby_role() == Some(ruby::Role::Container) { style.display_alias = Some(ruby::BLOCK); }
        else if display != style.display && style.list_item() { style.display_alias = Some(if style.display == Display::Inline { "list-item" } else { "flow-root list-item" }); }
        else if display != style.display || matches!(style.display_alias, Some("table-caption" | "inline-table")) { style.display_alias = None; }
        style.display = display;
    }
    else if (parent.ruby_role().is_some() || parent.ruby_block()) && style.display.block_level() { inlinify(style); }
    if let Some(role) = style.ruby_role() {
        // https://www.w3.org/TR/css-ruby-1/#bidi
        style.direction_scope = match style.direction_scope {
            DirectionScope::Normal | DirectionScope::Embed => DirectionScope::Isolate,
            DirectionScope::Override => DirectionScope::IsolateOverride,
            scope => scope,
        };
        // https://www.w3.org/TR/css-ruby-1/#valdef-ruby-position-inter-character
        if role == ruby::Role::Text && parent.ruby.position == ruby::Position::Between && !parent.writing.mode.vertical()
            && matches!(parent.ruby_role(), Some(ruby::Role::Container | ruby::Role::TextContainer)) { style.writing.mode = WritingMode::VerticalRl; }
    }
    // https://www.w3.org/TR/css-writing-modes-4/#block-flow
    if style.display == Display::Inline && style.display_alias.is_none() && style.writing.mode != parent.writing.mode
        && doc.nodes[node].namespace == Namespace::Html && !unusual(doc, node) { style.display = Display::InlineBlock; }
    style.box_around = if style.display == Display::Contents { around } else { style.display };
}

#[cfg(test)]
#[path = "css_display_tests.rs"]
mod tests;
