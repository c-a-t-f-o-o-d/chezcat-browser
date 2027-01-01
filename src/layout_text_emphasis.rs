//! Give the characters of emphasized text their marks. A mark stands at its
//! character like an annotation that is as small as one and centered.
//! https://www.w3.org/TR/css-text-decor-4/#text-emphasis-position-property
use super::*;
use crate::css::{Combine, TextOrientation};
use crate::text::emphasis::{marked, Marks};

#[derive(Default)]
pub(super) struct TextMarks {
    /// An element of the page asks for marks.
    asked: bool,
    shapes: HashMap<usize, std::sync::Arc<Shape>>,
    /// What annotated texts reach above and below the baseline of the line
    /// that is complete, with the range of their atoms.
    annotated: Vec<(std::ops::Range<usize>, [i32; 2])>,
    /// The texts of this line with marks, and where the marks are.
    placed: Vec<(usize, i32)>,
}

impl TextMarks {
    pub(super) fn prepare(styles: &[std::sync::Arc<Style>]) -> Self {
        Self { asked: styles.iter().any(|style| style.emphasis.as_ref().is_some_and(|own| own.text(false).is_some())), ..Self::default() }
    }

    /// Annotations stand between a text and its marks.
    pub(super) fn beyond(&mut self, atoms: std::ops::Range<usize>, around: [i32; 2]) { if self.asked { self.annotated.push((atoms, around)); } }
}

impl Engine<'_> {
    /// Make room for the marks of a line that is complete.
    pub(super) fn reserve_marks(&mut self) { if self.text_marks.asked { self.reserve_line_marks(); } }

    /// Put the marks of a line to their characters, which have their places now.
    pub(super) fn place_marks(&mut self) { if !self.text_marks.placed.is_empty() { self.place_line_marks(); } }

    /// The style of the marks of a text.
    fn mark_style(&self, style: &Style) -> Style {
        let mut own = style.clone();
        own.font_size *= 0.5;
        own.letter_spacing = Length::Px(0.0);
        // They stand upright in lines that run down.
        (own.writing.orientation, own.writing.combine) = (TextOrientation::Upright, Combine::None);
        css::font_settings::apply(&mut own.font_settings, None, "font-variant-east-asian", "ruby");
        own
    }

    fn mark_shape(&mut self, node: usize) -> Option<std::sync::Arc<Shape>> {
        if let Some(known) = self.text_marks.shapes.get(&node) { return Some(known.clone()); }
        let style = self.styles[node].clone();
        let text = style.emphasis.as_deref()?.text(style.writing.mode.typographic())?;
        // More than one character is too much for a mark.
        let text: Vec<char> = text.chars().take(64).collect();
        let text: String = text[..crate::text_graphemes::after(&text, 0)].iter().collect();
        let own = self.mark_style(&style);
        let shape = self.shape_from(&text, &own, 0, false, [false; 2])
            .unwrap_or_else(|| Shape::bitmap_word_spaced(&text, self.scale(&own), 0, own.bold, own.italic));
        let shape = std::sync::Arc::new(shape);
        self.text_marks.shapes.insert(node, shape.clone());
        Some(shape)
    }

    /// The characters of a text that have marks, each with its end. Those that
    /// share the room of one letter are one.
    fn marked_characters(&self, run: &TextRun) -> Vec<[usize; 2]> {
        let characters: Vec<char> = run.text.chars().collect();
        let combined = self.styles[run.node].writing.combining() != Combine::None;
        let mut found: Vec<([usize; 2], bool)> = Vec::new();
        for start in crate::text_graphemes::starts(&characters) {
            let end = crate::text_graphemes::after(&characters, start);
            let own = marked(&characters[start..end]);
            let shares = combined && run.shaped.as_ref().is_some_and(|shape| !shape.advances(start));
            match found.last_mut().filter(|_| shares) {
                Some((range, known)) => { range[1] = end; *known |= own; }
                None => found.push(([start, end], own)),
            }
        }
        found.into_iter().filter(|entry| entry.1).map(|entry| entry.0).collect()
    }

    #[inline(never)]
    fn reserve_line_marks(&mut self) {
        let annotated = std::mem::take(&mut self.text_marks.annotated);
        // The texts of one element have their marks in one row.
        let mut rows: Vec<(usize, Stand, [i32; 2], Vec<(usize, i32)>)> = Vec::new();
        for &index in &self.flow.atoms {
            let atom = &self.atoms[index];
            let AtomKind::Text(run) = atom.kind else { continue };
            let text = &self.leaves.runs[run];
            let style = &self.styles[text.node];
            let wanted = style.emphasis.as_ref().is_some_and(|own| own.text(false).is_some() && own.color.resolve(style.color | 0xff00_0000) >> 24 != 0);
            if !wanted || self.marked_characters(text).is_empty() { continue; }
            let above = atom.ascent.saturating_add(atom.stand.raise);
            let mut around = [above, atom.height.saturating_sub(above)];
            for (_, reach) in annotated.iter().filter(|(range, _)| range.contains(&index)) { around = [around[0].max(reach[0]), around[1].max(reach[1])]; }
            match rows.iter_mut().find(|row| (row.0, row.1) == (text.node, atom.stand) && row.2 == around) {
                Some(row) => row.3.push((run, above)),
                None => rows.push((text.node, atom.stand, around, vec![(run, above)])),
            }
        }
        for (node, stand, mut around, texts) in rows {
            let style = self.styles[node].clone();
            let (Some(asked), Some(shape)) = (style.emphasis.as_deref(), self.mark_shape(node)) else { continue };
            let under = if style.writing.mode.typographic() { asked.left } else { asked.under };
            let height = shape.height();
            let upper = if under { -around[1] } else { around[0].saturating_add(height) };
            let side = &mut around[usize::from(under)];
            *side = side.saturating_add(height);
            for (run, above) in texts { self.text_marks.placed.push((run, above.saturating_sub(upper))); }
            self.make_way(&style, stand, around);
        }
    }

    #[inline(never)]
    fn place_line_marks(&mut self) {
        for (run, top) in std::mem::take(&mut self.text_marks.placed) {
            let text = &self.leaves.runs[run];
            let (node, style) = (text.node, self.styles[text.node].clone());
            let (Some(asked), Some(shape)) = (style.emphasis.as_deref(), self.mark_shape(node)) else { continue };
            let text = &self.leaves.runs[run];
            let middles: Box<[i32]> = self.marked_characters(text).into_iter().map(|[start, end]| text.middle(start, end)).collect();
            self.leaves.runs[run].marks = Some(Box::new(Marks {
                shape, top, middles, color: asked.color.resolve(style.color | 0xff00_0000), linked: asked.color.needs_current(),
            }));
        }
    }
}

#[cfg(test)]
#[path = "layout_text_emphasis_tests.rs"]
mod tests;
