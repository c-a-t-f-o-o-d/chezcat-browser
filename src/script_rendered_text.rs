//! The text of an element as the page shows it, for `innerText` and `outerText`.
//! https://html.spec.whatwg.org/multipage/dom.html#the-innertext-idl-attribute
use super::*;
use crate::css::{Case, ComputedProperties, FloatSide, Position, TextTransform};
use crate::font_shaping::capitals::Tongue;
use crate::html::Namespace;
use crate::text::transform::{changed, Part};
use std::collections::VecDeque;
use std::ops::Range;

/// What the white space rules see of a character, or of what is between texts.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Text whose spaces and line ends collapse.
    Collapse,
    /// Text that keeps the ends of its lines only.
    Lines,
    /// Text that keeps all.
    Keep,
    /// A picture, a control or another box in the line.
    Box,
    /// The edge of a block, or a `br` element.
    End,
}

#[derive(Clone, Copy)]
struct Unit {
    character: char,
    /// A surrogate without its other half, which no character stands for.
    half: u16,
    kind: Kind,
    dropped: bool,
}

impl Unit {
    const END: Self = Self { character: '\n', half: 0, kind: Kind::End, dropped: false };
    const BOX: Self = Self { character: '\u{fffc}', half: 0, kind: Kind::Box, dropped: false };

    fn text(self) -> bool { matches!(self.kind, Kind::Collapse | Kind::Lines | Kind::Keep) }
    fn collapsible(self) -> bool {
        matches!(self.character, ' ' | '\t' | '\n') && (self.kind == Kind::Collapse || self.kind == Kind::Lines && self.character != '\n')
    }
    /// Whether a line ends here.
    fn ends_line(self) -> bool { self.kind == Kind::End || self.text() && self.character == '\n' }
}

/// The units of a text. A carriage return is like a space.
fn units(text: &DomString, kind: Kind) -> impl Iterator<Item = Unit> + '_ {
    char::decode_utf16(text.code_units()).map(move |decoded| {
        let (character, half) = decoded.map_or_else(|error| (char::REPLACEMENT_CHARACTER, error.unpaired_surrogate()), |character| (character, 0));
        Unit { character: if character == '\r' { ' ' } else { character }, half, kind, dropped: false }
    })
}

/// The style that the texts in an element have.
#[derive(Clone, Copy)]
struct Look { element: usize, visible: bool, kind: Kind, change: TextTransform }

/// What the text nodes in an element are.
#[derive(Clone, Copy, PartialEq)]
enum Content {
    /// Text in the lines of a block.
    Lines,
    /// Each text has a box of its own, if it is not only white space.
    Items,
    /// Text makes no box: there are only options, or only drawings.
    Options,
    Drawings,
}

/// The text of a node, and where it is in the lines.
struct Piece { look: Look, lines: usize, range: Range<usize> }

enum Item {
    Piece(usize),
    Text(char),
    /// At least so many line ends between the texts around it.
    Breaks(u8),
}

enum Step { Enter(usize, Look, Content, usize), Put(Item), End(usize) }

/// The texts of each box that has lines of its own.
#[derive(Default)]
struct Found { items: Vec<Item>, pieces: Vec<Piece>, lines: Vec<Vec<Unit>>, bytes: usize }

/// The role of an element among the boxes.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    None,
    /// Without a box, but with children that can have one.
    Contents,
    Inline,
    /// A box in the line, with lines of its own.
    Atomic,
    Block,
    /// Next to the lines around it.
    Apart,
    /// Rows, cells and groups of rows.
    Table,
}

/// The computed values of an element that its text depends on.
#[derive(Clone, Copy)]
struct Own { role: Role, display: &'static str, skips: bool, look: Look }

fn svg_root(doc: &Document, node: usize) -> bool { doc.nodes[node].namespace == Namespace::Svg && tag(doc, node) == "svg" }

struct Walk<'a> {
    doc: &'a Document,
    styles: ComputedProperties,
    state: &'a mut State,
}

