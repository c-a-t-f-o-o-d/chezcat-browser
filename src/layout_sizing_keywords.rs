//! Boxes whose sizes are words: `min-content`, `max-content`, `fit-content`
//! and `stretch`. Widths become numbers before the box is laid out. A height
//! that follows the content is known only after that, so its word stays.
//! https://www.w3.org/TR/css-sizing-3/#sizing-values
use super::*;
use css::{Length, SizeKeyword};
use std::sync::Arc;

fn limits_or(limit: &Option<Length>) -> Option<SizeKeyword> {
    limit.as_ref().and_then(Length::keyword)
}

/// Whether the style has a word for its width or for a limit of it.
fn widths(style: &Style) -> bool {
    [&style.width, &style.min_width].into_iter().any(|size| size.keyword().is_some())
        || limits_or(&style.max_width).is_some()
}

fn heights(style: &Style) -> bool {
    [&style.height, &style.min_height].into_iter().any(|size| size.keyword().is_some())
        || limits_or(&style.max_height).is_some()
}

/// Whether a limit of the height follows the content.
pub(super) fn content_limits(style: &Style) -> bool {
    style.min_height.by_content() || style.max_height.as_ref().is_some_and(Length::by_content)
}

/// Width and limits of a box with these widths of its content. `room` is what
/// its place leaves for the content. Without it nothing can be filled.
fn apply_widths(used: &mut Style, content: Option<Intrinsic>, fit: Option<i32>, room: Option<i32>, px: impl Fn(i32) -> Length) {
    let size = |word: SizeKeyword| match word {
        SizeKeyword::Stretch => room,
        SizeKeyword::MinContent => content.map(|content| content.minimum),
        SizeKeyword::MaxContent => content.map(|content| content.preferred),
        SizeKeyword::FitContent => fit,
    }.map(|size| px(size.max(0)));
    for length in [&mut used.width, &mut used.min_width] {
        if let Some(word) = length.keyword() { *length = size(word).unwrap_or(Length::Auto); }
    }
    if let Some(word) = limits_or(&used.max_width) { used.max_width = size(word); }
}

