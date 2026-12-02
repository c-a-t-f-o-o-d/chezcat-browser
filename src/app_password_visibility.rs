//! Observe the existing painted control geometry for password matching.
//! A positive layout size alone does not establish a visible field: authored
//! clipping, translated/fixed placement, ancestor opacity and occlusion matter.
use super::*;
use crate::paint::ClipRect;

impl App {
    pub(super) fn password_visible_nodes(&self) -> Vec<usize> {
        if self.view != View::Page || self.width <= 0 || self.content_bottom() <= self.content_top()
            || self.page.controls.is_empty() || self.page.opacity_unavailable
            || self.page.opacity_unsupported || self.page.opacity_root_background_unsupported
            || self.page.opacity_draw_refused.get() {
            return Vec::new();
        }
        let Some(painted) = self.password_painted_ancestors() else { return Vec::new(); };
        // The renderer/hit model already applies supported translations and
        // adjusts fixed controls and clips when scroll changes. Use exactly
        // those current coordinates; applying transforms again would be wrong.
        // Document painting initially spans the canvas, but an active native
        // scrollbar is then painted over its final 12px and owns those hits.
        let width = if self.max_scroll() > 0 { self.width.saturating_sub(12).max(0) } else { self.width };
        let viewport = ClipRect::new(0, self.scroll, width, self.viewport_height());
        let mut result = Vec::new();
        for (item, paint) in self.page.items.iter().enumerate() {
            let PaintItem::Control(index) = paint else { continue; };
            let Some(control) = self.page.controls.get(*index) else { continue; };
            if !painted.get(control.node).copied().unwrap_or(false)
                || self.page.visual_unavailable.get(control.node).copied().unwrap_or(false)
                || control.width <= 0 || control.height <= 0 {
                continue;
            }
            let mut visible = viewport.intersect(ClipRect::new(
                control.x, control.y, control.width, control.height,
            ));
            if let Some(clip) = self.page.paint_clip(item) {
                visible = visible.intersect(clip);
            }
            if visible.right <= visible.left || visible.bottom <= visible.top {
                continue;
            }
            let x = visible.left + (visible.right - visible.left) / 2;
            let y = visible.top + (visible.bottom - visible.top) / 2;
            // A later native control or authored hit box must not receive a
            // password through a fully covered field. This may conservatively
            // reject a partially covered field; it never guesses an open spot.
            if self.page.control_at(x, y) != Some(control.node) {
                continue;
            }
            if !result.contains(&control.node) { result.push(control.node); }
        }
        result
    }

    fn password_painted_ancestors(&self) -> Option<Vec<bool>> {
        let count = self.document.nodes.len();
        if count == 0 { return None; }
        let mut result = vec![false; count];
        let mut seen = vec![false; count];
        let mut pending = vec![(0usize, 1.0f64)];
        while let Some((node, inherited_opacity)) = pending.pop() {
            let element = self.document.nodes.get(node)?;
            if seen[node] { return None; }
            seen[node] = true;
            let opacity = if node == 0 {
                inherited_opacity
            } else {
                match self.page.computed_properties.read_opacity(node) {
                    Ok(Some(value)) if value.is_finite() && (0.0..=1.0).contains(&value) => {
                        inherited_opacity * value
                    }
                    Ok(None) => inherited_opacity,
                    _ => 0.0,
                }
            };
            result[node] = opacity.is_finite() && opacity > 0.0;
            // Valid native document trees cannot have a frontier larger than
            // their node count. Refuse malformed topology without extra work.
            if pending.len().saturating_add(element.children.len()) > count { return None; }
            for &child in element.children.iter().rev() {
                pending.push((child, opacity));
            }
        }
        Some(result)
    }
}