impl Walk<'_> {
    fn style(&self, node: usize) -> Result<Option<Own>, String> {
        const MISSING: &str = "Computed presentation unavailable within CSS cascade limits.";
        let Some(style) = self.styles.read_presentation(node).map_err(|_| MISSING)? else { return Ok(None) };
        let position = self.styles.read_position(node).map_err(|_| MISSING)?;
        let role = match style.display {
            "none" => Role::None,
            "contents" => Role::Contents,
            _ if style.float != FloatSide::None || matches!(position, Some(Position::Absolute | Position::Fixed)) => Role::Apart,
            "inline" | "inline math" => Role::Inline,
            "inline-block" | "inline-flex" | "inline-grid" | "inline-table" => Role::Atomic,
            "table-row" | "table-cell" | "table-row-group" | "table-header-group" | "table-footer-group" => Role::Table,
            _ => Role::Block,
        };
        // Lists and drawings have lines of their own, and so have options.
        let role = match role {
            Role::None | Role::Apart => role,
            _ if self.html(node, &["option", "optgroup"]) => Role::Block,
            Role::Inline if self.html(node, &["select"]) || svg_root(self.doc, node) => Role::Atomic,
            _ => role,
        };
        let kind = match crate::css::whitespace_components(style.white_space).0 {
            "collapse" => Kind::Collapse,
            "preserve-breaks" => Kind::Lines,
            _ => Kind::Keep,
        };
        let text = style.text(crate::css::TEXT_TRANSFORM).unwrap_or_default();
        let has = |word: &str| text.split(' ').any(|own| own == word);
        let case = if has("capitalize") { Case::Capitalize } else if has("uppercase") { Case::Uppercase } else if has("lowercase") { Case::Lowercase } else { Case::Own };
        let change = TextTransform { case, wide: has("full-width"), kana: has("full-size-kana") };
        Ok(Some(Own { role, display: style.display, skips: style.skip_contents, look: Look { element: node, visible: style.visible, kind, change } }))
    }

    fn html(&self, node: usize, names: &[&str]) -> bool { self.doc.nodes[node].namespace == Namespace::Html && names.contains(&tag(self.doc, node)) }

    /// Whether an element shows something else in place of its content.
    fn replaced(&self, node: usize) -> bool {
        self.html(node, &["img", "input", "textarea", "video", "audio", "iframe", "embed", "meter", "progress"])
            || self.styles.replaced().binary_search_by_key(&node, |own| own.element).is_ok()
            || self.doc.scripting_enabled && crate::html_canvas::element(self.doc, node)
    }

    /// What the texts in an element are, or nothing if its content has no boxes.
    fn content(&self, node: usize, style: &Own, around: Content) -> Option<Content> {
        if style.skips || self.replaced(node) { return None; }
        if self.html(node, &["select", "optgroup"]) { return Some(Content::Options); }
        if self.doc.nodes[node].namespace == Namespace::Svg {
            return match tag(self.doc, node) {
                "defs" | "symbol" | "clippath" | "clipPath" | "mask" | "marker" | "pattern" | "linearGradient" | "lineargradient"
                    | "radialGradient" | "radialgradient" | "title" | "desc" | "metadata" | "script" | "style" => None,
                "text" | "foreignObject" | "foreignobject" => Some(Content::Lines),
                _ if around == Content::Lines && !svg_root(self.doc, node) => Some(Content::Lines),
                _ => Some(Content::Drawings),
            };
        }
        Some(match style.display {
            "contents" => around,
            "flex" | "inline-flex" | "grid" | "inline-grid" | "table" | "inline-table" | "table-row" | "table-row-group" | "table-header-group" | "table-footer-group" => Content::Items,
            _ => Content::Lines,
        })
    }

    /// Whether an element has a box. Nothing around it may hide it.
    fn shown(&mut self, node: usize) -> Result<Option<Own>, String> {
        let Some(own) = self.style(node)?.filter(|own| !matches!(own.role, Role::None | Role::Contents)) else { return Ok(None) };
        let option = self.html(node, &["option", "optgroup"]);
        for parent in self.doc.nodes.ancestors(node).skip(1).take_while(|&node| node != 0) {
            self.state.work(1)?;
            let Some(style) = self.style(parent)? else { return Ok(None) };
            if style.role == Role::None || style.skips || self.replaced(parent) || self.html(parent, &["select"]) && !option { return Ok(None); }
        }
        Ok(Some(own))
    }

    fn collect(&mut self, root: usize, style: &Own) -> Result<Found, String> {
        let mut found = Found { lines: vec![Vec::new()], ..Found::default() };
        let (mut cells, mut rows) = (HashMap::new(), HashMap::new());
        let Some(content) = self.content(root, style, Content::Lines) else { return Ok(found) };
        let mut steps = Vec::new();
        self.enter_children(&mut steps, root, style.look, content, 0)?;
        while let Some(step) = steps.pop() {
            self.state.work(1)?;
            let (node, look, content, lines) = match step {
                Step::Enter(node, look, content, lines) => (node, look, content, lines),
                Step::Put(item) => { found.items.push(item); continue; }
                Step::End(lines) => { found.lines[lines].push(Unit::END); continue; }
            };
            if let NodeKind::Text(text) | NodeKind::Cdata(text) = &self.doc.nodes[node].kind {
                let alone = content == Content::Items;
                if matches!(content, Content::Options | Content::Drawings)
                    || alone && text.render_projection().bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 12)) { continue; }
                found.bytes = self.room(text, found.bytes)?;
                let own = &mut found.lines[lines];
                if alone { own.push(Unit::END); }
                let begin = own.len();
                own.extend(units(text, look.kind));
                let range = begin..own.len();
                if alone { own.push(Unit::END); }
                found.pieces.push(Piece { look, lines, range });
                if look.visible { found.items.push(Item::Piece(found.pieces.len() - 1)); }
                continue;
            }
            if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { continue; }
            let Some(style) = self.style(node)? else { continue };
            let (role, look) = (style.role, style.look);
            if role == Role::None { continue; }
            if content == Content::Options && !self.html(node, &["option", "optgroup"]) {
                // Other elements in a list have no box, but options in them do.
                self.enter_children(&mut steps, node, look, content, lines)?;
                continue;
            }
            let inside = self.content(node, &style, content);
            if role == Role::Contents {
                if let Some(inside) = inside { self.enter_children(&mut steps, node, look, inside, lines)?; }
                continue;
            }
            if self.html(node, &["br"]) {
                found.lines[lines].push(Unit::END);
                if look.visible { found.items.push(Item::Text('\n')); }
                continue;
            }
            // The boxes of a formula and of a drawing are in no block.
            let drawn = crate::mathml::element(self.doc, node).is_some() && !crate::mathml::is_root(self.doc, node)
                || self.doc.nodes[node].namespace == Namespace::Svg && !svg_root(self.doc, node);
            let breaks = match role {
                _ if !look.visible || drawn => 0,
                _ if self.html(node, &["p"]) => 2,
                Role::Block | Role::Apart => 1,
                _ => 0,
            };
            if breaks > 0 {
                found.items.push(Item::Breaks(breaks));
                steps.push(Step::Put(Item::Breaks(breaks)));
            }
            if look.visible && role == Role::Table {
                let behind = match style.display {
                    "table-cell" => (self.last_cell(&mut cells, node)? != Some(node)).then_some('\t'),
                    "table-row" => (self.last_row(&mut rows, node)? != Some(node)).then_some('\n'),
                    _ => None,
                };
                if let Some(behind) = behind { steps.push(Step::Put(Item::Text(behind))); }
            }
            let own = match role {
                Role::Apart | Role::Atomic => {
                    if role == Role::Atomic { found.lines[lines].push(Unit::BOX); }
                    found.lines.push(Vec::new());
                    found.lines.len() - 1
                }
                Role::Inline if inside.is_none() => { found.lines[lines].push(Unit::BOX); lines }
                Role::Inline if !drawn => lines,
                _ => {
                    found.lines[lines].push(Unit::END);
                    steps.push(Step::End(lines));
                    lines
                }
            };
            if let Some(inside) = inside { self.enter_children(&mut steps, node, look, inside, own)?; }
        }
        Ok(found)
    }

    fn enter_children(&mut self, steps: &mut Vec<Step>, node: usize, look: Look, content: Content, lines: usize) -> Result<(), String> {
        let children = self.doc.dom_children(node);
        self.state.work(children.len())?;
        steps.extend(children.iter().rev().map(|&child| Step::Enter(child, look, content, lines)));
        Ok(())
    }

    /// Count the work for one more text, and the storage for all of them.
    fn room(&mut self, text: &DomString, held: usize) -> Result<usize, String> {
        script_text_content::deadline(self.state)?;
        let length = text.used_bytes();
        self.state.copies(length)?;
        let held = length.checked_mul(size_of::<Unit>()).and_then(|bytes| bytes.checked_add(held)).ok_or("Rendered text storage overflow.")?;
        script_text_content::available(self.state, held).map(|_| held)
    }

    fn last_cell(&mut self, known: &mut HashMap<usize, Option<usize>>, cell: usize) -> Result<Option<usize>, String> {
        let Some(row) = self.doc.nodes.parent(cell) else { return Ok(None) };
        if let Some(&last) = known.get(&row) { return Ok(last); }
        let last = self.last(row, "table-cell")?;
        known.insert(row, last);
        Ok(last)
    }

    fn last_row(&mut self, known: &mut HashMap<usize, Option<usize>>, row: usize) -> Result<Option<usize>, String> {
        let Some(mut table) = self.doc.nodes.parent(row) else { return Ok(None) };
        while let Some(style) = self.style(table)? {
            self.state.work(1)?;
            if !matches!(style.display, "contents" | "table-row-group" | "table-header-group" | "table-footer-group") { break; }
            let Some(parent) = self.doc.nodes.parent(table) else { break };
            table = parent;
        }
        if let Some(&last) = known.get(&table) { return Ok(last); }
        let last = self.last(table, "table-row")?;
        known.insert(table, last);
        Ok(last)
    }

    /// The last row of a table, or the last cell of a row, in tree order.
    fn last(&mut self, around: usize, display: &str) -> Result<Option<usize>, String> {
        let mut rest: Vec<usize> = self.doc.dom_children(around).to_vec();
        while let Some(node) = rest.pop() {
            self.state.work(1)?;
            let Some(style) = self.style(node)? else { continue };
            if style.display == display && style.role == Role::Table { return Ok(Some(node)); }
            if style.role == Role::Contents || display == "table-row" && matches!(style.display, "table-row-group" | "table-header-group" | "table-footer-group") {
                rest.extend(self.doc.dom_children(node));
            }
        }
        Ok(None)
    }

    /// What stands before or behind an element in its lines, as far as it
    /// changes the white space and, with `words`, the letters in the element.
    fn beside(&mut self, node: usize, back: bool, words: bool) -> Result<VecDeque<Unit>, String> {
        let mut found = VecDeque::new();
        let (mut content, mut space, mut child) = (false, false, node);
        while let Some(parent) = self.doc.nodes.parent(child) {
            let (children, position) = (self.doc.dom_children(parent), self.doc.nodes.position(child));
            let Some(position) = position.filter(|&position| children.get(position) == Some(&child)) else { break };
            let Some(Own { role, look, .. }) = self.style(parent)? else { break };
            let mut rest: Vec<(usize, Look)> = if back { children[..position].iter().map(|&node| (node, look)).collect() }
                else { children[position + 1..].iter().rev().map(|&node| (node, look)).collect() };
            self.state.work(rest.len())?;
            while let Some((node, look)) = rest.pop() {
                self.state.work(1)?;
                let edge = match &self.doc.nodes[node].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => {
                        self.state.copies(text.used_bytes())?;
                        let mut own: Vec<Unit> = units(text, look.kind).collect();
                        if back { own.reverse(); }
                        for unit in own {
                            if matches!(unit.character, ' ' | '\t' | '\n') { space = true; } else { content = true; }
                            if back { found.push_front(unit); } else { found.push_back(unit); }
                            if content && (space || !words) { return Ok(found); }
                        }
                        continue;
                    }
                    NodeKind::Element { .. } => {
                        let Some(style) = self.style(node)? else { continue };
                        match style.role {
                            Role::None | Role::Apart => continue,
                            Role::Atomic => Unit::BOX,
                            Role::Inline if self.html(node, &["br"]) => Unit::END,
                            Role::Inline if self.content(node, &style, Content::Lines).is_none() => Unit::BOX,
                            Role::Inline | Role::Contents => {
                                let (look, children) = (style.look, self.doc.dom_children(node));
                                if back { rest.extend(children.iter().map(|&node| (node, look))); }
                                else { rest.extend(children.iter().rev().map(|&node| (node, look))); }
                                continue;
                            }
                            Role::Block | Role::Table => Unit::END,
                        }
                    }
                    _ => continue,
                };
                if back { found.push_front(edge); } else { found.push_back(edge); }
                return Ok(found);
            }
            if !matches!(role, Role::Inline | Role::Contents) { break; }
            child = parent;
        }
        if back { found.push_front(Unit::END); } else { found.push_back(Unit::END); }
        Ok(found)
    }

    /// The language that the letters of an element follow.
    fn tongue(&mut self, known: &mut HashMap<usize, Tongue>, element: usize) -> Result<Tongue, String> {
        if let Some(&tongue) = known.get(&element) { return Ok(tongue); }
        let mut named = None;
        for node in self.doc.nodes.ancestors(element) {
            self.state.work(1)?;
            let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { continue };
            let xml = attrs.iter().find(|attr| attr.name.matches(Some("http://www.w3.org/XML/1998/namespace"), "lang")).map(|attr| attr.value.render_projection());
            if let Some(name) = xml.or_else(|| self.doc.attr(node, "lang")) { named = Some(name); break; }
        }
        let name = match named {
            Some(name) => name,
            None => { self.state.work(self.doc.nodes.len())?; crate::css::facts::default_language(self.doc) }
        };
        let tongue = Tongue::of(crate::text_language::system(name));
        known.insert(element, tongue);
        Ok(tongue)
    }

    /// The letters that the page shows for the texts of one box.
    fn letters(&mut self, known: &mut HashMap<usize, Tongue>, units: &mut [Unit], pieces: &[&Piece], start: usize) -> Result<Vec<Vec<u16>>, String> {
        collapse(units);
        let mut shown: Vec<Vec<u16>> = Vec::with_capacity(pieces.len());
        let put = |out: &mut Vec<u16>, character: char, source: Unit| {
            if source.half != 0 && character == source.character { out.push(source.half); } else { out.extend_from_slice(character.encode_utf16(&mut [0; 2])); }
        };
        let range = |piece: &Piece| piece.range.start + start..piece.range.end + start;
        if pieces.iter().all(|piece| piece.look.change == TextTransform::NONE) {
            for piece in pieces {
                let mut own = Vec::new();
                for unit in units[range(piece)].iter().filter(|unit| !unit.dropped) { put(&mut own, unit.character, *unit); }
                shown.push(own);
            }
            return Ok(shown);
        }
        let sources: Vec<usize> = (0..units.len()).filter(|&at| !units[at].dropped).collect();
        let text: Vec<char> = sources.iter().map(|&at| units[at].character).collect();
        let place = |at: usize| sources.partition_point(|&source| source < at);
        let mut parts = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let own = range(piece);
            parts.push(Part {
                range: place(own.start)..place(own.end), change: piece.look.change, tongue: self.tongue(known, piece.look.element)?,
                spaces: piece.look.kind == Kind::Keep, digits: 0,
            });
        }
        let letters = changed(&text, &parts);
        self.state.copies(letters.len().saturating_mul(size_of::<(char, usize)>()))?;
        let mut next = 0;
        for part in &parts {
            let mut own = Vec::new();
            while let Some(&(letter, at)) = letters.get(next).filter(|letter| letter.1 < part.range.end) {
                put(&mut own, letter, units[sources[at]]);
                next += 1;
            }
            shown.push(own);
        }
        Ok(shown)
    }
}