impl Engine<'_> {
    /// Rows, columns and text in a line have no width of their own.
    fn takes_widths(&self, node: usize, style: &Style) -> bool {
        style.display.block_level() || style.display.atomic_inline() || style.display == Display::TableCell
            || self.replaced_image(node) || forms::kind(self.doc, node).is_some()
    }

    /// Whether the smallest and the largest width that the box takes in the
    /// box around it are the same.
    pub(super) fn fixed_width(&self, style: &Style) -> bool {
        matches!(style.width.keyword(), Some(SizeKeyword::MinContent | SizeKeyword::MaxContent))
            || self.dimension(style.width.clone(), None, style, 0).is_some()
    }

    /// The widths of the content of a box without regard to its own width.
    /// `content` is what the measurement found, before the width counted.
    pub(super) fn note_content(&mut self, node: usize, style: &Style, content: Intrinsic, depth: usize) -> Option<Intrinsic> {
        if !widths(style) && style.flex_basis.keyword().is_none() || !self.takes_widths(node, style) { return None; }
        let content = if self.replaced_image(node) {
            let mut free = style.clone();
            (free.width, free.min_width, free.max_width) = (Length::Auto, Length::Auto, None);
            self.replaced_intrinsic(node, &free, depth)
        } else { content };
        let content = Intrinsic { preferred: content.preferred.max(content.minimum), ..content };
        self.content_widths.insert(node, content);
        Some(content)
    }

    /// The styles with which a box counts in the largest and the smallest
    /// width of the box around it.
    /// https://www.w3.org/TR/css-sizing-3/#intrinsic-contribution
    #[inline(never)]
    pub(super) fn contributing(&self, style: &Style, content: Intrinsic, edges: i32) -> [Arc<Style>; 2] {
        [content.preferred, content.minimum].map(|fit| {
            let mut used = style.clone();
            apply_widths(&mut used, Some(content), Some(fit), None, |size| self.css_size(style, size, edges));
            Arc::new(used)
        })
    }

    /// The length that gives this size of the content.
    fn css_size(&self, style: &Style, size: i32, edges: i32) -> Length {
        Length::Px(size.saturating_add(if style.border_box { edges } else { 0 }) as f32 / self.zoom)
    }

    /// The style with numbers instead of the words, as far as they are known
    /// now, or `None` when there is nothing to change. `whole` is the width of
    /// the containing block, and `room` is what is left of it, and of its
    /// height, for the content of this box.
    #[inline(never)]
    pub(super) fn settled(&mut self, node: usize, style: &Style, whole: i32, room: [Option<i32>; 2], edges: [i32; 2], depth: usize) -> Option<Arc<Style>> {
        let (across, down) = (widths(style), heights(style));
        if !across && !down { return None; }
        let mut used = style.clone();
        if across {
            self.intrinsic(node, depth);
            let content = self.content_widths.get(&node).copied();
            let fit = content.map(|content| room[0].map_or(content.preferred, |room|
                room.max(content.minimum).min(content.preferred)));
            apply_widths(&mut used, content, fit, room[0], |size| self.css_size(style, size, edges[0]));
        }
        if down {
            // A picture has a height without a layout.
            let picture = self.replaced_image(node).then(|| {
                let mut free = used.clone();
                (free.height, free.min_height, free.max_height) = (Length::Auto, Length::Auto, None);
                self.image_dimensions(node, &free, whole, None).1
            });
            let size = |length: &Length| match length.keyword() {
                None => length.clone(),
                Some(SizeKeyword::Stretch) => room[1].map_or(Length::Auto, |room| self.css_size(style, room.max(0), edges[1])),
                Some(_) => picture.map_or_else(|| length.clone(), |height| self.css_size(style, height, edges[1])),
            };
            (used.height, used.min_height) = (size(&style.height), size(&style.min_height));
            used.max_height = style.max_height.as_ref().map(size).filter(|limit| *limit != Length::Auto);
        }
        (used.width != style.width || used.min_width != style.min_width || used.max_width != style.max_width
            || used.height != style.height || used.min_height != style.min_height || used.max_height != style.max_height)
            .then(|| Arc::new(used))
    }

    /// The style of a flex item whose starting size is a number too. In a
    /// column the words for the content stay, since only a layout finds it.
    pub(super) fn settled_basis(&mut self, node: usize, style: Arc<Style>, row: bool, room: [Option<i32>; 2], edges: [i32; 2], depth: usize) -> Arc<Style> {
        let Some(word) = style.flex_basis.keyword() else { return style };
        let size = if word == SizeKeyword::Stretch { room[usize::from(!row)] } else if row {
            self.intrinsic(node, depth);
            self.content_widths.get(&node).map(|content| match word {
                SizeKeyword::MinContent => content.minimum,
                SizeKeyword::FitContent => room[0].map_or(content.preferred, |room| room.max(content.minimum).min(content.preferred)),
                _ => content.preferred,
            })
        } else { None };
        let Some(size) = size else { return style };
        let mut used = (*style).clone();
        used.flex_basis = self.css_size(&style, size.max(0), edges[usize::from(!row)]);
        Arc::new(used)
    }

    /// As above, for a box in the flow around it.
    pub(super) fn settled_here(&mut self, node: usize, depth: usize) -> Option<Arc<Style>> {
        let style = &self.styles[node];
        if !widths(style) && !heights(style) || !self.takes_widths(node, style) { return None; }
        let style = style.clone();
        let whole = (self.flow.right - self.flow.left).max(1);
        let margin = self.edges(style.margin.clone(), whole, &style, true);
        let edges = self.content_edges(node, &style, whole);
        let room = [
            Some((whole - margin[1] - margin[3] - edges[0]).max(0)),
            self.flow.definite_height.map(|height| (height - margin[0] - margin[2] - edges[1]).max(0)),
        ];
        self.settled(node, &style, whole, room, edges, depth)
    }

    /// The edges between the content and the outside of the border.
    pub(super) fn content_edges(&self, node: usize, style: &Style, whole: i32) -> [i32; 2] {
        let padding = self.edges(style.padding.clone(), whole, style, false);
        let sides = [padding[1] + padding[3], padding[0] + padding[2]];
        let kind = forms::kind(self.doc, node);
        if kind.is_some() && !self.replaced_image(node) {
            return if native_button_padding(kind) { sides } else { [0; 2] };
        }
        let border = self.border(style, whole);
        [sides[0] + border[1] + border[3], sides[1] + border[0] + border[2]]
    }

    /// Height and limits as numbers for a box that is laid out with them.
    pub(super) fn used_heights(&self, style: &Style, reference: Option<i32>, edges: i32) -> (Length, Length, Option<Length>) {
        let size = |length: &Length| if length.by_content() { Some(length.clone()) } else {
            self.dimension(length.clone(), reference, style, edges).map(|size| Length::Px(size as f32 / self.zoom))
        };
        (size(&style.height).unwrap_or(Length::Auto), size(&style.min_height).unwrap_or(Length::Auto),
            style.max_height.as_ref().and_then(size))
    }

    /// A height within its limits, when that of the content is known.
    pub(super) fn constrained_height(&self, height: i32, content: i32, style: &Style, reference: Option<i32>, edges: i32) -> i32 {
        let limit = |length: &Length| if length.by_content() { Some(content) } else {
            self.dimension(length.clone(), reference, style, edges)
        };
        let low = limit(&style.min_height).unwrap_or(0).clamp(0, MAX_HEIGHT);
        let high = style.max_height.as_ref().and_then(limit).unwrap_or(MAX_HEIGHT).clamp(low, MAX_HEIGHT);
        height.clamp(low, high)
    }
}

#[cfg(test)]
#[path = "layout_sizing_keywords_tests.rs"]
mod tests;
