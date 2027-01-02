//! The narrowest and the preferred width of content.
use super::bidi_order::{joined, joins, Level};
use super::hanging::{Sign, NEAR};
use super::*;
use super::size_hints::DrawingSize;
use crate::text_breaks::{self, Break, SEPARATORS, SOFT_HYPHEN};
use crate::text_joining::Place;

impl Engine<'_> {
    pub(super) fn collapsed_text_intrinsic(&self, text: &str, style: &Style) -> Intrinsic {
        // This text of several nodes has no levels of its own yet.
        let characters: Vec<char> = if self.orders_text() { text.chars().collect() } else { Vec::new() };
        let levels = (style.spacing_rtl || crate::bidi::needed(&characters)).then(|| crate::bidi::levels(&characters, Some(style.spacing_rtl))
            .into_iter().zip(crate::text_joining::places(&characters)).map(|(level, place)| ([level, u8::from(style.spacing_rtl)], Some(place))).collect::<Vec<_>>());
        self.collapsed_text_inline_intrinsic(text, levels.as_deref(), super::line_breaks::own_breaks(text, style).as_deref(), &[], style).0
    }

    pub(super) fn collapsed_text_inline_intrinsic(&self, text: &str, levels: Option<&[Level]>, breaks: Option<&[Break]>, signs: &[(usize, Sign)], style: &Style) -> (Intrinsic, IntrinsicInline) {
        // Keep the font's one-million-character shaping ceiling across the
        // complete text node, rather than restarting it for every word.
        let text = if text.len() > crate::text::MAX_SHAPED_CHARACTERS {
            let end = text.char_indices()
                .nth(crate::text::MAX_SHAPED_CHARACTERS)
                .map_or(text.len(), |(end, _)| end);
            &text[..end]
        } else {
            text
        };
        let advance = self.space_width(style);
        let space = self.collapsed_space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let font = self.font_spec(style);
        let (mut preferred, mut minimum) = (0i32, 0i32);
        let emergency = style.dividing() == css::OverflowWrap::Anywhere && style.dividing().enabled(style.white_space);
        let mut inline = IntrinsicInline { leading_space_width: space, trailing_space_width: space, leading_space_letter: Some(Edge::space(letter)), trailing_space_letter: Some(Edge::space(letter)), ascii_word: !emergency && !text.is_empty() && text.chars().all(collapsed_word_character), ..IntrinsicInline::default() };
        let mut first_line = true;
        // How many bytes and characters the words so far take.
        let mut passed = (0, 0);
        // The part at the end that no line has divided so far, over spaces too.
        let (mut whole, mut open) = (0i32, true);
        let wraps = !matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap);
        let breaks = breaks.filter(|_| wraps);
        if breaks.is_some() { inline.ascii_word = false; }
        // Shape each collapsed word independently, as word() does during layout.
        // Keep the original whole-node shaping ceiling above across all lines.
        let keeps_lines = matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
        for line in text.split_inclusive(|c| keeps_lines && matches!(c, '\r' | '\n') || SEPARATORS.contains(&c)) {
            let (mut line_width, mut seen_word) = (0i32, false);
            let mut line_last = None;
            inline.ascii_tail = 0;
            // White space before the end of a line hangs.
            let shown = if keeps_lines && line.ends_with(['\r', '\n']) { line.trim_end_matches(|character| text_breaks::blank(character) || white_space::other_space(character)) } else { line };
            for word in shown.split(text_breaks::blank).filter(|word| !word.is_empty()) {
                let mut at = 0;
                if levels.is_some() || breaks.is_some() || !signs.is_empty() {
                    let start = word.as_ptr() as usize - text.as_ptr() as usize;
                    at = passed.1 + text[passed.0..start].chars().count();
                    passed = (start + word.len(), at + word.chars().count());
                }
                let measure = |word: &str, from: usize, to: usize| if let Some(levels) = levels {
                    self.leveled_width(word, &levels[from..to], style)
                } else if letter != 0 { self.spaced_shape(word, style, spacing).map_or(0, |shape| shape.width()) } else { font.as_ref().map_or_else(
                    || {
                        let base = (word.chars().filter(|&c| c != SOFT_HYPHEN).count().min(MAX_TEXT_WIDTH as usize) as i32).saturating_mul(advance);
                        if spacing == 0 { base } else {
                            let separators = word.chars().take(MAX_TEXT_WIDTH as usize).filter(|&c| crate::text::is_word_separator(c)).count() as i32;
                            base.min(MAX_TEXT_WIDTH).saturating_add(separators.saturating_mul(spacing).clamp(-MAX_TEXT_WIDTH, MAX_TEXT_WIDTH)).clamp(-MAX_TEXT_WIDTH, MAX_TEXT_WIDTH)
                        }
                    },
                    |font| font.measure_word_spaced(word, spacing),
                ) };
                let count = passed.1.saturating_sub(at);
                let mut width = measure(word, at, passed.1);
                // Signs that hang take no room: `shown` is the width of a word
                // at the end of a line.
                let mut shown = width;
                if !signs.is_empty() {
                    for &(place, sign) in &signs[signs.partition_point(|sign| sign.0 < at)..signs.partition_point(|sign| sign.0 < passed.1)] {
                        let less = match sign {
                            Sign::Opening => self.first_advance(word, style),
                            Sign::End { .. } if place + 1 == passed.1 => {
                                let from = count.saturating_sub(NEAR);
                                let near = &word[word.char_indices().nth(from).map_or(0, |(start, _)| start)..];
                                let before = &near[..near.len() - near.chars().next_back().map_or(0, char::len_utf8)];
                                measure(near, at + from, passed.1).saturating_sub(measure(before, at + from, passed.1 - 1))
                            }
                            Sign::End { .. } => continue,
                        };
                        shown = shown.saturating_sub(less);
                        if sign != (Sign::End { always: false }) { width = width.saturating_sub(less); }
                    }
                }
                let first = self.first_edge(word, style);
                let last = self.last_edge(word.chars(), style);
                if first_line && !seen_word { inline.first_letter = first; }
                let units = word.chars().all(collapsed_word_character);
                if let Some(breaks) = breaks.map(|breaks| &breaks[at..passed.1]) {
                    if seen_word { line_width = line_width.saturating_add(space)
                        .saturating_add(Edge::between(line_last, Some(Edge::space(letter))))
                        .saturating_add(Edge::between(Some(Edge::space(letter)), first)); }
                    line_width = line_width.saturating_add(width);
                    line_last = last;
                    let undivided = !emergency && breaks[1..].iter().all(|at| matches!(at, Break::Never | Break::Inside));
                    let mut parts = if undivided { vec![shown] } else { self.unbroken_widths(word, breaks, signs, at, style) };
                    if !undivided && signs.first() == Some(&(at, Sign::Opening)) { parts[0] = parts[0].saturating_sub(self.first_advance(word, style)); }
                    for (index, &part) in parts.iter().enumerate() {
                        let divided = index > 0 || emergency || breaks[0] != Break::Never;
                        if divided {
                            if std::mem::take(&mut open) { inline.ascii_head = whole.min(MAX_WIDTH); }
                            whole = part;
                        } else { whole = whole.saturating_add(if seen_word { space } else { 0 }).saturating_add(part); }
                        minimum = minimum.max(whole);
                    }
                    inline.ascii_tail = if emergency { 0 } else { whole.min(MAX_WIDTH) };
                    seen_word = true;
                    continue;
                }
                let ascii_word = units && !emergency;
                if first_line && !seen_word && !line.starts_with(text_breaks::blank) {
                    inline.ascii_head = if ascii_word { width.min(MAX_WIDTH) } else { 0 };
                }
                inline.ascii_tail = if ascii_word { width.min(MAX_WIDTH) } else { 0 };
                if seen_word { line_width = line_width.saturating_add(space)
                    .saturating_add(Edge::between(line_last, Some(Edge::space(letter))))
                    .saturating_add(Edge::between(Some(Edge::space(letter)), first)); }
                line_width = line_width.saturating_add(width);
                line_last = last;
                minimum = minimum.max(if emergency && units { self.ascii_unit_minimum(word, style) } else { width });
                seen_word = true;
            }
            if first_line {
                inline.first = line_width.min(MAX_WIDTH);
                inline.first_content = seen_word;
                inline.leading_space = line.starts_with(text_breaks::blank);
                first_line = false;
            }
            let forced = keeps_lines && line.ends_with(['\r', '\n']) || line.ends_with(SEPARATORS);
            if inline.breaks && forced { inline.middle = inline.middle.max(line_width.min(MAX_WIDTH)); }
            inline.breaks |= forced;
            inline.last_content = !forced && seen_word;
            inline.last_letter = if forced { None } else { line_last };
            inline.last = if forced { 0 } else { line_width.min(MAX_WIDTH) };
            inline.trailing_space = !forced && line.ends_with(text_breaks::blank);
            if forced || inline.trailing_space { inline.ascii_tail = 0; }
            if forced && breaks.is_some() {
                if std::mem::take(&mut open) { inline.ascii_head = whole.min(MAX_WIDTH); }
                whole = 0;
            }
            preferred = preferred.max(line_width);
        }
        // A line can also end behind the text.
        if breaks.is_some_and(|breaks| breaks.last() == Some(&Break::Hyphen) && breaks.len() > text.chars().count()) {
            inline.hyphen = self.hyphen_width(style);
        }
        if breaks.is_some() && open {
            inline.ascii_head = whole.min(MAX_WIDTH);
            inline.ascii_word = signs.is_empty() && inline.first_content && !inline.leading_space && !inline.trailing_space;
        }
        let preferred = preferred.min(MAX_WIDTH);
        // Where all of the text fits, no hyphen shows.
        if breaks.is_some_and(|breaks| breaks.contains(&Break::Hyphen)) { minimum = minimum.min(preferred); }
        (Intrinsic {
            preferred,
            minimum: if matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap) { preferred } else { minimum.min(MAX_WIDTH) },
        }, inline)
    }

    /// Widths of text that keeps its spaces and line breaks.
    #[inline(never)]
    pub(super) fn preserved_text_intrinsic(&mut self, node: usize, text: &str, style: &Style) -> (Intrinsic, IntrinsicInline) {
        let has_tabs = text.contains('\t');
        let tab_space = if has_tabs { self.tab_space_width(node, style) } else { 0 };
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let mut letters = crate::text::Pen::default();
        // Whether the part that no line can divide has a letter so far.
        let mut minimum_letter = false;
        let font = self.font_spec(style);
        let levels = self.known_levels(node);
        let from_right = font.clone().filter(|_| levels.is_some()).map(|font| font.with_right_to_left(true));
        let mut level = None;
        let places = levels.as_deref().filter(|levels| levels.iter().any(joins));
        let mut last = Place::None;
        let shaped = font.as_ref().map(|font| font.shape_joined(text, places.map_or([false; 2], |places| joined(places.iter().map(|level| &level.1)))).with_word_spacing(spacing));
        // Preferred sizing matches uninterrupted native preserved placement
        // continuously, restarting at forced breaks, tabs and bounded
        // run boundaries. Retain the
        // existing minimum-content producer and whole-node ceiling.
        let ascii = text.is_ascii();
        let wraps = matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces);
        let breaks = if wraps { self.node_breaks(node, text) } else { None };
        let signs = self.node_signs(node, text);
        let bounded_wrap = wraps && (breaks.is_some() || preserved_word_text(text));
        let emergency = style.dividing() == css::OverflowWrap::Anywhere && style.dividing().enabled(style.white_space)
            && (ascii || bounded_wrap) && (breaks.is_some() || text.split(text_breaks::blank).all(|word| word.chars().all(collapsed_word_character)));
        let mut ascii_word = !emergency && !text.is_empty();
        let pre_wrap_ascii = bounded_wrap && style.white_space == WhiteSpace::PreWrap;
        let break_spaces_ascii = bounded_wrap && style.white_space == WhiteSpace::BreakSpaces;
        let (mut ascii_head, mut ascii_fragment_width) = (0i32, 0i32);
        let mut ascii_head_tab = None;
        let mut tabs = 0u8;
        let mut preferred_tab = None;
        let mut first_preferred_tab = None;
        let mut first_tab_free = false;
        // Bitmap fallback uses the same fixed advance for every Unicode
        // scalar, so its tab phases share the existing ASCII summaries.
        let native_preserved = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
        let mut preferred_tab_allowed = native_preserved;
        let (mut ascii_head_open, mut ascii_fragment) = (true, true);
        let mut pen = crate::text::Pen::default();
        let (mut segment_width, mut segment_bytes) = (0i32, 0usize);
        let (mut line, mut word, mut longest, mut preferred) =
            (0i32, 0i32, 0i32, 0i32);
        let mut first_line = None;
        let mut first_line_content = false;
        let mut line_content = false;
        let mut middle = 0;
        let hyphen = if breaks.as_ref().is_some_and(|breaks| breaks.contains(&Break::Hyphen)) { self.hyphen_width(style) } else { 0 };
        let combining = style.writing.combining() != css::Combine::None;
        let letters_of = if combining { text.chars().collect::<Vec<_>>() } else { Vec::new() };
        for (i, character) in text.chars().enumerate() {
            let hidden = character == SOFT_HYPHEN;
            let letter_pair = letters.room(character, letter);
            let letter_pair = if combining && combine::after(&letters_of, i, style) != i { 0 } else { letter_pair };
            let advance = if hidden { 0 } else { advance };
            // A sign that hangs takes no room, and at the end of a line that
            // can go on only in the narrowest one.
            let sign = signs.binary_search_by_key(&i, |sign| sign.0).ok().map(|at| signs[at].1);
            if character == '\t' { tabs = (tabs + 1).min(2); }
            // A line can end before this character, as after a space.
            let divides = breaks.as_ref().is_some_and(|breaks| !matches!(breaks[i], Break::Never | Break::Inside)) && !text_breaks::blank(character);
            ascii_word &= if breaks.is_some() { !divides && !text_breaks::blank(character) && !SEPARATORS.contains(&character) } else if bounded_wrap { collapsed_word_character(character) } else { character.is_ascii() && ascii_word_byte(character as u8) };
            // Reuse the same metrics for the existing word and placed
            // tab consumers, and retain the first tab's local prefix.
            let tab = if preferred_tab_allowed && character == '\t' {
                Some(self.tab_metrics(style, tab_space))
            } else { None };
            if character == '\t' {
                if tabs == 1 { preferred_tab = tab.map(|tab| (line, tab)); }
                else if let (Some((_, first)), Some(tab)) = (preferred_tab, tab) {
                    if first.interval == 0 && tab.interval != 0 {
                        preferred_tab = Some((line, tab));
                    } else { preferred_tab_allowed &= first.preserves_phase(tab); }
                }
            }
            let head_tab = if break_spaces_ascii && ascii_head_open && ascii_fragment { tab } else { None };
            if head_tab.is_some() { ascii_head_tab = head_tab; }
            let attach_head_space = break_spaces_ascii && ascii_head_open
                && ascii_fragment && character == ' ';
            if divides {
                if breaks.as_ref().is_some_and(|breaks| breaks[i] == Break::Hyphen) {
                    word = word.saturating_add(hyphen);
                    ascii_fragment_width = ascii_fragment_width.saturating_add(hyphen);
                }
                longest = longest.max(word);
                word = 0;
                minimum_letter = false;
            }
            if (pre_wrap_ascii || break_spaces_ascii) && (divides || text_breaks::blank(character)) {
                if ascii_head_open {
                    ascii_head = if ascii_fragment { ascii_fragment_width } else { 0 };
                    ascii_head_open = false;
                }
                ascii_fragment_width = 0;
                ascii_fragment = true;
            }
            // Keep precise native Unicode metadata within the existing
            // whole-node shaping ceiling. Placement chunks by UTF8 bytes.
            if !ascii && font.is_some() && i >= crate::text::MAX_SHAPED_CHARACTERS {
                preferred_tab_allowed = false;
            }
            if bounded_wrap && segment_bytes + character.len_utf8() > 4_096 {
                pen = crate::text::Pen::default();
                segment_width = 0;
                segment_bytes = 0;
            }
            // Parts of another level are placed on their own.
            let own = levels.as_ref().and_then(|levels| levels.get(i)).map(|level| level.0[0]);
            if own != level {
                level = own;
                pen = crate::text::Pen::default();
                segment_width = 0;
                segment_bytes = 0;
            }
            let font = if own.is_some_and(|level| level % 2 == 1) { &from_right } else { &font };
            if let Some(places) = places.and_then(|places| places.get(i..)) {
                if segment_bytes == 0 { pen = crate::text::Pen::after(joined(places.iter().map(|level| &level.1))[0]); }
                if places[0].1 != Some(Place::None) { last = places[0].1.unwrap_or(Place::None); }
            }
            let metric_width = if (ascii || native_preserved) && i < crate::text::MAX_SHAPED_CHARACTERS
                && !matches!(character, '\r' | '\n' | '\t') {
                font.as_ref().map(|font| {
                    font.feed_spaced(&mut pen, character, spacing, 0);
                    let next = font.pen_width_joined(&mut pen, matches!(last, Place::First | Place::Middle));
                    let delta = next - segment_width;
                    segment_width = next;
                    segment_bytes += character.len_utf8();
                    delta
                })
            } else { None };
            let separates = SEPARATORS.contains(&character);
            if separates || matches!(character, '\r' | '\n' | '\t') || segment_bytes >= 4_096 {
                pen = crate::text::Pen::default();
                segment_width = 0;
                segment_bytes = 0;
            }
            if !matches!(character, '\r' | '\n') { line_content = true; }
            if matches!(character, ' ' | '\t') {
                if style.white_space == WhiteSpace::BreakSpaces {
                    // A break follows each preserved space/tab, so the
                    // character still belongs to the preceding unbroken
                    // minimum-content fragment. Tab stops start anew
                    // when that fragment moves to its own line.
                    // Emergency units may also break before the retained gap.
                    let gap = if character == '\t' { tab.map_or_else(|| self.tab_advance(if emergency { 0 } else { word }, style, tab_space), |tab| tab.advance(if emergency { 0 } else { word })) } else { advance.saturating_add(if character == ' ' { spacing } else { 0 }).saturating_add(if !emergency && minimum_letter { letter_pair } else { 0 }) };
                    longest = longest.max(if emergency { word.max(gap) } else { word.saturating_add(gap) });
                } else {
                    longest = longest.max(word);
                }
                word = 0;
                minimum_letter = false;
                let placed_gap = if character == '\t' {
                    tab.map_or_else(|| self.tab_advance(line, style, tab_space), |tab| tab.advance(line))
                } else {
                    metric_width.unwrap_or(advance.saturating_add(if character == ' ' { spacing } else { 0 })).saturating_add(letter_pair)
                };
                line = line.saturating_add(placed_gap);
                // Break-spaces can wrap after this space, so its
                // advance belongs to the preceding boundary fragment.
                if attach_head_space { ascii_head = ascii_head.saturating_add(placed_gap); }
            } else if !matches!(character, '\r' | '\n') {
                let width = shaped
                    .as_ref()
                    .map_or_else(|| advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }), |shape| shape.x(i + 1) - shape.x(i));
                let placed_width = metric_width.unwrap_or(width).saturating_add(letter_pair);
                line = line.saturating_add(if matches!(sign, None | Some(Sign::End { always: false })) { placed_width } else { 0 });
                let mut before = word;
                let inside = breaks.as_ref().is_some_and(|breaks| breaks[i] == Break::Inside);
                if emergency && !hidden && !inside && (breaks.is_some() || collapsed_word_character(character)) {
                    longest = longest.max(word);
                    before = 0;
                    let mut buffer = [0; 4];
                    // Digits that share a room are one unit.
                    word = if combining { combine::unit(&letters_of, i, style).map_or(0, |unit| self.shape_from(&unit, style, spacing, false, [false; 2]).map_or(advance, |shape| shape.width())) } else { font.as_ref().map_or_else(|| advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }), |font| font.measure_word_spaced(character.encode_utf8(&mut buffer), spacing)) };
                } else { word = word.saturating_add(if bounded_wrap && !combining { metric_width.unwrap_or(width) } else { width }).saturating_add(if minimum_letter { letter_pair } else { 0 }); }
                if sign.is_some() { word = before; }
                let fragment_width = if sign.is_some() { 0 } else { placed_width.saturating_sub(if minimum_letter { 0 } else { letter_pair }) };
                if !hidden { minimum_letter = true; }
                if pre_wrap_ascii || break_spaces_ascii {
                    ascii_fragment &= breaks.is_some() || collapsed_word_character(character);
                    ascii_fragment_width = ascii_fragment_width.saturating_add(fragment_width);
                }
            }
            // A separator still belongs to the line that it ends.
            if separates || matches!(character, '\r' | '\n') {
                if separates && ascii_head_open {
                    ascii_head = if ascii_fragment { ascii_fragment_width } else { 0 };
                    ascii_head_open = false;
                }
                if separates { (ascii_fragment, ascii_fragment_width) = (true, 0); }
                if first_line.is_none() { first_tab_free = tabs == 0 && preferred_tab_allowed; first_preferred_tab = if preferred_tab_allowed { preferred_tab } else { None }; first_line = Some(line); first_line_content = line_content; }
                else { middle = middle.max(line); }
                longest = longest.max(word);
                preferred = preferred.max(line);
                line = 0;
                word = 0;
                minimum_letter = false;
                line_content = false;
            }
        }
        preferred = preferred.max(line).min(MAX_WIDTH);
        // A line can also end behind the text.
        let behind = if breaks.as_ref().is_some_and(|breaks| breaks.last() == Some(&Break::Hyphen) && breaks.len() > text.chars().count()) { hyphen } else { 0 };
        let ascii_boundaries = !emergency && (pre_wrap_ascii || break_spaces_ascii);
        if ascii_boundaries && ascii_head_open && ascii_fragment { ascii_head = ascii_fragment_width; }
        if !ascii_boundaries { ascii_head = 0; ascii_head_tab = None; }
        // First-line metadata was validated at its forced break;
        // ineligible later lines cannot erase that captured phase.
        if !preferred_tab_allowed || first_line.is_some() { preferred_tab = None; }
        let ascii_tail = if ascii_boundaries && ascii_fragment { ascii_fragment_width } else { 0 };
        if emergency { ascii_head = 0; ascii_head_tab = None; }
        // Preserved whitespace is already part of each fragment width;
        // it never becomes a collapsed pending gap. Only first/last
        // lines join adjacent inline contributions.
        let inline = IntrinsicInline {
            first: first_line.unwrap_or(line).clamp(0, MAX_WIDTH),
            last: line.clamp(0, MAX_WIDTH),
            breaks: first_line.is_some(),
            leading_space: false,
            trailing_space: false,
            leading_space_width: 0,
            trailing_space_width: 0,
            first_letter: self.first_edge(text, style),
            last_letter: self.last_edge(text.chars(), style),
            leading_space_letter: None,
            trailing_space_letter: None,
            first_content: if first_line.is_some() { first_line_content } else { line_content },
            last_content: line_content,
            middle: middle.clamp(0, MAX_WIDTH),
            ascii_word: ascii_word && signs.is_empty(),
            ascii_head: if ascii_word && signs.is_empty() { line.clamp(0, MAX_WIDTH) } else { ascii_head.clamp(0, MAX_WIDTH) },
            ascii_head_tab,
            tabs,
            preferred_tab,
            first_preferred_tab,
            first_tab_free,
            ascii_tail: if ascii_word && signs.is_empty() { line.clamp(0, MAX_WIDTH) } else { ascii_tail.clamp(0, MAX_WIDTH) },
            hyphen: behind,
        };
        (Intrinsic {
            preferred,
            minimum: if matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::BreakSpacesNoWrap) {
                preferred
            } else {
                longest.max(word).min(preferred)
            },
        }, inline)
    }

    #[inline(never)]
    pub(super) fn replaced_intrinsic(&mut self, node: usize, style: &Style, depth: usize) -> Intrinsic {
        let within = |width: i32| width.clamp(0, MAX_WIDTH);
        if self.math(node) {
            let width = within(self.formula_width(node, depth));
            return Intrinsic { preferred: width, minimum: width };
        }
        // The height of a row that stretches the picture is a definite one.
        let known;
        let style = if style.width == Length::Auto && self.stretched_height(node) {
            match self.known_height(node).0 {
                Some(height) => {
                    let mut used = style.clone();
                    used.height = Length::Px(height.saturating_add(if style.border_box { self.content_edges(node, style, 0)[1] } else { 0 }) as f32 / self.zoom);
                    known = used;
                    &known
                }
                None => style,
            }
        } else { style };
        // A definite height gives the width through the ratio. Percentages have
        // no containing block at this stage. They count as not given in the
        // preferred width, and as parts of zero in the smallest one.
        // https://www.w3.org/TR/css-sizing-3/#cyclic-percentage-contribution
        let (whole, most) = (style.width.has_percentage(), style.max_width.as_ref().is_some_and(Length::has_percentage));
        if matches!(self.drawing_size(node), DrawingSize::Shape(..)) && (whole || style.width == Length::Auto) {
            // A drawing with a shape and no size fills any place. Without one
            // it has its smallest sizes, or else the width of the window.
            let mut free = style.clone();
            free.width = Length::Auto;
            if most { free.max_width = None; }
            let least = |size: Length| self.length(size, 0, style).is_some_and(|least| least > 0);
            let room = if least(style.min_width.clone()) || least(style.min_height.clone()) { 0 } else { self.viewport.width };
            let preferred = within(self.image_dimensions_in(node, &free, 0, room, None).0);
            let minimum = if self.length(style.height.clone(), 0, style).is_some() && !style.height.has_percentage() && !whole { preferred }
                else { within(self.image_dimensions_in(node, style, 0, 0, None).0) };
            return Intrinsic { preferred, minimum: minimum.min(preferred) };
        }
        if !whole && !most {
            let width = within(self.image_dimensions(node, style, 0, None).0);
            return Intrinsic { preferred: width, minimum: width };
        }
        let mut free = style.clone();
        if whole { free.width = Length::Auto; }
        if most { free.max_width = None; }
        let preferred = within(self.image_dimensions(node, &free, 0, None).0);
        let mut minimum = within(self.image_dimensions(node, style, 0, None).0);
        // A smallest height reaches the width through the ratio.
        if self.length(style.min_height.clone(), 0, style).is_some_and(|least| least > 0) {
            free.width = Length::Auto;
            free.height = style.min_height.clone();
            free.max_width = None;
            minimum = minimum.max(within(self.image_dimensions(node, &free, 0, None).0));
        }
        Intrinsic { preferred, minimum: minimum.min(preferred) }
    }

    #[inline(never)]
    pub(super) fn control_intrinsic(&mut self, node: usize, kind: Kind, style: &Style) -> Intrinsic {
        let scale = self.scale(style);
        let width = if matches!(kind, Kind::Checkbox | Kind::Radio) {
            (GLYPH_HEIGHT + 4) * scale
        } else if matches!(kind, Kind::Text | Kind::TextArea) {
            (if kind==Kind::TextArea{crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"cols").unwrap_or(""),20) as i32}else{self.doc.attr(node,"size").and_then(|s|s.parse::<i32>().ok()).filter(|n|*n>0).unwrap_or(20)}).clamp(1,200)
                * self.text_width("0", style).max(1)
                + 12
        } else {
            self.caption_width(node, kind, style)
                + if kind == Kind::Select { 36 } else { 20 }
        };
        Intrinsic {
            preferred: width,
            minimum: width,
        }
    }

    pub(super) fn intrinsic(&mut self, node: usize, depth: usize) -> Intrinsic {
        #[cfg(test)]
        depth::tests::note();
        let deep = self.too_deep(depth);
        if deep || self.measure_visits >= limits::budget().visits {
            if self.has_box(node) { self.reached(if deep { LayoutLimit::Depth } else { LayoutLimit::Measurements }, node); }
            if self.grid_budget.measuring { self.grid_budget.measurement_complete = false; }
            return Intrinsic::default();
        }
        if matches!(self.doc.nodes[node].kind, NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment) { return Intrinsic::default(); }
        if let Some(value) = self.intrinsics[node] {
            return value;
        }
        if self.turns.crosses(node) { return self.turned_intrinsic(node, depth); }
        if self.grid_budget.measuring && (!self.grid_budget.measurement_complete || !self.grid_intrinsic_cost(node)) {
            self.grid_budget.measurement_complete = false;
            return Intrinsic::default();
        }
        self.measure_visits += 1;
        let style = self.styles[node].clone();
        if style.display == Display::None || forms::kind(self.doc, node) == Some(Kind::Hidden) {
            return Intrinsic::default();
        }
        let mut inline_info = None;
        let mut value = match &self.doc.nodes[node].kind {
            NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => Intrinsic::default(),
            NodeKind::Text(_) | NodeKind::Cdata(_) if matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) => {
                let laid = self.laid_text(node).unwrap_or(white_space::LaidText::Own(""));
                let text = &*laid;
                let levels = self.known_levels(node).filter(|levels| levels.iter().any(|level| level.0[0] % 2 == 1 || joins(level)));
                let breaks = self.node_breaks(node, text);
                let signs = self.node_signs(node, text);
                let (value, inline) = self.collapsed_text_inline_intrinsic(self.measured_text(node, text), levels.as_deref(), breaks.as_deref(), &signs, &style);
                inline_info = Some(inline);
                value
            }
            NodeKind::Text(_) | NodeKind::Cdata(_) => {
                let text = self.laid_text(node).unwrap_or(white_space::LaidText::Own(""));
                let (value, inline) = self.preserved_text_intrinsic(node, &text, &style);
                inline_info = Some(inline);
                value
            }
            NodeKind::Element { .. } if style.skip_contents => Intrinsic::default(),
            NodeKind::Element { tag, .. } if tag == "img" || self.video(node) || self.canvas(node) || self.vector(node) || self.loaded_image_control(node) => {
                self.replaced_intrinsic(node, &style, depth)
            }
            NodeKind::Element { .. } => {
                if let Some(kind) = forms::kind(self.doc, node) {
                    self.control_intrinsic(node, kind, &style)
                } else if style.display.grid() && style.grid_columns.tracks().is_some() {
                    match self.explicit_grid_intrinsic(node, &style, depth) {
                        Some(value) => value,
                        None => { self.grid_budget.measurement_complete = false; Intrinsic::default() }
                    }
                } else {
                    let row = style.display.flex_container()
                        && matches!(
                            style.flex_direction,
                            FlexDirection::Row | FlexDirection::RowReverse
                        );
                    let (mut line, mut preferred, mut minimum, mut count) =
                        (0i32, 0i32, 0i32, 0usize);
                    let mut all_ascii_word = !style.display.holds_items();
                    let mut has_ascii_word = false;
                    let (mut ascii_head, mut ascii_tail) = (0i32, 0i32);
                    // The room for the one that can show behind the last text.
                    let mut hyphen = 0;
                    let mut ascii_head_tab = None;
                    let mut tabs = 0u8;
                    let mut preferred_tab: Option<(i32, TabStop)> = None;
                    let mut first_preferred_tab = None;
                    let mut first_tab_free = false;
                    let mut preferred_tabs_compatible = true;
                    let mut tab_minimum = 0;
                    let mut ascii_head_open = true;
                    let mut first_line = None;
                    let mut first_line_content = false;
                    let mut line_content = false;
                    let mut middle = 0;
                    let mut pending_space = false;
                    let mut pending_space_width = 0;
                    let mut pending_space_letter = None;
                    let mut first_letter = None;
                    let mut last_letter = None;
                    let mut leading_space_letter = None;
                    let mut leading_space = false;
                    let mut leading_space_width = 0;
                    let mut started = false;
                    // The floats beside the current line.
                    let mut floating = 0i32;
                    let mut collapsed_context = matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
                    for &child in self.layout_children(node) {
                        if self.styles[child].display == Display::None
                            || forms::kind(self.doc, child) == Some(Kind::Hidden)
                            || (matches!(
                                self.styles[child].position,
                                Position::Absolute | Position::Fixed
                            ) && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }))
                        {
                            continue;
                        }
                        if style.display.holds_items()
                            && matches!(&self.doc.nodes[child].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{000c}')))
                        {
                            continue;
                        }
                        if self.ruby.aside(child) || self.outside_marker(child) { continue; }
                        if matches!(&self.doc.nodes[child].kind, NodeKind::Element { tag, .. } if tag == "br")
                        {
                            if first_line.is_none() && preferred_tabs_compatible { first_preferred_tab = preferred_tab; first_tab_free = tabs == 0; }
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            hyphen = 0;
                            if first_line.is_none() { first_line = Some(line); first_line_content = line_content; }
                            else { middle = middle.max(line); }
                            preferred = preferred.max(line.saturating_add(std::mem::take(&mut floating)));
                            line = 0;
                            pending_space = false;
                            last_letter = None;
                            line_content = false;
                            started = true;
                            continue;
                        }
                        let dimensions = self.intrinsic(child, depth + 1);
                        let child_style = &self.styles[child];
                        let mut margin =
                            if matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }) {
                                self.edges(child_style.margin.clone(), 0, child_style, true)
                            } else {
                                [0; 4]
                            };
                        margin[1] = margin[1].saturating_add(self.ruby.fill(child));
                        // Text shares the style record of its parent, but none
                        // of its edges and limits.
                        let element = matches!(self.doc.nodes[child].kind, NodeKind::Element { .. });
                        let dimensions=if row && element {
                            let padding=self.edges(child_style.padding.clone(),0,child_style,false);
                            let border=self.border(child_style,0);
                            let kind=forms::kind(self.doc,child);
                            let edges=if kind.is_some()&&!self.replaced_image(child){if native_button_padding(kind){padding[1]+padding[3]}else{0}}else{padding[1]+padding[3]+border[1]+border[3]};
                            let (base,min,max)=self.flex_main_limits(child_style,edges,(dimensions.preferred-edges).max(0),(dimensions.minimum-edges).max(0),true,None);
                            let contribution=|value:i32|{let mut value=f64::from((value-edges).max(0));if child_style.flex_grow==0.0{value=value.min(base);}if child_style.flex_shrink==0.0{value=value.max(base);} (value.clamp(min,max).ceil()as i32).saturating_add(edges)};
                            Intrinsic{preferred:contribution(dimensions.preferred),minimum:contribution(dimensions.minimum)}
                        } else if (style.display.flex_container() && style.flex_wrap
                                || !style.display.flex_container() && (child_style.display.block_level() || child_style.display.atomic_inline()))
                            && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. })
                            // A picture has its own smallest width.
                            && !self.replaced_image(child)
                            && self.fixed_width(child_style) {
                            // The definite width of a block or inline block contributes its
                            // constrained outer size even when its contents are
                            // empty, as does that of an item in wrapped columns.
                            // Other flex automatic minima keep the separate
                            // content-based calculation above; percentages stay
                            // indefinite during intrinsic sizing. Text inherits
                            // style values but does not own a definite block box.
                            Intrinsic { preferred: dimensions.preferred, minimum: dimensions.preferred }
                        } else { dimensions };
                        let edges = (margin[1] + margin[3]).saturating_add(self.initials.wider(child));
                        let outer = dimensions.preferred.saturating_add(edges);
                        let mut child_min = dimensions.minimum.saturating_add(edges);
                        if child_style.float != css::FloatSide::None && !style.display.holds_items()
                            && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }) {
                            if child_style.clear != css::FloatSide::None { preferred = preferred.max(std::mem::take(&mut floating)); }
                            floating = floating.saturating_add(outer).max(0);
                            minimum = minimum.max(child_min);
                            continue;
                        }
                        if row {
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            hyphen = 0;
                            preferred = preferred.saturating_add(outer);
                            minimum = if style.flex_wrap {
                                minimum.max(child_min)
                            } else {
                                minimum.saturating_add(child_min)
                            };
                            count += 1;
                        } else if style.display.flex_container()
                            || ((style.display.grid() || child_style.display.block_level())
                                && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }))
                        {
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            hyphen = 0;
                            let beside = std::mem::take(&mut floating);
                            preferred = preferred.max(line.saturating_add(beside)).max(outer);
                            // A block with its own flow stands beside the floats.
                            if child_style.clear == css::FloatSide::None && Self::holds_floats(child_style) { preferred = preferred.max(outer.saturating_add(beside)); }
                            line = 0;
                            last_letter = None;
                            minimum = minimum.max(child_min);
                        } else {
                            let unit = self.ruby.unit(child);
                            if unit { child_min = self.ruby.least(child).map_or_else(|| outer.saturating_add(self.ruby.over(child)).max(0), |least| least[1]); }
                            if let Some(mut fragment) = self.intrinsic_inline.get(&child).copied() {
                                // A trailing negative margin can keep a known
                                // phase when it leaves a positive last-line
                                // advance. Negative origins, clamped metrics
                                // and nonpositive suffixes remain unknown.
                                let last_floor = if fragment.breaks { Some(fragment.last) }
                                    else { fragment.preferred_tab.and_then(|(local, tab)|
                                        fragment.last.checked_sub(tab.advance(local))
                                                .and_then(|last| last.checked_add(margin[3]))) };
                                // Translation may consume the entire first
                                // tab's local advance. Stay positive even at
                                // that conservative floor, before any clamp.
                                let trailing_phase = margin[3] >= 0 && margin[1] < 0
                                    && last_floor.and_then(|last| last.checked_add(margin[1]))
                                        .is_some_and(|advance| advance > 0)
                                    && fragment.first.checked_add(margin[3])
                                        .is_some_and(|first| first < MAX_WIDTH)
                                    && dimensions.preferred < MAX_WIDTH
                                    && fragment.first < MAX_WIDTH
                                    && fragment.middle < MAX_WIDTH
                                    && fragment.last < MAX_WIDTH;
                                if margin[1] != 0 || margin[3] != 0 {
                                    fragment.ascii_head = 0;
                                    fragment.ascii_head_tab = None;
                                    // Word boundaries stay split at either edge.
                                    if margin[3] < 0 || margin[1] < 0 && !trailing_phase {
                                        fragment.preferred_tab = None;
                                        fragment.first_preferred_tab = None;
                                        fragment.first_tab_free = false;
                                    }
                                    fragment.ascii_tail = 0;
                                }
                                // A leading margin can consume part of the
                                // first tab advance. Bound the old minimum
                                // contribution by this fragment's translated
                                // own-origin maximum without changing its word
                                // or minimum-boundary producers.
                                // Each margin belongs to one line of a fragment
                                // that a line ends in, not to its longest word.
                                if margin[3] >= 0 && (margin[1] >= 0 || trailing_phase) {
                                    let own_preferred = if fragment.breaks {
                                        let start = fragment.first.saturating_add(margin[3]);
                                        let first = match fragment.first_preferred_tab {
                                            Some((local, tab)) => Some(start
                                                .saturating_add(tab.advance(margin[3].saturating_add(local)))
                                                .saturating_sub(tab.advance(local)).max(0)),
                                            None if margin[3] == 0 || fragment.tabs == 0 || fragment.first_tab_free => Some(start),
                                            None => None,
                                        };
                                        first.map(|first| first.max(fragment.middle)
                                                .max(fragment.last.saturating_add(margin[1])))
                                    } else if margin[3] == 0 { None } else { fragment.preferred_tab.map(|(local, tab)| {
                                        outer
                                            .saturating_add(tab.advance(margin[3].saturating_add(local)))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    }) };
                                    if let Some(own_preferred) = own_preferred {
                                        child_min = child_min.min(own_preferred);
                                    }
                                }
                                if unit && !fragment.breaks {
                                    // No line divides it, and one can end before it.
                                    let apart = self.ends_before(child);
                                    let least = self.ruby.least(child);
                                    let [first, widest, last] = least.unwrap_or([outer, outer.saturating_add(self.ruby.over(child)).max(0), outer]);
                                    (fragment.ascii_word, fragment.ascii_head, fragment.ascii_tail) = (!apart && least.is_none(), if apart { 0 } else { first }, last);
                                    child_min = widest;
                                }
                                let prior_tabs = tabs;
                                let prior_phase = if preferred_tabs_compatible { preferred_tab } else { None };
                                if fragment.tabs > 0 {
                                    if let Some((_, tab)) = fragment.preferred_tab {
                                        if let Some((_, first)) = preferred_tab {
                                            // Leading zero tabs never establish a phase;
                                            // use the first stop that moves the pen.
                                            if first.interval == 0 && tab.interval != 0 {
                                                preferred_tab = None;
                                            } else { preferred_tabs_compatible &= first.preserves_phase(tab); }
                                        }
                                    } else { preferred_tabs_compatible = false; }
                                }
                                tabs = (tabs + fragment.tabs).min(2);
                                let empty = !fragment.first_content && !fragment.last_content
                                    && !fragment.breaks && !fragment.leading_space
                                    && !fragment.trailing_space && outer == 0;
                                let letter_boundary = if pending_space || fragment.leading_space { 0 } else { Edge::between(last_letter, fragment.first_letter) };
                                if !empty {
                                    if !started && fragment.first_content { first_letter = fragment.first_letter; }
                                    let head = if fragment.leading_space { 0 } else { fragment.ascii_head };
                                    if ascii_tail > 0 && (head > 0 || fragment.ascii_head_tab.is_some()) {
                                        let joined = ascii_tail.saturating_add(head).saturating_add(letter_boundary);
                                        let joined = fragment.ascii_head_tab.map_or(joined, |tab| joined.saturating_add(tab.advance(joined)));
                                        minimum = minimum.max(joined);
                                        if fragment.ascii_head_tab.is_some() { tab_minimum = tab_minimum.max(joined); }
                                    }
                                    if ascii_head_open {
                                        ascii_head = ascii_head.saturating_add(head).saturating_add(if has_ascii_word { letter_boundary } else { 0 });
                                        ascii_head_tab = fragment.ascii_head_tab;
                                        ascii_head_open = fragment.ascii_word;
                                    }
                                    ascii_tail = if fragment.ascii_word { ascii_tail.saturating_add(outer).saturating_add(if ascii_tail > 0 { letter_boundary } else { 0 }) }
                                        else if fragment.trailing_space { 0 } else { fragment.ascii_tail };
                                    hyphen = fragment.hyphen;
                                    if hyphen > 0 { minimum = minimum.max(ascii_tail.saturating_add(hyphen)); }
                                }
                                all_ascii_word &= fragment.ascii_word
                                    || (!fragment.first_content && !fragment.last_content
                                        && !fragment.breaks && !fragment.leading_space
                                        && !fragment.trailing_space && outer == 0);
                                has_ascii_word |= fragment.ascii_word;
                                collapsed_context = true;
                                if !started && !leading_space && fragment.leading_space {
                                    leading_space = true;
                                    leading_space_width = fragment.leading_space_width;
                                    leading_space_letter = fragment.leading_space_letter;
                                }
                                let gap = if line_content && fragment.first_content {
                                    let space = if pending_space { pending_space_letter }
                                        else if fragment.leading_space { fragment.leading_space_letter } else { None };
                                    let base = if pending_space { pending_space_width }
                                        else if fragment.leading_space { fragment.leading_space_width } else { 0 };
                                    base.saturating_add(if pending_space || fragment.leading_space {
                                        Edge::between(last_letter, space).saturating_add(Edge::between(space, fragment.first_letter))
                                    } else { letter_boundary })
                                } else { 0 };
                                // Once the first stop aligns, subsequent stops with
                                // compatible intervals retain their phase. Translate
                                // the first stop; word minima stay separate.
                                let outer = if !fragment.breaks {
                                    if let Some((local, tab)) = fragment.preferred_tab {
                                        let combined = line.saturating_add(gap).saturating_add(margin[3]).saturating_add(local);
                                        if preferred_tab.is_none() && preferred_tabs_compatible && first_line.is_none() {
                                            preferred_tab = Some((combined, tab));
                                        }
                                        outer.saturating_add(tab.advance(combined))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    } else { outer }
                                } else { outer };
                                if fragment.breaks {
                                    let origin = line.saturating_add(gap);
                                    let tab_origin = origin.saturating_add(margin[3]);
                                    let first = if let Some((local, tab)) = fragment.first_preferred_tab {
                                        fragment.first.saturating_add(tab.advance(tab_origin.saturating_add(local)))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    } else { fragment.first };
                                    let joined = origin.saturating_add(first).saturating_add(margin[3]);
                                    if first_line.is_none() {
                                        // Keep the earliest effective phase when the
                                        // incoming first line preserves its periods.
                                        first_preferred_tab = match (prior_tabs, prior_phase, fragment.first_preferred_tab) {
                                            (0, _, incoming) => incoming.map(|(local, tab)| (tab_origin.saturating_add(local), tab)),
                                            (_, Some((prefix, first)), Some((local, tab))) => {
                                                if first.interval == 0 && tab.interval != 0 {
                                                    Some((tab_origin.saturating_add(local), tab))
                                                } else if first.preserves_phase(tab) { Some((prefix, first)) }
                                                else { None }
                                            }
                                            (_, Some(first), None) if fragment.tabs == 0 || fragment.first_tab_free => Some(first),
                                            _ => None,
                                        };
                                        first_tab_free = prior_tabs == 0 && (fragment.tabs == 0 || fragment.first_tab_free);
                                        first_line = Some(joined);
                                        first_line_content = line_content || fragment.first_content;
                                    } else { middle = middle.max(joined); }
                                    middle = middle.max(fragment.middle);
                                    preferred = preferred.max(joined.saturating_add(std::mem::take(&mut floating))).max(fragment.middle);
                                    line = fragment.last.saturating_add(margin[1]);
                                    line_content = fragment.last_content;
                                    last_letter = fragment.last_letter;
                                    pending_space = fragment.trailing_space;
                                    pending_space_width = fragment.trailing_space_width;
                                    pending_space_letter = fragment.trailing_space_letter;
                                    started = true;
                                } else {
                                    line = line.saturating_add(gap).saturating_add(outer);
                                    if fragment.last_content {
                                        last_letter = fragment.last_letter;
                                        pending_space = fragment.trailing_space;
                                        pending_space_width = fragment.trailing_space_width;
                                    pending_space_letter = fragment.trailing_space_letter;
                                    } else if !pending_space && (fragment.leading_space || fragment.trailing_space) {
                                        pending_space = true;
                                        pending_space_width = if fragment.leading_space { fragment.leading_space_width }
                                            else { fragment.trailing_space_width };
                                        pending_space_letter = if fragment.leading_space { fragment.leading_space_letter }
                                            else { fragment.trailing_space_letter };
                                    }
                                    line_content |= fragment.last_content;
                                    started |= fragment.first_content;
                                }
                            } else {
                                // Zero-width atomic boxes still consume a pending space.
                                // Empty inline decoration changes the pen, not that state.
                                let content = match &self.doc.nodes[child].kind {
                                    NodeKind::Text(text) | NodeKind::Cdata(text) => !text.is_empty(),
                                    NodeKind::Element { .. } => child_style.display != Display::Inline
                                        || self.replaced_image(child) || self.canvas(child) || self.video(child)
                                        || self.vector(child) || forms::kind(self.doc, child).is_some(),
                                    _ => false,
                                };
                                if content || outer != 0 {
                                    last_letter = None;
                                    tabs = 2;
                                    preferred_tabs_compatible = false;
                                    all_ascii_word = false;
                                    ascii_head_open = false;
                                    ascii_tail = 0;
                                    hyphen = 0;
                                }
                                if pending_space && line_content && content {
                                    line = line.saturating_add(pending_space_width);
                                }
                                line = line.saturating_add(outer);
                                line_content |= content;
                                if content { pending_space = false; started = true; }
                            }
                            minimum = minimum.max(child_min);
                        }
                    }
                    // This bounded whole-word join matches admitted word
                    // continuity. Unsupported Unicode retains its existing
                    // fragment minima until boundary summaries model them.
                    let ascii_word = all_ascii_word && has_ascii_word;
                    if ascii_word { minimum = minimum.max(line); }
                    if (collapsed_context || first_line.is_some()) && style.display == Display::Inline {
                        inline_info = Some(IntrinsicInline {
                            first: first_line.unwrap_or(line).clamp(0, MAX_WIDTH),
                            last: line.clamp(0, MAX_WIDTH),
                            breaks: first_line.is_some(),
                            leading_space,
                            trailing_space: pending_space,
                            leading_space_width,
                            trailing_space_width: pending_space_width,
                            first_letter,
                            last_letter,
                            leading_space_letter,
                            trailing_space_letter: pending_space_letter,
                            first_content: if first_line.is_some() { first_line_content } else { line_content },
                            last_content: line_content,
                            middle: middle.clamp(0, MAX_WIDTH),
                            ascii_word,
                            ascii_head: ascii_head.clamp(0, MAX_WIDTH),
                            ascii_head_tab,
                            tabs,
                            preferred_tab: if preferred_tabs_compatible && first_line.is_none() { preferred_tab } else { None },
                            first_preferred_tab,
                            first_tab_free,
                            ascii_tail: ascii_tail.clamp(0, MAX_WIDTH),
                            hyphen,
                        });
                    }
                    if row {
                        let gap = self.length(style.gap[1].clone(), 0, &style).unwrap_or(0).max(0);
                        let gaps =
                            gap.saturating_mul(count.saturating_sub(1).min(MAX_ENTRIES) as i32);
                        preferred = preferred.saturating_add(gaps);
                        if !style.flex_wrap {
                            minimum = minimum.saturating_add(gaps);
                        }
                    }
                    if style.display.flex_container() && !row && style.flex_wrap {
                        if let Some(columns) = self.column_wrap_intrinsic(node, &style, preferred, depth) {
                            preferred = columns.max(minimum);
                        }
                    }
                    // A newly joined tab minimum is also a lower bound on
                    // preferred width; full mixed-tab max-content joins remain
                    // a separate approximation.
                    let mut preferred = preferred.max(line.saturating_add(floating)).max(tab_minimum).clamp(0, MAX_WIDTH);
                    // Exact single-word contribution: percentage terms resolve
                    // against zero here and the actual inner width at placement.
                    // Complex multi-line intrinsic summaries stay independent.
                    if ascii_word && matches!(style.display,Display::Block|Display::InlineBlock) && !style.text_indent.hanging {
                        let indent=self.length(style.text_indent.length.clone(),0,&style).unwrap_or(0);
                        if indent!=0{preferred=preferred.saturating_add(indent).clamp(0,MAX_WIDTH);minimum=preferred;}
                    }
                    // Inline no-wrap joins the full forced line. It does not
                    // suppress flex-item wrapping or independent grid/table
                    // intrinsic algorithms.
                    let inline_no_wrap = !style.display.flex_container()
                        && !style.display.grid() && !style.display.table()
                        && matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::NoWrap
                            | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap);
                    Intrinsic {
                        preferred,
                        minimum: if inline_no_wrap { preferred } else { minimum.clamp(0, MAX_WIDTH) },
                    }
                }
            }
        };
        if style.display.table() {
            let rows = self.table_rows(node);
            let columns = self.table_columns(&rows, depth);
            let spacing = self
                .length(style.border_spacing[0].clone(), 0, &style)
                .unwrap_or(0)
                .max(0);
            let edges = spacing.saturating_mul((columns.len() + 1) as i32);
            let sum = |widths: &mut dyn Iterator<Item = i32>| widths.fold(0, i32::saturating_add);
            let minimum = sum(&mut columns.iter().map(|col| col.0));
            let preferred = sum(&mut columns.iter().map(|col| col.1));
            let percent = columns.iter().map(|col| col.2).sum::<f32>();
            let fixed = sum(&mut columns.iter().filter(|col| col.2 == 0.0).map(|col| col.1));
            let mut desired = preferred as f32;
            if percent > 0.0 && percent < 1.0 {
                desired = desired.max(fixed as f32 / (1.0 - percent));
            }
            for &(_, width, percent, _) in &columns {
                if percent > 0.0 {
                    desired = desired.max(width as f32 / percent);
                }
            }
            value.minimum = minimum.saturating_add(edges).min(MAX_WIDTH);
            value.preferred = (desired.ceil() as i32).saturating_add(edges).min(MAX_WIDTH);
        }
        if matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
            value = self.lines.width(node, value);
            let undecorated_preferred = value.preferred;
            let padding = self.edges(style.padding.clone(), 0, &style, false);
            let border = self.border(&style, 0);
            let kind = forms::kind(self.doc,node);
            let edges = if kind.is_some() && !self.loaded_image_control(node) {
                if native_button_padding(kind) {padding[1] + padding[3]} else {0}
            } else {
                padding[1] + padding[3] + border[1] + border[3]
            };
            let [most, least] = match self.note_content(node, &style, value, depth) {
                Some(content) => self.contributing(&style, content, edges),
                None => [style.clone(), style.clone()],
            };
            if let Some(width) = self.dimension(most.width.clone(), None, &style, edges) {
                if style.display == Display::TableCell {
                    // A finite cell width constrains its preferred contribution,
                    // while unbreakable content (including a nested table)
                    // remains a floor. Wrappable text need not stay unwrapped.
                    value.minimum = value.minimum.max(width);
                    value.preferred = value.minimum;
                } else {
                    value.preferred = width;
                    value.minimum = value.minimum.min(width);
                }
            }
            value.preferred = self.constrained(
                value.preferred,
                most.min_width.clone(),
                most.max_width.clone(),
                None,
                &style,
                edges,
            );
            // A cell's unbreakable content minimum survives max-width;
            // the preferred contribution above still observes that bound.
            value.minimum = self.constrained(
                value.minimum,
                least.min_width.clone(),
                if style.display == Display::TableCell {
                    None
                } else {
                    least.max_width.clone()
                },
                None,
                &style,
                edges,
            );
            value.preferred = value.preferred.saturating_add(edges).min(MAX_WIDTH);
            value.minimum = value.minimum.saturating_add(edges).min(MAX_WIDTH);
            if let Some(inline) = &mut inline_info {
                if inline.ascii_word {
                    inline.ascii_head = value.preferred;
                    inline.ascii_tail = value.preferred;
                }
                // Nonnegative inline edges retain a known preferred tab phase
                // only when constraints and saturation left its width intact.
                let tab_edges = padding[3] >= 0 && border[3] >= 0
                    && padding[1] >= 0 && border[1] >= 0
                    && undecorated_preferred.checked_add(edges) == Some(value.preferred);
                if tab_edges {
                    let leading = padding[3] + border[3];
                    if inline.breaks {
                        if let Some((local, tab)) = inline.first_preferred_tab {
                            inline.first = inline.first
                                .saturating_add(tab.advance(leading.saturating_add(local)))
                                .saturating_sub(tab.advance(local)).max(0);
                        }
                    } else if let Some((local, tab)) = inline.preferred_tab {
                        value.preferred = value.preferred
                            .saturating_add(tab.advance(leading.saturating_add(local)))
                            .saturating_sub(tab.advance(local)).max(0).min(MAX_WIDTH);
                        // The old minimum cannot exceed this fragment's own
                        // translated maximum; boundary-word producers stay put.
                        value.minimum = value.minimum.min(value.preferred);
                    }
                    inline.preferred_tab = inline.preferred_tab
                        .map(|(local, tab)| (leading.saturating_add(local), tab));
                    inline.first_preferred_tab = inline.first_preferred_tab
                        .map(|(local, tab)| (leading.saturating_add(local), tab));
                }
                // Decorated or resized mixed boxes retain their prior minima.
                if !inline.ascii_word && (edges != 0 || value.preferred != undecorated_preferred) {
                    inline.ascii_head = 0;
                    inline.ascii_head_tab = None;
                    if !tab_edges {
                        inline.preferred_tab = None;
                        inline.first_preferred_tab = None;
                        inline.first_tab_free = false;
                    }
                    inline.ascii_tail = 0;
                }
                inline.first = inline.first.saturating_add(padding[3] + border[3]).min(MAX_WIDTH);
                inline.last = inline.last.saturating_add(padding[1] + border[1]).min(MAX_WIDTH);
                if inline.breaks {
                    // Inline edges occur only at the beginning/end of the box;
                    // intervening complete lines do not inherit both edges.
                    value.preferred = inline.first.max(inline.last).max(inline.middle);
                    value.minimum = value.minimum.min(value.preferred);
                }
            }
        }
        if style.display.table() {
            // A definite table width or max-width cannot reduce CAPMIN. This
            // final border-edge floor also reaches shrink-to-fit ancestors.
            value.minimum = value.minimum.max(self.table_caption_minimum(node, depth));
            value.preferred = value.preferred.max(value.minimum);
        }
        if !self.grid_budget.measuring || self.grid_budget.measurement_complete {
            self.intrinsics[node] = Some(value);
            if let Some(inline) = inline_info { self.intrinsic_inline.insert(node, inline); }
        }
        value
    }
}