/// Drop the spaces that the page leaves out. A line that only wraps keeps the
/// space at its end.
fn collapse(units: &mut [Unit]) {
    let (mut at, mut before) = (0, None::<Unit>);
    while at < units.len() {
        if !units[at].collapsible() { before = Some(units[at]); at += 1; continue; }
        let (begin, mut line) = (at, false);
        while let Some(unit) = units.get(at).filter(|unit| unit.collapsible()) { line |= unit.character == '\n'; at += 1; }
        let after = units.get(at).copied();
        let edge = |unit: Option<Unit>| unit.is_none_or(Unit::ends_line);
        let joins = line && before.zip(after).is_some_and(|(before, after)| before.text() && after.text() && unbroken(before.character, after.character));
        let all = edge(before) || edge(after) || joins;
        for unit in &mut units[begin + usize::from(!all)..at] { unit.dropped = true; }
        if !all { units[begin].character = ' '; }
    }
}

/// Whether two lines of the source belong together without a space.
/// https://www.w3.org/TR/css-text-4/#line-break-transform
fn unbroken(before: char, after: char) -> bool {
    const ZERO: char = '\u{200b}';
    before == ZERO || after == ZERO || crate::text_breaks::unspaced(before) && crate::text_breaks::unspaced(after)
}

impl Bridge<'_> {
    /// Whether a text takes the place of the texts `old` in an element and no
    /// element gets another style by that. Selectors can ask whether an
    /// element is empty, and which way its text goes. The text of some
    /// elements is a style sheet or the state of a control.
    pub(super) fn only_text_changes(&self, parent: usize, old: &[usize], new: &DomString) -> bool {
        let filled = |text: &DomString| (!text.is_empty(), !text.trim().is_empty());
        let mut before = (false, false);
        for &node in old {
            let NodeKind::Text(text) = &self.doc.nodes[node].kind else { return false };
            let own = filled(text);
            before = (before.0 || own.0, before.1 || own.1);
        }
        before == filled(new) && self.doc.nodes[parent].namespace == Namespace::Html
            && !matches!(tag(self.doc, parent), "style" | "script" | "title" | "option" | "optgroup" | "select" | "textarea" | "template")
            && !self.doc.nodes.ancestors(parent).any(|node| tag(self.doc, node) == "bdi" || self.doc.attr(node, "dir").is_some())
    }

    /// https://html.spec.whatwg.org/multipage/dom.html#get-the-text-steps
    pub(super) fn rendered_text(&mut self, object: u32) -> Result<Value, String> {
        if self.inert_node_type(object).is_some() { return self.inert_get(object, "textContent"); }
        let node = self.dom_node(object)?;
        self.state.rebuild(self.doc)?;
        if !self.doc.nodes.connected(node) { return self.text_content(node).map(Self::dom_string_owned); }
        let Some(geometry) = self.state.geometry.as_mut() else { return self.text_content(node).map(Self::dom_string_owned) };
        let styles = geometry.element_styles(self.doc, self.forms, &mut self.state.host_work, &mut self.state.copy_work)?;
        let mut walk = Walk { doc: self.doc, styles, state: self.state };
        let Some(style) = walk.shown(node)? else { return self.text_content(node).map(Self::dom_string_owned) };
        let mut found = walk.collect(node, &style)?;
        // Nothing around a text without spaces at its ends changes it.
        let words = found.pieces.iter().any(|piece| piece.look.change != TextTransform::NONE);
        let surrounded = style.role == Role::Inline && found.pieces.iter().any(|piece| piece.lines == 0 && !piece.range.is_empty());
        let (before, after) = if surrounded { (walk.beside(node, true, words)?, walk.beside(node, false, words)?) }
            else { (VecDeque::from([Unit::END]), VecDeque::from([Unit::END])) };
        let start = before.len();
        let own = std::mem::take(&mut found.lines[0]);
        found.lines[0] = before.into_iter().chain(own).chain(after).collect();
        let mut of_lines: Vec<Vec<usize>> = vec![Vec::new(); found.lines.len()];
        for (index, piece) in found.pieces.iter().enumerate() { of_lines[piece.lines].push(index); }
        let mut shown: Vec<Vec<u16>> = vec![Vec::new(); found.pieces.len()];
        let mut known = HashMap::new();
        for (index, (units, own)) in found.lines.iter_mut().zip(&of_lines).enumerate() {
            if own.is_empty() { continue; }
            script_text_content::deadline(walk.state)?;
            let pieces: Vec<&Piece> = own.iter().map(|&piece| &found.pieces[piece]).collect();
            let letters = walk.letters(&mut known, units, &pieces, if index == 0 { start } else { 0 })?;
            for (&piece, letters) in own.iter().zip(letters) { shown[piece] = letters; }
        }
        let (mut text, mut breaks) = (Vec::new(), 0);
        for item in &found.items {
            let mut single = [0];
            let own: &[u16] = match item {
                Item::Breaks(count) => { breaks = breaks.max(*count); continue; }
                Item::Text(character) => character.encode_utf16(&mut single),
                Item::Piece(piece) => &shown[*piece],
            };
            if own.is_empty() { continue; }
            if !text.is_empty() { text.extend(std::iter::repeat_n(10, breaks.into())); }
            breaks = 0;
            text.extend_from_slice(own);
        }
        let bytes = text.len().saturating_mul(3);
        self.state.copies(bytes)?;
        let allowance = script_text_content::available(self.state, bytes)?.min(self.state.limits.host.string_bytes);
        DomString::from_units(&text, allowance).map(Self::dom_string_owned)
    }
}
