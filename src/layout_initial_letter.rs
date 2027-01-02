//! Large letters at the beginning of a block, which reach over several lines.
//! https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-styling
//!
//! Such a letter is laid out on its own, as a float is. Its size comes from
//! the styles alone, before anything is placed. Where it stands comes from the
//! first line of its block, and the lines beside it make room for its ink.
//!
//! The standard leaves open what an inner font size becomes, and names the
//! same scripts for two kinds of points. Here inner sizes grow with that of the
//! letter, and only ideographs, Hangul, Kana and Yi have points of their own.
use super::*;
use super::float::{EndedFloat, Float, OpenFloat};
use crate::css::{initial_letter::{resize, Lines, Points, Wrap}, DirectionScope, Justify, WritingMode};
use crate::text::Ink;
use std::collections::HashSet;
use std::sync::Arc;

/// What is known of a letter before it is placed.
pub(super) struct Initial {
    container: usize,
    lines: Lines,
    /// The height of a line of its block.
    step: f32,
    /// Its height between the two lines that it meets, and how far those are
    /// above and below the baseline of a line.
    tall: f32,
    /// The height of its box, which reaches over all lines of its depth.
    deep: f32,
    meets: [f32; 2],
    /// How far its own points are above and below its baseline. A box without
    /// text has none.
    own: Option<[f32; 2]>,
    /// The border meets the lines.
    border: bool,
    right: bool,
    /// The height of the first line of its block above the baseline.
    ascent: i32,
    /// Letters follow without a space, so the first line can come closer.
    close: bool,
    /// The space between it and the line, if it stands on the first one.
    gap: i32,
    /// How much wider its ink is than its letters are along the line.
    pub(super) wider: i32,
}

#[derive(Default)]
pub(super) struct Initials {
    letters: HashMap<usize, Initial>,
    /// The blocks that begin with one.
    blocks: HashSet<usize>,
}

impl Initials {
    pub(super) fn none(&self) -> bool { self.letters.is_empty() }

    pub(super) fn holds(&self, node: usize) -> bool { !self.none() && self.letters.contains_key(&node) }

    pub(super) fn begins(&self, block: usize) -> bool { self.blocks.contains(&block) }

    /// How much more room the letter takes than its text.
    pub(super) fn wider(&self, node: usize) -> i32 { if self.none() { 0 } else { self.letters.get(&node).map_or(0, |letter| letter.wider.saturating_add(letter.gap)) } }
}

/// The scripts whose letters fill a square.
fn square(character: char) -> bool {
    matches!(crate::font_shaping::script(character).as_ref(), Some(b"hani" | b"hang" | b"hira" | b"kana" | b"yiii"))
}

