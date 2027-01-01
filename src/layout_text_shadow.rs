//! Give the text of a line the shadows that its style asks for. They change
//! no place in the layout, and a page does not grow by them.
//! https://www.w3.org/TR/css-text-decor-4/#text-shadow-property
use super::*;
use crate::css::text_shadow::TextShadow;
use crate::text::shadow::{Cast, Casts};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct TextShadows {
    /// An element of the page asks for shadows.
    asked: bool,
    /// Those of the texts so far, by the list and the color of the text. Texts
    /// with the same ones can be drawn together.
    known: HashMap<(usize, u32), Casts>,
}

impl TextShadows {
    pub(super) fn prepare(styles: &[Arc<Style>]) -> Self { Self { asked: styles.iter().any(|style| style.shadows.is_some()), ..Self::default() } }
}

impl Engine<'_> {
    /// Give the texts of a complete line their shadows.
    pub(super) fn cast_shadows(&mut self, atoms: &[usize]) { if self.text_shadows.asked { self.cast_line_shadows(atoms); } }

    #[inline(never)]
    fn cast_line_shadows(&mut self, atoms: &[usize]) {
        for &index in atoms {
            let AtomKind::Text(run) = self.atoms[index].kind else { continue };
            let style = self.styles[self.leaves.runs[run].node].clone();
            if let Some(casts) = self.casts(&style) { self.leaves.runs[run].shadows = Some(casts); }
        }
    }

    /// The shadows of texts with this style, if any can be seen.
    pub(super) fn casts(&mut self, style: &Style) -> Option<Casts> {
        let own = style.shadows.as_ref()?;
        // The styles hold the lists, so a list keeps its place.
        let key = (Arc::as_ptr(own).cast::<TextShadow>() as usize, style.color);
        if !self.text_shadows.known.contains_key(&key) {
            let casts = own.iter().map(|shadow| self.cast(shadow, style)).filter(|cast| cast.color >> 24 != 0).collect();
            self.text_shadows.known.insert(key, casts);
        }
        Some(&self.text_shadows.known[&key]).filter(|casts| !casts.is_empty()).cloned()
    }

    fn cast(&self, shadow: &TextShadow, style: &Style) -> Cast {
        let pixels = |length: &Length| match length {
            Length::Px(pixels) => (pixels * self.zoom).clamp(-10_000.0, 10_000.0),
            other => self.length(other.clone(), (style.font_size * self.zoom).round() as i32, style).unwrap_or(0) as f32,
        };
        let [right, down] = &shadow.offset;
        Cast {
            offset: [pixels(right).round() as i32, pixels(down).round() as i32],
            // https://www.w3.org/TR/css-backgrounds-3/#shadow-blur
            deviation: pixels(&shadow.blur).max(0.0) / 2.0,
            spread: pixels(&shadow.spread).max(0.0),
            color: shadow.color.resolve(style.color | 0xff00_0000), linked: shadow.color.needs_current(), inset: shadow.inset,
        }
    }
}

#[cfg(test)]
#[path = "layout_text_shadow_tests.rs"]
mod tests;
