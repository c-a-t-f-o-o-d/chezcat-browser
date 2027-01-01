//! Inline layout: words, spaces and inline boxes are placed on lines.
use super::bidi_order::{joined, Level};
use super::*;
use super::white_space::hangs;
use crate::text_breaks::{self, SEPARATORS};
use crate::text_joining::Place;
use super::first_line::Mark;

impl Engine<'_> {
    pub(super) fn inline_block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        let available = (self.flow.right - self.flow.left).max(1);
        let own = self.edges(style.margin.clone(), available, style, true);
        // The line is upside down until it is complete.
        let margin = if self.mirrored { [own[2], own[1], own[0], own[3]] } else { own };
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let room = (available - margin[1] - margin[3] - horizontal).max(0);
        let width = self
            .dimension(style.width.clone(), Some(available), style, horizontal)
            .unwrap_or_else(|| {
                // Intrinsic widths are needed only for automatic shrink-to-fit.
                let intrinsic = self.intrinsic(index, depth);
                room.max((intrinsic.minimum - horizontal).max(0))
                    .min((intrinsic.preferred - horizontal).max(0))
            });
        let width = self
            .constrained(
                width,
                style.min_width.clone(),
                style.max_width.clone(),
                Some(available),
                style,
                horizontal,
            )
            .min(MAX_WIDTH);
        let outer_width = width + horizontal;
        let gap = self.enter_line(margin[3] + outer_width + margin[1], [0; 2]);
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let minimum_line_height = self.root_strut(style);
        let previous = std::mem::replace(
            &mut self.flow,
            Flow::new(0, outer_width.max(1), 0, style.align, style.white_space, minimum_line_height),
        );
        let previous_context = self.inline_context.replace(index);
        let separator = self.pending_separator;
        let start = self.mark();
        let used = self.inline_block_style(style, padding, border, width, previous.definite_height);
        self.block(index, &used, link, depth);
        let height = self.flow.y.max(0);
        let span = Span {
            start,
            end: self.mark(),
        };
        // Clamp the selected scroll-container baseline to its border box.
        // Where a box without a baseline meets the line.
        let parent = &self.styles[self.around_box(index)];
        // How far a baseline of its own lines is from the one that meets it.
        let other = self.other_baseline(parent, style);
        let edge = if Self::meets_in_the_middle(parent) { (height + margin[2] - margin[0]) / 2 } else { height.saturating_add(margin[2]) };
        // The line counts from the upper side of its letters.
        let mirrored = self.mirrored;
        let upright = |baseline: i32| if mirrored { height - baseline } else { baseline };
        let baseline = if self.turns.holds(index) { edge }
            else if style.display==Display::InlineFlex {
            let synthesized=upright(edge);
            let selected=if Self::first_line_counts(style) {self.inline_flex_baseline(index,synthesized)}
                else {self.last_row_baseline(index,start.atoms..span.end.atoms,synthesized)};
            upright(if style.overflow.y.scrollable(){selected.clamp(0,height)}else{selected}) - if selected == synthesized { 0 } else { other }
        }
            else if matches!(style.display, Display::InlineGrid | Display::InlineTable) {
                let fallback = upright(edge);
                let baseline = if Self::first_line_counts(style) { self.first_row_baseline(index, start.atoms..span.end.atoms, fallback) }
                    else { self.last_row_baseline(index, start.atoms..span.end.atoms, fallback) };
                upright(if style.overflow.y.scrollable() { baseline.clamp(0, height) } else { baseline }) - if baseline == fallback { 0 } else { other }
            }
            else if style.overflow.y.scrollable() {edge.clamp(0,height)}
            else if let Some(baseline)=self.boxes.get(index).and_then(|b|if Self::first_line_counts(style){b.first_empty_baseline}else{b.last_empty_baseline}.map(|offset|b.y+offset)) {upright(baseline) - other}
            else {
                let mut lines = self.atoms[start.atoms..span.end.atoms].iter().filter(|atom| atom.context == Some(index));
                let line = if Self::first_line_counts(style) { lines.min_by_key(|atom| atom.line) } else { lines.max_by_key(|atom| atom.line) };
                line.map_or(edge, |atom| upright(self.finished_baseline(atom)) - other)
            };
        if let Some(first) = self.leaves.runs.get_mut(start.leaves.runs) {
            first.separator_before = if start.leaves.runs == 0 { "" } else { separator };
            self.pending_separator = "";
        } else {
            self.pending_separator = separator;
        }
        self.flow = previous;
        self.inline_context = previous_context;
        let depths = [baseline + margin[0], height - baseline + margin[2]];
        let stand = self.stand_of_box(index, style, depths);
        // Its height can reach floats that begin below the top of the line.
        if self.has_floats() {
            self.flow.x -= gap;
            self.fit_line(gap, margin[3] + outer_width + margin[1], self.reach(stand, depths));
        }
        let (x, y) = (self.flow.x + margin[3], self.flow.y + margin[0]);
        self.move_span(span, x, y);
        self.used_margins.insert(index,own);
        let order = self.box_order(index, [margin[3], margin[1]]);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::InlineBlock(span),
            x,
            y,
            width: outer_width,
            height,
            ascent: baseline,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
            order,
            stand,
            above: 0,
            overhang: [0; 2],
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.skip_contents && !self.closed_details.contains_key(&index) {
            self.retain_inline_strut();
        }
        self.flow.x = (x + outer_width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.contribute(stand, depths[0], depths[1]);
        self.flow.space_pending = false;
        // The completed outer atom is independent of its inner flow's lines.
        // This witnesses outer admission, not complete inner traversal.
        self.last_inline_unforced = (!style.skip_contents && !self.closed_details.contains_key(&index)
            && !self.finished()).then_some((index, false));
    }

    pub(super) fn inline(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        self.inline_boxes[index] = true;
        let parent_white_space = self.flow.white_space;
        let parent_inline_strut = self.flow.inline_strut;
        let around = self.standing();
        let stand = self.stand_of_inline(index, style);
        let follows = stand.apart != around.apart;
        if follows {
            self.flow.outer.push((around, parent_inline_strut));
            self.flow.inline_strut = None;
        }
        (self.flow.apart, self.flow.raise) = (stand.apart, stand.raise);
        let available = (self.flow.right - self.flow.left).max(1);
        let mut padding = self.edges(style.padding.clone(), available, style, false);
        let mut margin = self.edges(style.margin.clone(), available, style, true);
        let mut border = self.border(style, available);
        let mark = self.lines.of(index);
        if let Some(Mark::First | Mark::Second(_)) = mark {
            // The element goes on behind a first line, without an edge there.
            let side = if matches!(mark, Some(Mark::First)) != self.begins_right(index) { 1 } else { 3 };
            (padding[side], margin[side], border[side]) = (0, 0, 0);
        }
        if let Some(Mark::Line(line)) = mark { self.begin_first_line(line, style); }
        let counts = !matches!(mark, Some(Mark::Line(_) | Mark::Around)) && !self.without_struts() || [padding[1], padding[3], border[1], border[3]].iter().any(|edge| *edge != 0);
        if counts && !style.skip_contents && !self.closed_details.contains_key(&index) {
            let (ascent, descent) = self.line_metrics(style);
            let (ascent, descent) = (ascent.saturating_add(stand.raise), descent.saturating_sub(stand.raise));
            self.flow.inline_strut = Some(self.flow.inline_strut.map_or((ascent, descent),
                |(a, d)| (a.max(ascent), d.max(descent))));
        }
        self.flow.white_space = style.white_space;
        let before = self.drawn;
        let start = self.atoms.len();
        let start_line = self.flow.completed_lines;
        let start_y = self.flow.y;
        let mut strut_only_subtree = true;
        let mut unforced_subtree = true;
        // The edges at the begin and at the end of the element.
        let from_right = self.begins_right(index);
        let [begin, end] = if from_right { [1, 3] } else { [3, 1] };
        if padding[begin] != 0 || border[begin] != 0 { self.hanging_edge_barrier(); }
        self.flow.x = self
            .flow
            .x
            .saturating_add(padding[begin] + border[begin] + margin[begin])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.begin_edge(index, from_right, padding[begin] + border[begin] + margin[begin]);
        for &child in self.layout_children(index) {
            if self.finished() { break; }
            // Accept only this completed child, never a stale result from an
            // earlier walk or an unvisited/refused suffix. No extra tree scan.
            self.last_inline_unforced = None;
            self.walk(child, link, depth + 1);
            let unforced = if !self.too_deep(depth + 1) && child < self.styles.len() {
                self.doc.nodes.get(child).and_then(|node| match &node.kind {
                    NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } => Some(true),
                    NodeKind::Text(text) | NodeKind::Cdata(text) if text.is_empty() => Some(true),
                    NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Element { .. } =>
                        self.last_inline_unforced.filter(|(node, _)| *node == child)
                            .map(|(_, strut_only)| strut_only),
                    _ => None,
                })
            } else { None };
            strut_only_subtree &= unforced == Some(true);
            unforced_subtree &= unforced.is_some();
            if self.finished() {
                break;
            }
        }
        if let Some(Mark::Line(line)) = mark { self.end_first_line(line); }
        // Newly emitted atoms on the same unsaturated line also retain the
        // enclosing inline's first-font strut. With a zero block minimum,
        // exact unforced outcomes exclude invisible zero-height line breaks.
        // Wrapped or forced subtrees remain outside this bounded witness.
        let occupied_line = self.flow.completed_lines == start_line && start_line < usize::MAX
            && self.flow.y == start_y
            && (self.flow.minimum_line_height > 0 || unforced_subtree) && start_y < MAX_HEIGHT
            && self.flow.atoms.last().is_some_and(|atom| *atom >= start)
            && !style.skip_contents && !self.closed_details.contains_key(&index);
        // Without inline-axis edges, strut-only output adds no atom and an
        // otherwise empty line remains phantom.
        if (strut_only_subtree || occupied_line) && !self.finished() {
            let (ascent, descent) = self.line_metrics(style);
            if counts { self.contribute(stand, ascent, descent); }
            // Inline-axis edges prevent an empty line from being phantom.
            // An admitted zero-glyph atom gives decorations a real fragment
            // without adding DOM text, glyph ink or advance of its own.
            if strut_only_subtree && [padding[1], padding[3], border[1], border[3], margin[1], margin[3]]
                .iter().any(|edge| *edge != 0)
            {
                self.flow.empty_inline_predecessor = self.flow.atoms.last().copied()
                    .and_then(|index| match self.atoms[index].kind {
                        AtomKind::Text(run) if self.leaves.runs[run].text.is_empty() =>
                            self.flow.empty_inline_predecessor,
                        _ => Some(index),
                    });
                self.flow.weightless = !counts;
                self.place_text(String::new(), style, link);
                self.flow.weightless = false;
            }
        }
        self.end_edge(index, start, !from_right, padding[end] + border[end] + margin[end]);
        if padding[end] != 0 || border[end] != 0 { self.hanging_edge_barrier(); }
        self.flow.x = self
            .flow
            .x
            .saturating_add(padding[end] + border[end] + margin[end])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        if self.doc.scripting_enabled && start == self.atoms.len() && !self.finished() {
            self.place_empty(index, style, std::array::from_fn(|side| padding[side] + border[side]), margin[end]);
        }
        // Final atom positions include descendants of a nested inline. Use
        // their union for the inline's bounding readback, including wrappers
        // that contain only child elements and no direct text node.
        let decorated = self.decorations.len() < 8_192
            && (style.background.is_some()
                || border.iter().any(|width| *width > 0)
                || ((link.is_some() || self.active_label.is_some())
                    && padding.iter().any(|n| *n > 0)));
        let edges: [i32; 4] = std::array::from_fn(|i| padding[i] + border[i]);
        let own = if decorated || self.doc.scripting_enabled || edges != [0; 4] {
            let (ascent, descent) = self.font_metrics(style);
            line_boxes::Own { stand, ascent, descent }
        } else { line_boxes::Own::default() };
        if (self.doc.scripting_enabled || edges != [0; 4]) && start < self.atoms.len() && !self.finished()
            && self.doc.nodes[index].namespace == crate::html::Namespace::Html
        {
            self.text_inline_boxes.push(TextInlineBox {
                node: index,
                edges,
                own,
            });
        }
        if decorated {
            // Both parts of an element are painted together, unless each is a
            // group of its own.
            let (before, depth) = match mark {
                Some(Mark::Second(own)) if style.opacity == 1. => self.decorations.iter().rev().find(|part| part.node == own).map_or((before, depth), |part| (part.before, part.depth)),
                _ => (before, depth),
            };
            self.decorations.push(Decoration {
                node: index,
                radius: 0.0,
                before,
                depth,
                start,
                end: self.atoms.len(),
                background: style.background,
                border,
                padding,
                rtl: from_right,
                colors: style.border_color.map(|color| color.unwrap_or(style.color)),
                alpha: style.border_alpha,
                fragments: Vec::new(),
                own: Some(own),
                count: 0,
                closed: false,
                context: self.inline_context,
                link,
                control: self.active_label.filter(|_| link.is_none()),
            });
        }
        self.flow.white_space = parent_white_space;
        self.flow.inline_strut = parent_inline_strut;
        (self.flow.apart, self.flow.raise) = (around.apart, around.raise);
        if follows {
            self.flow.outer.pop();
            self.flow.outer_counted = self.flow.outer_counted.min(self.flow.outer.len());
        }
        // Suppressed/projected children are not a fully visited subtree proof.
        self.last_inline_unforced = (unforced_subtree && !style.skip_contents
            && !self.closed_details.contains_key(&index) && !self.finished())
            .then_some((index, strut_only_subtree));
    }

    fn line_break(&self, node: usize) -> bool {
        matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "br")
    }

    /// Keep where an inline element without content stands, for scripts. The
    /// flow is behind the element.
    fn place_empty(&mut self, node: usize, style: &Style, edges: [i32; 4], margin: i32) {
        let (ascent, descent) = self.font_metrics(style);
        let stand = self.standing();
        let width = edges[1] + edges[3];
        let space = if self.flow.space_pending { self.flow.pending_space_width } else { 0 };
        let record = BoxRecord {
            x: self.flow.x.saturating_add(space).saturating_sub(margin + width),
            y: self.flow.y,
            width, height: edges[0] + ascent + descent + edges[2],
            ..BoxRecord::default()
        };
        let drawing = self.row_drawing(Vec::new(), Vec::new());
        self.boxes.push_place(node, record, ascent + edges[0], stand, self.inline_context, drawing);
    }

    pub(super) fn text(&mut self, text: &str, style: &Style, link: Option<usize>) -> Option<bool> {
        let levels = self.begin_text(text);
        self.begin_breaks(text);
        let placed = self.leveled_text(text, levels.as_deref(), style, link);
        self.end_text();
        self.text_breaks = None;
        placed
    }

    /// Place a text whose characters have these levels, or all the same one.
    fn leveled_text(&mut self, text: &str, levels: Option<&[Level]>, style: &Style, link: Option<usize>) -> Option<bool> {
        if matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap) {
            let unforced = match levels {
                Some(levels) => self.ordered_pre_text(text, levels, style, link),
                None => self.pre_text(text, style, link),
            };
            return unforced.then_some(text.is_empty());
        }
        let mut strut_only = true;
        let mut unforced = true;
        let mut word = String::new();
        let place = |engine: &mut Self, word: &str, end: usize, at_node_end: bool| {
            let start = end - word.chars().count();
            engine.text_at = start;
            match levels {
                Some(levels) => engine.ordered_word(word, &levels[start..end], style, link, at_node_end),
                None => engine.word(word, style, link, at_node_end),
            }
        };
        let mut at = 0;
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            at += 1;
            if matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) && matches!(character, '\r' | '\n') {
                strut_only = false;
                unforced = false;
                if character == '\r' && characters.peek() == Some(&'\n') {
                    characters.next();
                    if !word.is_empty() { place(self, &word, at - 1, false); }
                    at += 1;
                } else if !word.is_empty() { place(self, &word, at - 1, false); }
                word.clear();
                self.end_line(style);
                self.separate("\n");
                if self.finished() { return None; }
                continue;
            }
            if text_breaks::blank(character) {
                if !word.is_empty() {
                    place(self, &word, at - 1, false);
                    word.clear();
                }
                if !self.flow.space_pending { self.flow.gap_level = levels.map_or(self.text_level, |levels| Some(levels[at - 1].0)).map(|level| level[0]); self.flow.pending_space_width = self.collapsed_space_width(style); self.flow.pending_space_letter = self.letter_spacing(style); }
                if !self.flow.space_pending {
                    self.note_gap();
                    let [before, after] = self.flow.isolated;
                    self.flow.isolated = [before.min(after), u8::MAX];
                }
                self.flow.space_pending = true;
                self.separate(" ");
                if self.finished() {
                    return None;
                }
            } else {
                strut_only = false;
                word.push(character);
                if SEPARATORS.contains(&character) {
                    unforced = false;
                    place(self, &word, at, false);
                    word.clear();
                    if self.finished() { return None; }
                    self.end_line(style);
                }
            }
        }
        if !word.is_empty() {
            place(self, &word, at, true);
        }
        (unforced && !self.finished()).then_some(strut_only)
    }

    /// Scan admitted word units, including bounded collapsed Latin-1 letters.
    /// Restart native metrics at real lines/runs; general segmentation stays separate.
    pub(super) fn emergency_ascii(&mut self, text: &str, style: &Style, link: Option<usize>) {
        let font = self.text_font(style);
        let advance = self.space_width(style);
        let letter = self.letter_spacing(style);
        let spacing = self.preserved_word_spacing(text, style);
        let mut pen = crate::text::Pen::default();
        let mut chunk = String::new();
        let mut width = 0i32;
        for character in text.chars() {
            if self.finished() { break; }
            // Storage boundaries preserve the byte ceiling before appending a
            // complete UTF8 scalar; they do not introduce a line opportunity.
            if chunk.len() + character.len_utf8() > 4_096 {
                self.place_text(std::mem::take(&mut chunk), style, link);
                if self.finished() { break; }
                pen = crate::text::Pen::default();
                width = 0;
            }
            let unit = advance.saturating_add(if advance > 0 && crate::text::is_word_separator(character) { spacing } else { 0 });
            let mut trial = pen.clone();
            let mut next = match &font {
                None => width.saturating_add(unit).saturating_add(trial.room(character, letter)),
                Some(font) => font.advance_pen_letter_spaced(&mut trial, character, spacing, letter),
            };
            let mut encoded = [0; 4];
            let first = character.encode_utf8(&mut encoded);
            let edge = self.letter_boundary(if chunk.is_empty() { first } else { &chunk }, style);
            if chunk.is_empty() { self.deepen_for(style); self.make_room(edge.saturating_add(next)); }
            if self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.line_end()
                && (!self.flow.atoms.is_empty() || !chunk.is_empty())
            {
                if !chunk.is_empty() { self.place_text(std::mem::take(&mut chunk), style, link); }
                self.wrap_line();
                if self.finished() { break; }
                trial = crate::text::Pen::default();
                next = match &font {
                    None => unit.saturating_add(trial.room(character, letter)),
                    Some(font) => font.advance_pen_letter_spaced(&mut trial, character, spacing, letter),
                };
            }
            chunk.push(character);
            pen = trial;
            width = next;
            if chunk.len() >= 4_096 {
                self.place_text(std::mem::take(&mut chunk), style, link);
                pen = crate::text::Pen::default();
                width = 0;
            }
        }
        if !chunk.is_empty() && !self.finished() { self.place_text(chunk, style, link); }
    }

    pub(super) fn word(&mut self, word: &str, style: &Style, link: Option<usize>, at_node_end: bool) {
        if let Some(known) = self.text_breaks.clone() { return self.broken_word(word, style, link, &known); }
        let ascii_word = word.chars().all(collapsed_word_character);
        // Empty-inline geometry markers do not introduce word boundaries.
        // Cache their predecessor at emission rather than scanning backward.
        let previous = self.previous_content();
        let has_wrap_content = previous.is_some() || self.flow.space_pending
            || self.flow.preserved_break_after;
        let continues_ascii_word = ascii_word && !self.flow.space_pending
            && !self.flow.preserved_break_after
            && previous.is_some_and(|index| match self.atoms[index].kind {
                AtomKind::Text(run) => self.leaves.runs[run].text.chars().next_back()
                    .is_some_and(collapsed_word_character),
                _ => false,
            });
        self.flow.preserved_break_after = false;
        let goes_on = !self.flow.space_pending && word.chars().next().is_some_and(|first| self.goes_on(previous, first));
        self.deepen_for(style);
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(word, style);
        let shaped = self.spaced_shape(word, style, spacing);
        let characters: Vec<char> = word.chars().collect();
        let space_letter = (self.flow.space_pending && !self.flow.atoms.is_empty()).then_some(Edge::space(self.flow.pending_space_letter));
        let gap = if space_letter.is_some() {
            self.flow.pending_space_width.saturating_add(Edge::between(self.previous_edge(), space_letter))
        } else { 0 };
        let boundary = Edge::between(space_letter.or_else(|| self.previous_edge()), self.first_edge(word, style));
        let word_width = shaped.as_ref().map_or_else(
            || (characters.len().min(MAX_TEXT_WIDTH as usize) as i32).saturating_mul(advance),
            Shape::width,
        );
        let wrap_width = if at_node_end && ascii_word && self.flow.space_pending
            && !self.flow.atoms.is_empty()
            && matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::PreLine) {
            self.fragmented_ascii_word_width(word, style).unwrap_or(word_width)
        } else { word_width }.saturating_add(self.flow.ahead);
        if !self.flow.glued && !goes_on && !matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap)
            && !self.flow.atoms.is_empty() && has_wrap_content && !continues_ascii_word
            && self.flow.x.saturating_add(gap).saturating_add(boundary).saturating_add(wrap_width) > self.flow.line_end()
        {
            self.wrap_line();
        } else {
            self.flow.x = self.flow.x.saturating_add(gap);
            self.flow.letter_after_space = space_letter;
        }
        self.flow.space_pending = false;
        self.make_room(wrap_width);
        if matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap) {
            self.place_text(word.to_owned(), style, link);
            return;
        }
        if ascii_word {
            if style.dividing().enabled(style.white_space) {
                self.emergency_ascii(word, style, link);
                return;
            }
            // An admitted segment has no internal normal soft wrap.
            // Keep the byte ceiling and UTF8 boundaries without adding a line.
            for chunk in word_storage_chunks(word) {
                if self.finished() { break; }
                self.place_text(chunk.to_owned(), style, link);
            }
            return;
        }
        let mut offset = 0;
        while offset < characters.len() && !self.finished() {
            let available = self.flow.line_end() - self.flow.x;
            let count = shaped
                .as_ref()
                .map_or_else(
                    || (available / advance).max(1) as usize,
                    |shape| shape.fitting_count(offset, available).max(1),
                )
                .min(characters.len() - offset);
            // No line divides a character of the reader.
            let end = crate::text_graphemes::floor(&characters, offset + count);
            let count = if end > offset { end } else { crate::text_graphemes::after(&characters, offset) } - offset;
            let text: String = characters[offset..offset + count].iter().collect();
            self.place_text(text, style, link);
            offset += count;
            if offset < characters.len() {
                self.wrap_line();
            }
        }
    }

    /// Whether a character goes on with the text before it in the line, which
    /// can stand in another element.
    pub(super) fn goes_on(&self, previous: Option<usize>, first: char) -> bool {
        previous.is_some_and(|index| match self.atoms[index].kind {
            AtomKind::Text(run) => crate::text_graphemes::goes_on(&self.leaves.runs[run].text, first),
            _ => false,
        })
    }

    pub(super) fn pre_text(&mut self, text: &str, style: &Style, link: Option<usize>) -> bool {
        let mut unforced = true;
        for part in text.split_inclusive(SEPARATORS) {
            unforced &= self.pre_part(part, style, link);
            if part.ends_with(SEPARATORS) && !self.finished() {
                unforced = false;
                self.flow.preserved_break_after = false;
                self.end_line(style);
            }
        }
        unforced && !self.finished()
    }

    fn pre_part(&mut self, text: &str, style: &Style, link: Option<usize>) -> bool {
        if text.is_empty() || self.finished() { return !self.finished(); }
        if self.flow.space_pending {
            // A collapsed space before preserved content still owns its advance.
            // A leading forced break trims it; empty text above consumes nothing.
            if !self.flow.atoms.is_empty() && !text.starts_with(['\r', '\n']) {
                let space = Some(Edge::space(self.flow.pending_space_letter));
                self.flow.x = self.flow.x.saturating_add(self.flow.pending_space_width)
                    .saturating_add(Edge::between(self.previous_edge(), space)).clamp(-MAX_HEIGHT, MAX_HEIGHT);
                self.flow.letter_after_space = space;
            }
            self.flow.space_pending = false;
        }
        let tab_space = if text.contains('\t') { self.tab_space_width(self.current_node, style) } else { 0 };
        if let Some(known) = self.text_breaks.clone() { self.hang_first(&known.lines, known.start + self.text_at, text, style); }
        let wraps = matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces);
        if let Some(known) = self.text_breaks.clone().filter(|_| wraps) {
            let (mut rest, mut unforced) = (text, true);
            while !rest.is_empty() && !self.finished() {
                let mut bytes = rest.find(['\r', '\n', '\t']).unwrap_or(rest.len());
                if bytes > 0 {
                    self.broken_pre_text(&rest[..bytes], style, link, &known);
                } else if rest.starts_with('\t') {
                    bytes = 1;
                    let gap = self.tab_advance(self.flow.x + self.flow.pushed - self.flow.left, style, tab_space);
                    if style.white_space == WhiteSpace::BreakSpaces && self.flow.preserved_break_after && !self.flow.atoms.is_empty()
                        && self.flow.x.saturating_add(gap) > self.flow.line_end() { self.wrap_line(); }
                    self.unwrapped_pre_text("\t", style, link, tab_space);
                    self.text_at += 1;
                    self.flow.preserved_break_after = true;
                } else {
                    bytes = if rest.starts_with("\r\n") { 2 } else { 1 };
                    unforced = false;
                    self.unwrapped_pre_text(&rest[..bytes], style, link, tab_space);
                    self.text_at += bytes;
                    self.flow.preserved_break_after = false;
                }
                rest = &rest[bytes..];
            }
            return unforced && !self.finished();
        }
        if !preserved_word_text(text) || !wraps {
            // Keep unsupported Unicode on its existing producer; the admitted
            // Latin-1 letters and NBSP use bounded word-aware opportunities.
            self.flow.preserved_break_after = false;
            let unforced = self.unwrapped_pre_text(text, style, link, tab_space);
            self.text_at += text.chars().count();
            return unforced;
        }
        let font = self.text_font(style);
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let mut chunk = String::new();
        let mut pen = crate::text::Pen::default();
        let mut width = 0i32;
        let mut boundary = self.flow.preserved_break_after;
        let flush = |engine: &mut Self, chunk: &mut String, pen: &mut crate::text::Pen, width: &mut i32| {
            if !chunk.is_empty() {
                engine.unwrapped_pre_text(&std::mem::take(chunk), style, link, tab_space);
            }
            *pen = crate::text::Pen::default();
            *width = 0;
        };
        let append = |engine: &mut Self, text: &str, chunk: &mut String, pen: &mut crate::text::Pen, width: &mut i32| {
            for character in text.chars() {
                if engine.finished() { break; }
                if chunk.len() + character.len_utf8() > 4_096 {
                    flush(engine, chunk, pen, width);
                    if engine.finished() { break; }
                }
                match &font {
                    None => *width = width.saturating_add(advance).saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }).saturating_add(pen.room(character, letter)),
                    Some(font) => font.feed_spaced(pen, character, spacing, letter),
                }
                chunk.push(character);
                if chunk.len() >= 4_096 { flush(engine, chunk, pen, width); }
            }
            if let Some(font) = &font { *width = font.pen_width(pen); }
        };
        let mut offset = 0;
        let mut unforced = true;
        while offset < text.len() && !self.finished() {
            let tail = &text[offset..];
            match tail.as_bytes()[0] {
                b'\r' | b'\n' => {
                    unforced = false;
                    let bytes = if tail.starts_with("\r\n") { 2 } else { 1 };
                    flush(self, &mut chunk, &mut pen, &mut width);
                    self.unwrapped_pre_text(&tail[..bytes], style, link, tab_space);
                    boundary = false;
                    offset += bytes;
                }
                b'\t' => {
                    flush(self, &mut chunk, &mut pen, &mut width);
                    let gap = self.tab_advance(self.flow.x + self.flow.pushed - self.flow.left, style, tab_space);
                    if style.white_space == WhiteSpace::BreakSpaces && (boundary || style.dividing().enabled(style.white_space)) && !self.flow.atoms.is_empty()
                        && self.flow.x.saturating_add(gap) > self.flow.line_end()
                    { self.wrap_line(); }
                    self.unwrapped_pre_text("\t", style, link, tab_space);
                    boundary = true;
                    offset += 1;
                }
                b' ' => {
                    let mut trial = pen.clone();
                    let next = match &font {
                        None => width.saturating_add(advance).saturating_add(spacing).saturating_add(trial.room(' ', letter)),
                        Some(font) => font.advance_pen_letter_spaced(&mut trial, ' ', spacing, letter),
                    };
                    let edge = self.letter_boundary(if chunk.is_empty() { " " } else { &chunk }, style);
                    if style.white_space == WhiteSpace::BreakSpaces && (boundary || style.dividing().enabled(style.white_space))
                        && (!self.flow.atoms.is_empty() || !chunk.is_empty())
                        && self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.line_end()
                    {
                        flush(self, &mut chunk, &mut pen, &mut width);
                        self.wrap_line();
                    }
                    append(self, " ", &mut chunk, &mut pen, &mut width);
                    boundary = true;
                    offset += 1;
                }
                _ => {
                    let bytes = tail.find([' ', '\t', '\r', '\n']).unwrap_or(tail.len());
                    let word = &tail[..bytes];
                    if chunk.is_empty() && self.flow.aside != [0; 2] { self.make_room(self.text_width(word, style)); }
                    if boundary && (!self.flow.atoms.is_empty() || !chunk.is_empty()) {
                        let preview = preserved_spacing_preview(word, font.as_ref(), advance,
                            pen.clone(), width, chunk.len(),
                            spacing, letter, || !self.finished());
                        let Some(mut next) = preview else { break; };
                        if bytes == tail.len() && word.chars().all(collapsed_word_character) {
                            if let Some(remaining) = crate::text::MAX_SHAPED_CHARACTERS
                                .checked_sub(chunk.len().saturating_add(word.len())) {
                                next = self.fragmented_ascii_word_suffix_width(next,
                                    self.last_edge(word.chars(), style), remaining).unwrap_or(next);
                            }
                        }
                        let edge = self.letter_boundary(if chunk.is_empty() { word } else { &chunk }, style);
                        if self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.line_end() {
                            flush(self, &mut chunk, &mut pen, &mut width);
                            self.wrap_line();
                        }
                    }
                    if style.dividing().enabled(style.white_space) && word.chars().all(collapsed_word_character) {
                        flush(self, &mut chunk, &mut pen, &mut width);
                        self.flow.preserved_break_after = false;
                        self.emergency_ascii(word, style, link);
                    } else { append(self, word, &mut chunk, &mut pen, &mut width); }
                    boundary = false;
                    offset += bytes;
                }
            }
        }
        flush(self, &mut chunk, &mut pen, &mut width);
        self.flow.preserved_break_after = boundary;
        self.flow.space_pending = false;
        unforced && offset == text.len() && !self.finished()
    }

    pub(super) fn unwrapped_pre_text(&mut self, text: &str, style: &Style, link: Option<usize>, tab_space: i32) -> bool {
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let font = self.text_font(style);
        let mut chunk = String::new();
        let mut chunk_width = 0i32;
        let mut pen = crate::text::Pen::default();
        let flush = |engine: &mut Self, chunk: &mut String| {
            if !chunk.is_empty() {
                engine.place_text(std::mem::take(chunk), style, link);
            }
        };
        let bounded_wrap = matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) && preserved_word_text(text);
        let wrap = !text.is_ascii() && !bounded_wrap && matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces);
        let mut characters = text.chars().enumerate().peekable();
        let known = self.text_breaks.clone();
        let mut unforced = true;
        let places: Vec<Option<Place>> = if wrap { self.text_places.iter().copied().collect() } else { Vec::new() };
        let mut last = Place::None;
        // Where the character of the reader begins that is read now, in the
        // text and in the chunk. It has no place of its own in a chunk that
        // begins later.
        let mut whole = crate::text_graphemes::Boundaries::default();
        let mut open = None;
        while let Some((at, character)) = characters.next() {
            // How the text joins if a line begins or ends with this character.
            let begin = |at: usize| crate::text::Pen::after(places.get(at..).is_some_and(|places| joined(places.iter())[0]));
            if whole.starts(character) && !(wrap && at == 0 && self.goes_on(self.flow.atoms.last().copied(), character)) { open = Some((at, chunk.len())); }
            if let Some(&place) = places.get(at).filter(|place| **place != Some(Place::None)) { last = place.unwrap_or(Place::None); }
            let goes_on = matches!(last, Place::First | Place::Middle);
            if self.finished() {
                unforced = false;
                break;
            }
            if character == '\n' || character == '\r' {
                unforced = false;
                if character == '\r' && characters.peek().is_some_and(|next| next.1 == '\n') {
                    characters.next();
                }
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
                self.note_closing(known.as_ref(), at);
                self.end_line(style);
                self.separate("\n");
                continue;
            }
            if character == '\t' {
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
                let gap = self.tab_advance(self.flow.x + self.flow.pushed - self.flow.left, style, tab_space);
                // A tab is a single positioning operation, including fractional
                // and zero intervals; never expand a large interval into spaces.
                // A blank atom preserves tab-only line height without painting ink.
                let run_index = self.leaves.runs.len();
                let atom_index = self.atoms.len();
                self.place_text(String::new(), style, link);
                // The preceding chunk may exhaust a real admission limit.
                // Never modify a prior atom when this blank run was refused.
                if self.leaves.runs.len() != run_index + 1 || self.atoms.len() != atom_index + 1 {
                    unforced = false;
                    break;
                }
                let run = &mut self.leaves.runs[run_index];
                run.pixel_width = gap;
                // The empty shape (when a font exists) paints no glyph; the
                // logical character remains selectable and survives separator
                // normalization and atomic-inline boundary restoration.
                run.text.push('\t');
                self.atoms[atom_index].width = gap;
                self.flow.x = self.flow.x.saturating_add(gap).min(MAX_HEIGHT);
                continue;
            }
            if bounded_wrap && chunk.len() + character.len_utf8() > 4_096 {
                flush(self, &mut chunk);
                if self.finished() { break; }
                chunk_width = 0;
                pen = crate::text::Pen::default();
            }
            if chunk.is_empty() { pen = begin(at); }
            let blank = |pen: &mut crate::text::Pen, character| advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }).saturating_add(pen.room(character, letter));
            let mut next_width = match &font {
                None => chunk_width.saturating_add(blank(&mut pen, character)),
                Some(font) => {
                    font.feed_spaced(&mut pen, character, spacing, letter);
                    // Only text that can wrap here has to know its width.
                    if wrap { font.pen_width_joined(&mut pen, goes_on) } else { 0 }
                }
            };
            let edge = if chunk.is_empty() { self.letter_boundary(character.encode_utf8(&mut [0; 4]), style) } else { self.letter_boundary(&chunk, style) };
            if let Some((first, cut)) = open.filter(|open| wrap && (open.1 > 0 || !self.flow.atoms.is_empty())
                && self.flow.x.saturating_add(edge).saturating_add(next_width) > self.flow.line_end()) {
                // The line ends before a whole character of the reader.
                let rest = chunk.split_off(cut);
                flush(self, &mut chunk);
                chunk = rest;
                pen = begin(first);
                let rest = chunk.chars().chain([character]);
                next_width = match &font {
                    None => rest.fold(0, |width, character| width.saturating_add(blank(&mut pen, character))),
                    Some(font) => {
                        for character in rest { font.feed_spaced(&mut pen, character, spacing, letter); }
                        font.pen_width_joined(&mut pen, goes_on)
                    }
                };
                open = Some((first, 0));
                self.wrap_line();
            }
            chunk.push(character);
            chunk_width = next_width;
            // Bound a run and prevent quadratic recounting on long preserved lines.
            if chunk.len() >= 4_096 {
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
                open = None;
            }
        }
        flush(self, &mut chunk);
        self.note_closing(known.as_ref(), text.chars().count());
        self.flow.space_pending = false;
        unforced && !self.finished()
    }

    pub(super) fn add_run(
        &mut self,
        text: String,
        x: i32,
        y: i32,
        style: &Style,
        link: Option<usize>,
    ) -> Option<usize> {
        if self.leaves.runs.len() == limits::budget().runs || self.drawn >= limits::budget().items {
            return None;
        }
        let scale = self.scale(style);
        let spacing = self.preserved_word_spacing(&text, style);
        let shaped = self.spaced_shape(&text, style, spacing);
        let pixel_width = shaped.as_ref().map_or_else(
            || {
                (text.chars().count().min(MAX_TEXT_WIDTH as usize) as i32)
                    .saturating_mul(GLYPH_ADVANCE * scale)
            },
            Shape::width,
        );
        Some(self.text_leaf(TextRun {
            node:self.current_node,
            x,
            y,
            text,
            scale,
            color: style.color,
            bold: style.bold,
            italic: style.italic,
            lines: None,
            marks: None,
            shadows: None,
            separator_before: "",
            link,
            pixel_width,
            shaped,
            quarters: 0,
        }))
    }

    pub(super) fn retain_inline_strut(&mut self) {
        if self.finished() { return; }
        // The struts have the height of their elements already.
        if let Some((ascent, descent)) = self.flow.inline_strut {
            self.contribute(Stand { apart: self.flow.apart, raise: 0 }, ascent, descent);
        }
        // Those of the elements around it do not change, so once is enough.
        for at in std::mem::replace(&mut self.flow.outer_counted, self.flow.outer.len())..self.flow.outer.len() {
            let (stand, strut) = self.flow.outer[at];
            if let Some((ascent, descent)) = strut { self.contribute(Stand { raise: 0, ..stand }, ascent, descent); }
        }
    }

    pub(super) fn place_text(&mut self, text: String, style: &Style, link: Option<usize>) {
        let x = self.flow.x.saturating_add(self.letter_boundary(&text, style)).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let places = text.chars().filter(|&character| character != crate::text::CUT).count();
        let Some(run) = self.add_run(text, x, self.flow.y, style, link) else {
            return;
        };
        self.tidy_combined(run);
        self.pass_text(places);
        let width = self.leaves.runs[run].width();
        // The first text of a line stands where it fits beside the floats.
        let before = self.flow.x;
        let sign = if std::mem::take(&mut self.flow.sign_fits) {
            let run = &self.leaves.runs[run];
            let count = run.text.chars().count();
            width.saturating_sub(run.advance_to(count.saturating_sub(1)))
        } else { 0 };
        if width > 0 { self.deepen_for(style); self.make_room(x.saturating_sub(before).saturating_add(width).saturating_sub(sign)); }
        self.flow.x = x.saturating_add(self.flow.x.saturating_sub(before));
        self.flow.letter_after_space = None;
        let ascent = self.leaves.runs[run].ascent() - self.central(style);
        let text_height = self.leaves.runs[run].height();
        let order = self.text_order();
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Text(run),
            x: self.flow.x,
            y: self.flow.y,
            width,
            height: text_height,
            ascent,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
            order,
            stand: self.standing(),
            above: 0,
            overhang: [0; 2],
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        self.retain_inline_strut();
        self.flow.x = self
            .flow
            .x
            .saturating_add(width)
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let (first_ascent, first_descent) = self.line_metrics(style);
        let line_height = first_ascent.saturating_add(first_descent);
        let (layout_ascent, layout_descent) = if matches!(style.line_height, LineHeight::Normal) {
            let leading = line_height.saturating_sub(text_height).max(0);
            (ascent.saturating_add(leading / 2), (text_height - ascent).saturating_add(leading - leading / 2))
        } else {
            // Explicit line-height bounds belong to the first font, even when
            // fallback ink extends beyond them. Atoms retain actual ink metrics.
            (first_ascent, first_descent)
        };
        if self.without_struts() {
            // The first font counts for text that another one draws too.
            self.contribute(self.standing(), first_ascent, first_descent);
        }
        self.contribute(self.standing(), layout_ascent, layout_descent);
    }

    pub(super) fn hanging_edge_barrier(&mut self) {
        if let Some(&index) = self.flow.atoms.last() {
            self.atoms[index].hanging_barrier_after = true;
        }
    }

    /// How much white space hangs at the end of the line: always, and only if
    /// it does not fit in front of a forced end.
    pub(super) fn hanging_advance(&self) -> [i32; 2] {
        let mut edge = self.flow.x;
        let mut hanging = [0i32; 2];
        for &index in self.flow.atoms.iter().rev() {
            let atom = &self.atoms[index];
            if atom.hanging_barrier_after { break; }
            // Inline padding, borders or other intervening advances prevent
            // the whitespace from reaching the line edge.
            if atom.x.saturating_add(atom.width) != edge { break; }
            let AtomKind::Text(index) = atom.kind else { break; };
            let run = &self.leaves.runs[index];
            let Some(mode) = self.styles.get(run.node).map(|style| style.white_space) else { break };
            let prefix = run.text.trim_end_matches(|character| hangs(mode, character).is_some());
            if prefix.len() == run.text.len() { break; }
            let prefix_width = run.advance_to(prefix.chars().count());
            let part = &mut hanging[usize::from(mode == WhiteSpace::PreWrap)];
            *part = part.saturating_add(atom.width.saturating_sub(prefix_width).max(0)).min(MAX_HEIGHT);
            if !prefix.is_empty() { break; }
            edge = atom.x;
        }
        hanging
    }

    pub(super) fn finish_line(&mut self, force: bool, minimum: i32) {
        let soft = std::mem::take(&mut self.flow.soft);
        if !self.flow.atoms.is_empty() { self.drop_marks(); }
        if force || !self.flow.atoms.is_empty() { self.settle(); }
        if force { self.retain_inline_strut(); }
        if self.ruby.on_line() { self.stack_notes(); }
        self.reserve_marks();
        self.settle_sides();
        self.measure_line();
        if force && self.doc.scripting_enabled && !self.finished() && self.line_break(self.current_node) {
            let (node, style) = (self.current_node, self.styles[self.current_node].clone());
            self.place_empty(node, &style, [0; 4], 0);
        }
        // A letter that reaches over lines makes one of its own.
        let alone = self.flow.letter && self.flow.atoms.is_empty();
        let completed = force || alone || !self.flow.atoms.is_empty();
        if completed { self.line_completions=self.line_completions.saturating_add(1); }
        let empty_baseline = if self.mirrored {
            minimum.max(self.flow.line_height).max(self.flow.ascent.saturating_add(self.flow.descent)).max(0).saturating_sub(self.flow.ascent)
        } else { self.flow.ascent };
        if (force || alone) && self.flow.atoms.is_empty() {
            self.flow.last_empty_line=Some((self.line_completions,self.flow.y.saturating_add(empty_baseline)));
        } else if completed {
            self.flow.last_empty_line=None;
        }
        if (force || alone) && self.flow.atoms.is_empty() && self.flow.completed_lines==0 && self.flow.first_empty_line.is_none() {
            self.flow.first_empty_line=Some((self.line_completions,self.flow.y.saturating_add(empty_baseline)));
        }
        if self.flow.atoms.is_empty() {
            if self.boxes.has_open_places() {
                let mirror = self.mirrored.then(|| self.here().saturating_mul(2).saturating_add(self.flow.line_height));
                let spare = self.flow.line_end().saturating_sub(self.flow.x).max(0);
                let shift = match self.flow.stiff_align(self.flow.rtl) { Align::Left | Align::Justify => 0, Align::Center => spare / 2, Align::Right => spare };
                self.boxes.close_places(self.inline_context, self.here().saturating_add(self.flow.ascent), shift, self.flow.x, None, mirror, &self.flow.sides);
            }
            if alone {
                let spare = self.flow.line_end().saturating_sub(self.flow.x).max(0);
                self.align_letter(self.flow.stiff_align(self.flow.rtl), spare);
            }
            if force || alone {
                self.flow.y = self.flow.y.saturating_add(minimum.max(self.flow.line_height).max(self.flow.ascent.saturating_add(self.flow.descent)).max(0)).min(MAX_HEIGHT);
            }
        } else {
            let [always, trailing] = self.hanging_advance();
            // Before a forced break, only the overflowing part of preserved
            // white space hangs. At other line endings all of it does.
            let ends = if force { trailing.min((self.flow.x - always - self.flow.line_end()).max(0)) } else { trailing };
            let mut hanging = always.saturating_add(ends);
            // White space that takes room stands between a sign and the edge.
            if ends == trailing { hanging = hanging.saturating_add(self.hang_last(hanging)); }
            let mut spare = self.flow.line_end().saturating_sub(self.flow.x.saturating_sub(hanging)).max(0);
            let rtl = if self.flow.plaintext { self.atoms[self.flow.atoms[0]].order.base == 1 } else { self.flow.rtl };
            let mut align = self.flow.line_align(soft, rtl);
            if align == Align::Justify {
                align = self.flow.stiff_align(rtl);
                if spare > 0 && self.fill_line(spare) { spare = 0; }
            }
            if self.flow.letter { self.align_letter(if align == Align::Justify { self.flow.stiff_align(rtl) } else { align }, spare); }
            let shift = match align {
                Align::Left | Align::Justify => 0,
                Align::Center => spare / 2,
                Align::Right => spare,
            };
            let line_atoms = std::mem::take(&mut self.flow.atoms);
            let ordered = self.ordered_places(&line_atoms);
            if ordered.is_none() { self.edge_room(&line_atoms, None); }
            let from_right = ordered.as_ref().is_some_and(|ordered| ordered.1);
            let shift = if from_right {
                // What does not fit goes over the left side, and white space
                // at the end hangs there.
                let room = self.flow.line_end().saturating_sub(self.flow.x.saturating_sub(hanging));
                if room < 0 { room - hanging } else { shift - hanging }
            } else { shift };
            let shift = shift.saturating_add(self.flow.pushed);
            let height = self
                .flow
                .line_height
                .max(self.flow.ascent + self.flow.descent)
                .max(minimum);
            let mirror = self.mirrored.then(|| self.flow.y.saturating_mul(2).saturating_add(height));
            let sides = from_right.then(|| self.flow.line_left().saturating_add(self.flow.x));
            self.boxes.close_places(self.inline_context, self.flow.y.saturating_add(self.flow.ascent), shift, self.flow.x, sides, mirror, &self.flow.sides);
            for (at, &index) in line_atoms.iter().enumerate() {
                let atom = &mut self.atoms[index];
                let old_x = atom.x;
                let old_y = atom.y;
                atom.x = ordered.as_ref().map_or(atom.x, |ordered| ordered.0[at]).saturating_add(shift);
                atom.above = Self::above(&self.flow.sides, atom.stand.apart);
                atom.y = self.flow.y.saturating_add(self.flow.ascent - atom.ascent - atom.stand.raise - atom.above);
                if let Some(sum) = mirror { atom.y = sum.saturating_sub(atom.y).saturating_sub(atom.height); }
                atom.line = self.line_number;
                match atom.kind {
                    AtomKind::Text(run) => {
                        self.leaves.runs[run].x = atom.x;
                        self.leaves.runs[run].y = atom.y;
                    }
                    AtomKind::Image { image, content, .. } => {
                        let (x, y) = (atom.x, atom.y);
                        (self.leaves.images[image].x, self.leaves.images[image].y) = (x, y);
                        if let Some(span) = content { self.move_span(span, x - old_x, y - old_y); }
                    }
                    AtomKind::Control(index) => {
                        self.leaves.controls[index].x = atom.x;
                        self.leaves.controls[index].y = atom.y;
                    }
                    AtomKind::InlineBlock(span) => {
                        let dx = atom.x - old_x;
                        let dy = atom.y - old_y;
                        self.move_span(span, dx, dy);
                    }
                }
            }
            self.decorate_text(&line_atoms);
            self.place_marks();
            self.cast_shadows(&line_atoms);
            self.flow.y = self.flow.y.saturating_add(height).min(MAX_HEIGHT);
            self.line_number += 1;
        }
        if completed {
            self.flow.completed_lines = self.flow.completed_lines.saturating_add(1);
            self.flow.indent_first = force && self.flow.indent_each_line;
        }
        self.flow.x = self.flow.line_start();
        // Every occupied line retains the containing block minimum. Empty
        // phantom lines still take the no-atoms path above and add no height.
        self.flow.line_height = self.flow.minimum_line_height;
        self.flow.ascent = self.flow.minimum_ascent;
        self.flow.descent = self.flow.minimum_descent;
        self.flow.sides.clear();
        self.flow.outer_counted = 0;
        self.flow.empty_inline_predecessor = None;
        self.flow.letter_after_space = None;
        self.flow.gap_level = None;
        self.flow.gaps.clear();
        self.flow.lead = 0;
        self.flow.rims.clear();
        self.flow.space_pending = false;
        self.flow.preserved_break_after = false;
        self.flow.tall = 0;
        (self.flow.closing, self.flow.hung_start, self.flow.sign_fits) = (false, 0, false);
        self.begin_line();
    }

    pub(super) fn separate(&mut self, separator: &'static str) {
        if separator == "\n" || self.pending_separator != "\n" {
            self.pending_separator = separator;
        }
    }
}

#[cfg(test)]
#[path = "layout_whole_characters_tests.rs"]
mod whole_character_tests;
