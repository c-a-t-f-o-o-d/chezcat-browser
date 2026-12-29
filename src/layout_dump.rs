//! Text form of a finished layout: the display list and the hit regions in
//! order, with coordinates. Two layouts that paint and respond alike have the
//! same dump.
use super::*;
use std::fmt::Write;

impl ViewportLayout {
    pub(crate) fn dump(&self) -> String {
        let mut out = String::new();
        let mut line = |text: std::fmt::Arguments| {
            out.write_fmt(text).unwrap();
            out.push('\n');
        };
        let clip = |clip: Option<&Option<ClipRect>>| match clip.copied().flatten() {
            Some(clip) => format!(" clip={},{},{},{}", clip.left, clip.top, clip.right, clip.bottom),
            None => String::new(),
        };
        let fixed = |flags: &[bool], index: usize| if flags.get(index) == Some(&true) { " fixed" } else { "" };
        line(format_args!("height {} scroll {}x{}{}", self.height, self.viewport_scroll_width, self.viewport_scroll_height,
            if self.viewport_from_right { " from the right" } else { "" }));
        for (index, item) in self.items.iter().enumerate() {
            let body = match item {
                PaintItem::Rect { node, x, y, width, height, color, alpha } =>
                    format!("rect n{node} {x},{y} {width}x{height} #{color:06x}/{alpha}"),
                PaintItem::RoundedRect { node, x, y, width, height, color, alpha, radius, border, background_insets } =>
                    format!("rounded n{node} {x},{y} {width}x{height} #{color:06x}/{alpha} r{radius} border={} insets={background_insets:?}", border.is_some()),
                PaintItem::Text(run) => {
                    let run = &self.runs[*run];
                    format!("text n{} {},{} {}x{}{} #{:06x} {:?}", run.node, run.x, run.y, run.width(), run.height(),
                        ["", " right", " over", " left"][usize::from(run.quarters % 4)], run.color, run.text)
                }
                PaintItem::Control(control) => {
                    let control = &self.controls[*control];
                    format!("control n{} {},{} {}x{}", control.node, control.x, control.y, control.width, control.height)
                }
                PaintItem::Background { node, x, y, width, height, presentation, clip_insets, origin_insets, radius, backing_color, .. } =>
                    format!("background n{node} {x},{y} {width}x{height} {presentation:?} clip={clip_insets:?} origin={origin_insets:?} r{radius} on={backing_color:?}"),
                PaintItem::Image { node, x, y, width, height, presentation, radius } =>
                    format!("image n{node} {x},{y} {width}x{height} {presentation:?} r{radius}"),
                PaintItem::HitBox { node, x, y, width, height, link, control } =>
                    format!("box n{node} {x},{y} {width}x{height} link={link:?} control={control:?}"),
            };
            let layer = self.positioned_items.get(index).copied().unwrap_or(0);
            line(format_args!("{body}{}{}{}", if layer == 0 { String::new() } else { format!(" layer={layer}") },
                fixed(&self.fixed_items, index), clip(self.item_clips.get(index))));
        }
        for (index, hit) in self.hits.iter().enumerate() {
            line(format_args!("hit n{} {},{} {}x{} link={:?} control={:?}{}{}", hit.node, hit.x, hit.y, hit.width, hit.height,
                hit.link, hit.control, fixed(&self.fixed_hits, index), clip(self.hit_clips.get(index))));
        }
        for (name, y) in &self.anchors {
            line(format_args!("anchor {name:?} {y}"));
        }
        for (node, rect) in self.border_rects.iter().enumerate() {
            if let Some(rect) = rect {
                line(format_args!("border n{node} {},{} {}x{}{}", rect.x, rect.y, rect.width, rect.height, if rect.fixed { " fixed" } else { "" }));
            }
        }
        out
    }
}