impl Engine<'_> {
    /// Find the letters of the page and give them their sizes.
    pub(super) fn find_initials(&mut self) {
        let found: Vec<(usize, usize)> = (0..self.doc.nodes.len().min(self.styles.len()))
            .filter(|&node| self.styles[node].initial.lines.is_some() && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }))
            .filter_map(|node| self.begins_block(node).map(|container| (node, container))).collect();
        for (node, container) in found {
            let Some(letter) = self.sized_letter(node, container) else { continue };
            self.initials.blocks.insert(container);
            self.initials.letters.insert(node, letter);
        }
    }

    /// The block whose first line begins with this element, if it can be a
    /// letter there.
    fn begins_block(&self, node: usize) -> Option<usize> {
        let style = &self.styles[node];
        if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { return None; }
        let tag = self.html_tag(node);
        if style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) || style.skip_contents || tag == "br"
            || style.ruby_role().is_some() || !(style.display == Display::Inline || style.display.atomic_inline()) { return None; }
        let mut child = node;
        loop {
            let parent = self.parents[child]?;
            if self.layout_children(parent).iter().take_while(|&&before| before != child).any(|&before| !self.takes_no_room(before)) { return None; }
            let around = &self.styles[parent];
            if matches!(around.display, Display::Inline | Display::Contents) {
                if around.initial.lines.is_some() && around.display == Display::Inline || around.ruby_role().is_some() { return None; }
                child = parent;
                continue;
            }
            // Lines that grow towards their upper side have no rule for it.
            let holds = matches!(around.display, Display::Block | Display::InlineBlock | Display::TableCell) && !around.ruby_block()
                && forms::kind(self.doc, parent).is_none() && around.writing.mode != WritingMode::VerticalLr && self.parents[parent].is_some();
            return holds.then_some(parent);
        }
    }

    /// Whether a node before a letter leaves the beginning of the line free.
    fn takes_no_room(&self, node: usize) -> bool {
        let style = &self.styles[node];
        match &self.doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => style.display == Display::None || text.is_empty() || !line_breaks::keeps_spaces(style.white_space) && text.chars().all(crate::text_breaks::blank),
            NodeKind::Element { .. } => style.display == Display::None || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed),
            _ => true,
        }
    }

    /// The elements and the texts of a letter that are in its lines.
    /// Say as well whether it holds anything that is seen.
    fn inside_letter(&self, node: usize) -> (Vec<usize>, bool) {
        let (mut found, mut steps, mut seen) = (Vec::new(), vec![node], false);
        while let Some(at) = steps.pop() {
            let style = &self.styles[at];
            if style.display == Display::None { continue; }
            if at != node && !matches!(style.display, Display::Inline | Display::Contents) && matches!(self.doc.nodes[at].kind, NodeKind::Element { .. }) { seen = true; continue; }
            seen |= match &self.doc.nodes[at].kind {
                NodeKind::Text(text) | NodeKind::Cdata(text) => !text.chars().all(char::is_whitespace),
                NodeKind::Element { .. } => style.display.atomic_inline() || self.replaced(at, self.html_tag(at)),
                _ => false,
            };
            found.push(at);
            steps.extend(self.layout_children(at).iter().rev());
        }
        (found, seen)
    }

    /// The letters behind a node on its line, until one is found that counts.
    fn letter_behind(&self, node: usize, container: usize) -> Option<char> {
        let mut child = node;
        loop {
            let parent = self.parents[child]?;
            let children = self.layout_children(parent);
            let place = children.iter().position(|&at| at == child)?;
            let mut steps: Vec<usize> = children[place + 1..].iter().rev().copied().collect();
            while let Some(at) = steps.pop() {
                let style = &self.styles[at];
                match &self.doc.nodes[at].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => if let Some(first) = text.chars().next().filter(|_| style.display != Display::None) { return Some(first); },
                    NodeKind::Element { .. } => {
                        let tag = self.html_tag(at);
                        if self.takes_no_room(at) { continue; }
                        if !matches!(style.display, Display::Inline | Display::Contents) || tag == "br" || self.replaced(at, tag) { return None; }
                        steps.extend(self.layout_children(at).iter().rev());
                    }
                    _ => {}
                }
            }
            if parent == container { return None; }
            child = parent;
        }
    }

    /// The four heights of a font for these lines, and the one that `points`
    /// names, above and below the baseline that the lines have.
    fn heights(&self, style: &Style, character: Option<char>, points: Points) -> [f32; 2] {
        if points == Points::Leading { let (ascent, descent) = self.line_metrics(style); return [ascent as f32, descent as f32]; }
        let central = self.central(style) as f32;
        let [capital, over, under, hanging] = self.font_spec(style).map_or_else(|| {
            let letter = (GLYPH_HEIGHT * self.scale(style)) as f32;
            [letter, letter, 0.0, letter]
        }, |font| font.initial_heights(character));
        if points == Points::Ideographic && style.writing.mode.typographic() && style.writing.orientation != css::TextOrientation::Sideways {
            // Upright signs stand with their middle on the line.
            return [(over + under) / 2.0; 2];
        }
        match points {
            Points::Ideographic => [over - central, under + central],
            Points::Hanging => [hanging - central, central],
            _ => [capital - central, central],
        }
    }

    /// The size of a letter, which needs no layout. Its style becomes that of
    /// a float.
    /// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-box-font-size
    #[inline(never)]
    fn sized_letter(&mut self, node: usize, container: usize) -> Option<Initial> {
        let style = self.styles[node].clone();
        let around = self.styles[container].clone();
        let lines = style.initial.lines?;
        let (inside, seen) = self.inside_letter(node);
        if !seen { return None; }
        if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { return None; }
        let tag = self.html_tag(node);
        let box_alone = style.display.atomic_inline() || self.replaced(node, tag);
        let letters: String = if box_alone { String::new() } else {
            inside.iter().filter_map(|&at| match &self.doc.nodes[at].kind { NodeKind::Text(text) | NodeKind::Cdata(text) => Some(text.to_string()), _ => None }).collect()
        };
        let behind = self.letter_behind(node, container);
        // The letter stands at the beginning of the line, whatever direction
        // the text around it has.
        let (mut scope, mut inside_scope) = (node, style.direction_scope);
        while inside_scope == DirectionScope::Normal {
            let Some(outer) = self.parents[scope].filter(|&outer| outer != container) else { break };
            (scope, inside_scope) = (outer, self.styles[outer].direction_scope);
        }
        let own_direction = match inside_scope {
            DirectionScope::Override | DirectionScope::IsolateOverride => Some(self.styles[scope].spacing_rtl),
            DirectionScope::Isolate | DirectionScope::Embed if scope != node && self.styles[scope].spacing_rtl != around.spacing_rtl => return None,
            _ if scope != node || inside_scope == DirectionScope::Normal => letters.chars().find_map(|letter| crate::bidi::strong_direction(letter).or_else(|| letter.is_ascii_digit().then_some(false))),
            DirectionScope::Embed => Some(style.spacing_rtl),
            _ => None,
        };
        let right = if around.direction_scope == DirectionScope::Plaintext { own_direction.unwrap_or(around.spacing_rtl) } else { around.spacing_rtl };
        if own_direction.is_some_and(|own| own != right) { return None; }
        let points = style.initial.points();
        let meets = self.heights(&around, None, points);
        let step = self.line_height(&around) as f32;
        let tall = ((lines.size - 1.0) * step + meets[0] + meets[1]).clamp(1.0, MAX_HEIGHT as f32);
        let deep = tall.max((lines.sink - 1) as f32 * step + meets[0] + meets[1]).min(MAX_HEIGHT as f32);
        let deep = if lines.size < lines.sink as f32 { deep } else { tall };
        let (ascent, _) = self.line_metrics(&around);
        let border = style.initial.border;
        let edges = {
            let (padding, border) = (self.edges(style.padding.clone(), 0, &style, false), self.border(&style, 0));
            (padding[0] + padding[2] + border[0] + border[2]) as f32
        };
        let mut own = None;
        let mut used = Style::clone(&style);
        used.float = if right { css::FloatSide::Right } else { css::FloatSide::Left };
        used.clear = css::FloatSide::None;
        if box_alone {
            if used.height == Length::Auto {
                let content = if border { (deep - edges).max(0.0) } else { deep };
                used.height = Length::Px((content + if used.border_box { edges } else { 0.0 }) / self.zoom);
            }
        } else {
            let first = letters.chars().find(|letter| !letter.is_whitespace());
            let kind = if letters.chars().any(square) { Points::Ideographic } else { Points::Alphabetic };
            let usual = self.heights(&style, first, kind);
            let wanted = if border { (tall - edges).max(1.0) } else { tall };
            let size = (style.font_size * wanted / (usual[0] + usual[1]).max(0.01)).clamp(1.0 / self.zoom, 10_000.0);
            let grown = size / style.font_size.max(0.01);
            let pitch = Length::Px((lines.sink as f32 * step).max(tall).min(MAX_HEIGHT as f32) / self.zoom);
            for &at in &inside {
                let inner = Arc::make_mut(&mut self.styles[at]);
                resize(inner, inner.font_size * grown);
                inner.line_height = LineHeight::Length(pitch.clone());
            }
            resize(&mut used, size);
            used.line_height = LineHeight::Length(pitch);
            used.display = Display::Block;
            if used.width == Length::Auto { (used.align, used.align_end) = (if right { Align::Right } else { Align::Left }, None); }
            used.text_indent = Default::default();
            own = Some(self.heights(&used, first, kind));
        }
        let wider = if box_alone { 0 } else { self.wider_ink(node, &inside, &used) };
        let space = behind.is_some_and(|letter| matches!(letter, ' ' | '\t' | '\n' | '\r' | '\u{c}'));
        let gap = if space && lines.sink == 1 && !line_breaks::keeps_spaces(around.white_space) { self.text_width(" ", &around) } else { 0 };
        self.styles[node] = Arc::new(used);
        Some(Initial { container, lines, step, tall, deep, meets, own, border, right, ascent, close: behind.is_some_and(|letter| !crate::javascript::regexp::in_categories(letter, &["Zs"]) && !space), gap, wider })
    }

    /// The ink of a letter reaches over its end, or ends before it. Only a
    /// letter without other boxes inside is measured before it is placed.
    fn wider_ink(&self, node: usize, inside: &[usize], used: &Style) -> i32 {
        let texts: Vec<usize> = inside.iter().copied().filter(|&at| matches!(self.doc.nodes[at].kind, NodeKind::Text(_) | NodeKind::Cdata(_))).collect();
        let &[text] = &texts[..] else { return 0 };
        if inside.iter().any(|&at| at != node && matches!(self.doc.nodes[at].kind, NodeKind::Element { .. }) && self.content_edges(at, &self.styles[at], 0) != [0; 2]) { return 0; }
        let (NodeKind::Text(letters) | NodeKind::Cdata(letters)) = &self.doc.nodes[text].kind else { return 0 };
        let Some(shape) = self.font_spec(&self.styles[text]).map(|font| font.with_right_to_left(used.spacing_rtl).shape(letters.trim())) else { return 0 };
        let Some([left, right]) = shape.ink().sides() else { return 0 };
        let [start, end] = if used.spacing_rtl { [shape.width() - right, left] } else { [left, shape.width() - right] };
        if self.content_edges(node, used, 0)[0] == 0 { -end } else { -end - start }
    }

    /// Place the letter that has just been laid out.
    /// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-position
    #[inline(never)]
    pub(super) fn close_letter(&mut self, index: usize, open: Box<OpenFloat>) {
        let EndedFloat { style: used, margin, sized, width, height, span } = self.end_float_flow(index, open);
        let Some(letter) = self.initials.letters.get(&index) else { return };
        let Initial { lines, step, tall, deep, meets, own, border: border_meets, right, ascent, close, gap, .. } = *letter;
        let available = (self.flow.right - self.flow.left).max(1);
        let padding = self.edges(used.padding.clone(), available, &used, false);
        let border = self.border(&used, available);
        let edge: [i32; 4] = std::array::from_fn(|side| padding[side] + border[side]);
        // The ink and the last baseline, in the place where it is now.
        let (mut ink, mut before) = (Ink::default(), None::<[i32; 4]>);
        let last = self.atoms[span.start.atoms..span.end.atoms].iter().map(|atom| atom.line).max();
        let mut baseline = None;
        for atom in &self.atoms[span.start.atoms..span.end.atoms] {
            let mut own = Ink::default();
            if Some(atom.line) == last && atom.context == Some(index) { baseline = baseline.max(Some(atom.y + atom.ascent)); }
            match atom.kind {
                AtomKind::Text(run) => {
                    let run = &self.leaves.runs[run];
                    match &run.shaped {
                        Some(shape) => own.join(&shape.ink(), [run.x, run.y]),
                        None => {
                            let end = run.text.trim_end().chars().count() as i32 * GLYPH_ADVANCE * run.scale - run.scale;
                            if end > 0 { for row in 0..GLYPH_HEIGHT * run.scale { own.add(run.y + row, [run.x, run.x + end]); } }
                        }
                    }
                }
                _ => for row in 0..atom.height.min(MAX_HEIGHT) { own.add(atom.y + row, [atom.x, atom.x + atom.width]); },
            }
            if Some(atom.line) == last { ink.join(&own, [0; 2]); continue; }
            let Some([left, right]) = own.sides() else { continue };
            let found = [left, own.top, right, own.bottom()];
            before = Some(before.map_or(found, |old| [old[0].min(found[0]), old[1].min(found[1]), old[2].max(found[2]), old[3].max(found[3])]));
        }
        let y = self.flow.y;
        let line = y.saturating_add(ascent) as f32;
        // The point that the letter has to meet, and whether it is below.
        let under = lines.size >= lines.sink as f32;
        let meets = if under { (line + meets[1] + (lines.sink - 1) as f32 * step).min(2.0 * MAX_HEIGHT as f32) } else { line - meets[0] };
        let (mut outer, mut dy);
        if let (Some(own), Some(baseline)) = (own, baseline) {
            let sides = ink.sides().into_iter().chain(before.map(|edges| [edges[0], edges[2]])).reduce(|one, other| [one[0].min(other[0]), one[1].max(other[1])]);
            let low = baseline as f32 + own[1];
            let high = low - tall + if border_meets { (edge[0] + edge[2]) as f32 } else { 0.0 };
            let (mut top, mut bottom) = (high.round() as i32, (low + deep - tall).round() as i32);
            if edge[0] != 0 { top = top.min(if ink.rows.is_empty() { top } else { ink.top }); }
            if !ink.rows.is_empty() { bottom = bottom.max(ink.bottom()); }
            if let Some(edges) = before { top = top.saturating_sub((baseline - edges[3]).max(0)).min(edges[1]); }
            let Some(id) = self.boxes.principal(index) else { return };
            let record = self.boxes.record_mut(id);
            let (mut left, mut wide) = (record.x + edge[3], record.width);
            if used.width == Length::Auto { if let Some([first, end]) = sides { (left, wide) = (first, end - first); } }
            let definite = record.definite_height.then_some(record.height);
            let wide = self.constrained(wide, used.min_width.clone(), used.max_width.clone(), Some(available), &used, edge[1] + edge[3]);
            let high = self.constrained(definite.unwrap_or(bottom - top), used.min_height.clone(), used.max_height.clone(), None, &used, edge[0] + edge[2]);
            let record = self.boxes.record_mut(id);
            let origin = [record.x + edge[3], record.x + edge[3] + record.width];
            (record.x, record.width) = (left - edge[3], wide);
            (record.y, record.height, record.natural_height) = (top - edge[0], high, high);
            outer = [left - edge[3], top - edge[0], left + wide + edge[1], top + high + edge[2]];
            // Without edges the letter stands where it would in any line.
            if used.width == Length::Auto && edge[1] + edge[3] == 0 { if right { outer[2] = origin[1]; } else { outer[0] = origin[0]; } }
            dy = if border_meets { meets - if under { outer[3] } else { outer[1] } as f32 } else { meets - if under { low } else { low - tall } };
        } else {
            let [left, right] = sized.map_or([0, width], |edges| {
                self.atoms[span.start.atoms..].last().map_or([0; 2], |atom| match atom.kind {
                    AtomKind::Image { .. } => [atom.x - edges[0], atom.x + atom.width + edges[1]],
                    _ => [atom.x, atom.x + atom.width],
                })
            });
            let box_of = self.boxes.principal(index).map(|id| { let record = &self.boxes.at(id).record; [record.y, record.outer_height()] });
            let [top, high] = box_of.unwrap_or([0, height]);
            outer = [left, top, right, top + high];
            let inner = if border_meets { [0; 2] } else { [edge[0], edge[2]] };
            dy = meets - if under { outer[3] - inner[1] } else { outer[1] + inner[0] } as f32;
        }
        dy = dy.round();
        for (side, size) in [(0, -margin[3]), (1, -margin[0]), (2, margin[1]), (3, margin[2])] { outer[side] += size; }
        if right { outer[0] -= gap; } else { outer[2] += gap; }
        // It does not begin above its block, so the line moves down instead.
        let mut top = outer[1].saturating_add(dy as i32);
        let lower = (y - top).max(0);
        (dy, top) = (dy + lower as f32, top + lower);
        self.flow.y = y.saturating_add(lower).min(MAX_HEIGHT);
        let size = [outer[2] - outer[0], outer[3] - outer[1]];
        let rows = self.rows_beside(&used, &ink, outer, [margin[1] + edge[1], margin[3] + edge[3]], before.is_some(), right, close, (step, self.flow.y - top));
        let (size, rows) = match used.initial.wrap {
            Wrap::Grid => (self.on_grid(size, letter_container(&self.initials, index), &used, right, &mut outer), rows),
            _ => (size, rows),
        };
        self.used_margins.insert(index, margin);
        self.floated = true;
        // The line does not begin with its indentation again.
        let indent = self.flow.x.saturating_sub(self.flow.line_left());
        self.flow.x = self.flow.x.saturating_sub(indent);
        self.move_span(span, if right { -outer[0] } else { indent - outer[0] }, (dy as i32).saturating_add(-top));
        let float = Float::letter(span, [size[0] + indent, size[1]], [self.flow.left, self.flow.right], right, rows.into_iter().map(|row| row.map_or(0, |row| row + indent)).collect());
        let moved = self.stand_letter(float, top);
        self.flow.y = self.flow.y.saturating_add(moved).min(MAX_HEIGHT);
        self.narrow();
        self.last_inline_unforced = Some((index, true));
    }

    /// How far each row of the lines beside a letter has to stay away from
    /// the edge, if not all of them end at its margin.
    /// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-wrapping
    #[allow(clippy::too_many_arguments)]
    fn rows_beside(&self, used: &Style, ink: &Ink, outer: [i32; 4], after: [i32; 2], several: bool, right: bool, close: bool, (step, first): (f32, i32)) -> Vec<Option<i32>> {
        let whole = outer[2] - outer[0];
        let line = first.saturating_add(step.round() as i32);
        // In upright lines the shape is not followed.
        let wrap = match &used.initial.wrap {
            Wrap::First | Wrap::Length(_) if !close => &Wrap::None,
            wrap => wrap,
        };
        let moved = if let Wrap::Length(length) = wrap { self.length(length.clone(), whole, used).unwrap_or(0) } else { 0 };
        if matches!(wrap, Wrap::None | Wrap::Grid) && !several { return Vec::new(); }
        let shape = |row: i32| {
            let edges = ink.rows.get(usize::try_from(row + outer[1] - ink.top).ok()?).copied().flatten()?;
            Some(if right { outer[2] - edges[0] + after[1] } else { edges[1] + after[0] - outer[0] }.clamp(0, whole))
        };
        let narrow = ink.sides().map_or(whole, |edges| if right { outer[2] - edges[0] + after[1] } else { edges[1] + after[0] - outer[0] }.clamp(0, whole));
        (0..(outer[3] - outer[1]).clamp(0, MAX_HEIGHT)).map(|row| match wrap {
            Wrap::All => shape(row),
            Wrap::First if row < line => shape(row),
            Wrap::Length(_) if row < line => Some((narrow + moved).max(0)),
            _ => Some(if several { narrow } else { whole }),
        }).collect()
    }

    /// Widen the room of a letter to a number of whole signs of the block.
    fn on_grid(&self, size: [i32; 2], container: usize, used: &Style, right: bool, outer: &mut [i32; 4]) -> [i32; 2] {
        let style = &self.styles[container];
        let sign = self.font_spec(style).map_or((style.font_size * self.zoom).round() as i32, |font| font.ideograph()).saturating_add(self.letter_spacing(style)).max(1);
        let wide = size[0].max(0).saturating_add(sign - 1) / sign * sign;
        let before = match used.justify_self { Justify::Center => (wide - size[0]) / 2, Justify::End => wide - size[0], _ => 0 };
        if right { outer[2] += before; outer[0] = outer[2] - wide; } else { outer[0] -= before; outer[2] = outer[0] + wide; }
        [wide, size[1]]
    }
}

fn letter_container(initials: &Initials, node: usize) -> usize { initials.letters.get(&node).map_or(node, |letter| letter.container) }

#[cfg(test)]
#[path = "layout_initial_letter_tests.rs"]
mod tests;
