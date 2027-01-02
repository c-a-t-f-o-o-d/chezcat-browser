//! Widths of words, spaces and tabs, and how far a word can be broken.
use super::*;
use crate::text_breaks::{Break, SOFT_HYPHEN};

impl Engine<'_> {
    pub(super) fn text_width(&self, text: &str, style: &Style) -> i32 {
        self.font_spec(style).map_or_else(
            || {
                (text.chars().filter(|&character| character != SOFT_HYPHEN).count().min(MAX_TEXT_WIDTH as usize) as i32)
                    .saturating_mul(GLYPH_ADVANCE * self.scale(style))
            },
            |font| font.measure(text),
        )
    }

    pub(super) fn space_width(&self, style: &Style) -> i32 {
        self.text_width(" ", style).max(1)
    }

    pub(super) fn letter_spacing(&self, style: &Style) -> i32 {
        if style.letter_spacing == Length::Px(0.0) { 0 } else { self.length(style.letter_spacing.clone(), 0, style).unwrap_or(0) }
    }

    /// What a text asks for before it.
    pub(super) fn first_edge(&self, text: &str, style: &Style) -> Option<Edge> {
        crate::text_letter_spacing::first(text.chars()).map(|side| Edge { side, room: self.letter_spacing(style) })
    }

    /// What a text asks for after it.
    pub(super) fn last_edge(&self, text: impl DoubleEndedIterator<Item = char>, style: &Style) -> Option<Edge> {
        crate::text_letter_spacing::last(text).map(|side| Edge { side, room: self.letter_spacing(style) })
    }

    pub(super) fn previous_edge(&self) -> Option<Edge> {
        let mut previous = self.flow.atoms.last().copied()?;
        if matches!(self.atoms[previous].kind, AtomKind::Text(run) if self.leaves.runs[run].text.is_empty()) {
            previous = self.flow.empty_inline_predecessor?;
        }
        let AtomKind::Text(run) = self.atoms[previous].kind else { return None; };
        let mut run = &self.leaves.runs[run];
        if run.text.chars().all(crate::text::unseen) {
            // Text that nobody sees does not stand between two letters.
            let before = self.flow.atoms.iter().rev().skip_while(|&&atom| atom != previous).skip(1).take(16);
            run = before.map_while(|&atom| match self.atoms[atom].kind { AtomKind::Text(run) => Some(&self.leaves.runs[run]), _ => None })
                .find(|run| !run.text.chars().all(crate::text::unseen))?;
        }
        self.last_edge(run.text.chars(), &self.styles[run.node])
    }

    pub(super) fn letter_boundary(&self, text: &str, style: &Style) -> i32 {
        Edge::between(self.flow.letter_after_space.or_else(|| self.previous_edge()), self.first_edge(text, style))
    }

    pub(super) fn spaced_shape(&self, text: &str, style: &Style, word: i32) -> Option<Shape> {
        self.shape_from(text, style, word, self.places_right_to_left(), self.text_joined(text))
    }

    /// Shape text of one direction with its word and letter spacing. `joined`
    /// tells whether letters before and after it join to it.
    pub(super) fn shape_from(&self, text: &str, style: &Style, word: i32, rtl: bool, joined: [bool; 2]) -> Option<Shape> {
        let letter = self.letter_spacing(style);
        let font = self.font_spec(style);
        // Without any font so far, the page can still bring its own.
        let waits = if font.is_none() { self.fonts.want(&style.font_families, &style.wanted_font(), text) } else { Default::default() };
        font.map(|font| font.with_right_to_left(rtl).shape_joined(text, joined).with_word_spacing(word))
            .or_else(|| (word != 0 || letter != 0 || !waits.is_empty() || text.contains(SOFT_HYPHEN))
                .then(|| Shape::bitmap_word_spaced(text, self.scale(style), word, style.bold, style.italic).waiting(waits)))
            .map(|shape| shape.with_letter_spacing(letter))
    }

    fn hyphen(&self, style: &Style, rtl: bool) -> Shape {
        self.font_spec(style).map_or_else(|| Shape::bitmap_word_spaced("-", self.scale(style), 0, style.bold, style.italic), |font| font.with_right_to_left(rtl).hyphen())
    }

    /// The room for the hyphen of a line that divides a word.
    pub(super) fn hyphen_width(&self, style: &Style) -> i32 {
        self.hyphen(style, false).width().saturating_add(self.letter_spacing(style))
    }

    /// Show the soft hyphen at the end of the line, which ends there.
    pub(super) fn show_hyphen(&mut self) {
        let Some(index) = self.previous_content() else { return };
        let AtomKind::Text(run) = self.atoms[index].kind else { return };
        let style = self.styles[self.leaves.runs[run].node].clone();
        if !self.leaves.runs[run].text.ends_with(SOFT_HYPHEN) || !line_breaks::manner(&style).hyphenates() { return; }
        let Some(shape) = self.leaves.runs[run].shaped.take() else { return };
        let shape = shape.with_hyphen(|rtl| self.hyphen(&style, rtl), self.letter_spacing(&style));
        let run = &mut self.leaves.runs[run];
        let width = shape.width().saturating_sub(run.pixel_width);
        (run.pixel_width, run.shaped) = (shape.width(), Some(shape));
        // Elements without content can stand behind it already.
        let end = self.atoms[index].x.saturating_add(self.atoms[index].width);
        self.atoms[index].width = self.atoms[index].width.saturating_add(width);
        for &after in self.flow.atoms.iter().rev().take_while(|&&after| after != index) {
            self.atoms[after].x = self.atoms[after].x.saturating_add(width);
        }
        self.boxes.shift_places(self.inline_context, end, width);
        self.flow.x = self.flow.x.saturating_add(width).clamp(-MAX_HEIGHT, MAX_HEIGHT);
    }

    /// End the line at a place that can have a soft hyphen before it.
    pub(super) fn end_line_at(&mut self, place: Break) {
        if place == Break::Hyphen { self.show_hyphen(); }
        self.wrap_line();
    }

    pub(super) fn preserved_word_spacing(&self, text: &str, style: &Style) -> i32 {
        if style.word_spacing == Length::Px(0.0) { return 0; }
        let preserved = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
        // Collapsed U0020 gaps are handled separately. Other retained word
        // separators belong to their text run in every whitespace mode.
        if text.chars().any(|c| crate::text::is_word_separator(c) && (c != ' ' || preserved)) {
            self.length(style.word_spacing.clone(), 0, style).unwrap_or(0)
        } else { 0 }
    }

    pub(super) fn collapsed_space_width(&self, style: &Style) -> i32 {
        let width = self.text_width(" ", style);
        // Preserve the base metric floor, and never add spacing to a
        // zero-advance separator. Word glyphs and tab stops retain their metrics.
        let extra = if width > 0 { self.length(style.word_spacing.clone(), 0, style).unwrap_or(0) } else { 0 };
        width.max(1).saturating_add(extra).clamp(-MAX_TEXT_WIDTH, MAX_TEXT_WIDTH)
    }

    pub(super) fn tab_space_width(&self, node: usize, style: &Style) -> i32 {
        if !matches!(style.tab_size, TabSize::Spaces(_)) { return 0; }
        // The numeric multiplier belongs to this text, while its space metric
        // comes from the nearest block container. Reuse the bounded native
        // ancestry once per text consumer, never once per tab.
        let mut ancestor = Some(node);
        for _ in 0..self.parents.len() {
            let Some(index) = ancestor else { break; };
            let Some(owner) = self.styles.get(index) else { break; };
            let item = self.parents[index].and_then(|parent| self.styles.get(parent))
                .is_some_and(|parent| parent.display.holds_items());
            // Intrinsic measurement precedes the temporary used-display
            // override for positioned/flex items. Grid items likewise own a
            // block container even when their authored display is inline.
            let blockified = item || matches!(owner.position, Position::Absolute | Position::Fixed);
            if matches!(self.doc.nodes[index].kind, NodeKind::Element { .. })
                && !owner.display.boxless()
                && (owner.display != Display::Inline || blockified) {
                return self.stop_width(owner);
            }
            ancestor = self.parents[index];
        }
        self.stop_width(style)
    }

    /// A space with the room that its block asks for between words and letters.
    fn stop_width(&self, owner: &Style) -> i32 {
        let word = if owner.word_spacing == Length::Px(0.0) { 0 } else { self.length(owner.word_spacing.clone(), 0, owner).unwrap_or(0) };
        self.space_width(owner).saturating_add(self.letter_spacing(owner)).saturating_add(word).max(0)
    }

    pub(super) fn tab_interval(&self, style: &Style, tab_space: i32) -> i32 {
        match style.tab_size {
            TabSize::Spaces(count) => (count * tab_space as f32).round().clamp(0.0, MAX_HEIGHT as f32) as i32,
            TabSize::Length(ref length) => self.length(length.clone(), 0, style).unwrap_or(0).max(0),
        }
    }

    pub(super) fn tab_metrics(&self, style: &Style, tab_space: i32) -> TabStop {
        let interval = self.tab_interval(style, tab_space);
        TabStop { interval, zero_width: if interval == 0 { 0 } else { self.text_width("0", style) } }
    }

    pub(super) fn tab_advance(&self, offset: i32, style: &Style, tab_space: i32) -> i32 {
        self.tab_metrics(style, tab_space).advance(offset)
    }

    pub(super) fn ascii_unit_minimum(&self, text: &str, style: &Style) -> i32 {
        let font = self.font_spec(style);
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        text.char_indices().map(|(i, character)| font.as_ref().map_or_else(
            || advance.saturating_add(if advance > 0 && crate::text::is_word_separator(character) { spacing } else { 0 }),
            |font| font.measure_word_spaced(&text[i..i + character.len_utf8()], spacing))).max().unwrap_or(0).clamp(0, MAX_WIDTH)
    }

    // Only ordinary, edge-free inline boxes may join this bounded preview.
    // Unsupported formatting keeps the existing placement path.
    pub(super) fn word_preview_whitespace(&self, mode: WhiteSpace) -> bool {
        match self.styles[self.current_node].white_space {
            WhiteSpace::Normal | WhiteSpace::PreLine => matches!(mode, WhiteSpace::Normal | WhiteSpace::PreLine),
            WhiteSpace::PreWrap | WhiteSpace::BreakSpaces => matches!(mode, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces),
            _ => false,
        }
    }

    pub(super) fn word_preview_inline(&self, node: usize) -> bool {
        let style = &self.styles[node];
        matches!(self.doc.nodes[node].kind, NodeKind::Element { .. })
            && self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && !self.closed_details.contains_key(&node)
            && !style.display.block_level() && !style.display.atomic_inline()
            && self.word_preview_whitespace(style.white_space)
            && {
                let available = (self.flow.right - self.flow.left).max(1);
                let padding = self.edges(style.padding.clone(), available, style, false);
                let margin = self.edges(style.margin.clone(), available, style, true);
                let border = self.border(style, available);
                [padding[1], padding[3], margin[1], margin[3], border[1], border[3]]
                    .iter().all(|edge| *edge == 0)
            }
    }

    pub(super) fn preview_ascii_fragment(&self, text: &str, style: &Style, width: &mut i32,
        previous_letter: &mut Option<Edge>, remaining: &mut usize) -> Option<()> {
        if text.len() > *remaining { return None; }
        *remaining -= text.len();
        // Match actual storage runs, including native pen restarts and the
        // letter boundary between runs. No combined string or DOM text copy.
        for chunk in word_storage_chunks(text) {
            if self.finished() { return None; }
            let letter = self.first_edge(chunk, style);
            let spacing = self.preserved_word_spacing(chunk, style);
            let shaped = self.spaced_shape(chunk, style, spacing);
            let advance = shaped.as_ref().map_or_else(
                || (chunk.chars().count() as i32).saturating_mul(self.space_width(style)), Shape::width);
            *width = width.saturating_add(Edge::between(*previous_letter, letter))
                .saturating_add(advance);
            *previous_letter = self.last_edge(chunk.chars(), style);
        }
        Some(())
    }

    /// At an existing collapsed-space opportunity, measure the supported word
    /// across text nodes before choosing its line. Emergency wrapping remains
    /// a separate policy. The sibling index avoids rescanning a wide parent's
    /// prefix for every text node.
    pub(super) fn fragmented_ascii_word_width(&self, word: &str, style: &Style) -> Option<i32> {
        if self.next_siblings.is_empty() { return None; }
        let mut width = 0;
        let mut letter = None;
        let mut remaining = crate::text::MAX_SHAPED_CHARACTERS;
        self.preview_ascii_fragment(word, style, &mut width, &mut letter, &mut remaining)?;
        self.fragmented_ascii_word_suffix_width(width, letter, remaining)
    }

    // Continue from the actual current-fragment pen width. Preserved text may
    // include spaces/tabs before that fragment; never reshape or copy them.
    pub(super) fn fragmented_ascii_word_suffix_width(&self, mut width: i32, mut letter: Option<Edge>,
        mut remaining: usize) -> Option<i32> {
        if self.next_siblings.is_empty() { return None; }
        let mut node = self.current_node;
        let mut enter = false;
        // Reuse the traversal and shaping ceilings. A refused/cancelled preview
        // never fabricates a completed suffix or changes the normal fallback.
        for _ in self.visits..limits::budget().visits {
            if self.finished() { return None; }
            if enter {
                let next_style = &self.styles[node];
                match &self.doc.nodes[node].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => {
                        if !self.word_preview_whitespace(next_style.white_space) { return None; }
                        let length = text.char_indices().take_while(|(index, character)| {
                            *index <= remaining && collapsed_word_character(*character)
                        }).map(|(index, character)| index + character.len_utf8()).last().unwrap_or(0);
                        self.preview_ascii_fragment(&text[..length], next_style,
                            &mut width, &mut letter, &mut remaining)?;
                        if length < text.len() {
                            let delimiter = text.as_bytes()[length];
                            return matches!(delimiter, b' ' | b'\t' | b'\r' | b'\n').then_some(width);
                        }
                    }
                    NodeKind::Element { .. } => {
                        let tag = self.html_tag(node);
                        let skip = next_style.display == Display::None
                            || forms::kind(self.doc, node) == Some(Kind::Hidden)
                            || next_style.float != css::FloatSide::None
                            || matches!(next_style.position, Position::Absolute | Position::Fixed)
                            || matches!(tag, "head" | "title" | "script" | "style" | "link"
                                | "meta" | "base" | "template" | "iframe" | "object" | "datalist")
                            || (tag == "noscript" && self.doc.scripting_enabled);
                        if !skip {
                            if tag == "br" || next_style.display.block_level()
                                || next_style.display.atomic_inline() || self.replaced_image(node)
                                || self.video(node) || self.canvas(node) || self.vector(node)
                                || forms::kind(self.doc, node).is_some() { return Some(width); }
                            if !self.word_preview_inline(node) { return None; }
                            if let Some(&child) = self.layout_children(node).first() {
                                node = child;
                                continue;
                            }
                        }
                    }
                    _ => {}
                }
            }
            let next = self.next_siblings[node];
            if next != usize::MAX {
                node = next;
                enter = true;
            } else {
                let Some(parent) = self.parents[node].filter(|&parent| !self.lines.closes(parent)) else { return Some(width); };
                if self.styles[parent].display.block_level() || self.styles[parent].display.atomic_inline() {
                    return Some(width);
                }
                if !self.word_preview_inline(parent) { return None; }
                node = parent;
                enter = false;
            }
        }
        None
    }
}
