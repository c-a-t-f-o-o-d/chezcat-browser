//! A layout as the content of a screen, and the copy of it for the window.
use super::super::*;
use std::sync::Arc;
use crate::app::page_presentation::shown_page::{Aims, ControlPlace, Edges, Hit, Inset, Part, PartKind, Region, ShownContent, ShownPage, ShownText, Text};

impl ShownText for TextRun {
    fn node(&self) -> usize { self.node }
    fn x(&self) -> i32 { self.x }
    fn y(&self) -> i32 { self.y }
    fn width(&self) -> i32 { self.width() }
    fn height(&self) -> i32 { self.height() }
    fn text(&self) -> &str { &self.text }
    fn separator(&self) -> &'static str { self.separator_before }
    fn quarters(&self) -> u8 { self.quarters }
    fn rtl(&self) -> bool { self.shaped.as_ref().is_some_and(|shape| shape.width() != 0 && shape.x(0) != 0) }
    fn character_at(&self, x: i32) -> usize { self.character_at(x) }
    fn part(&self, start: usize, end: usize) -> (i32, i32) { self.part(start, end) }
}

impl TextRun {
    fn shown(&self, clip: Option<ClipRect>) -> Text {
        let edges = self.shaped.as_ref().map_or_else(|| Text::even(self.scale), |shape| {
            let along: Vec<i32> = (0..=self.text.chars().count()).map(|index| shape.along(index)).collect();
            // The characters of a drawing stand alone. Others can form one
            // character of the reader together.
            let starts = (shape.len() != 0).then(|| shape.stops()).filter(|starts| starts.len() != along.len());
            Edges::Shaped { rtl: shape.width() != 0 && shape.x(0) != 0, along, starts }
        });
        Text {
            node: self.node, x: self.x, y: self.y, width: self.width(), height: self.height(), text: self.text.clone(),
            separator: self.separator_before, clip, edges, quarters: self.quarters,
        }
    }
}

impl ViewportLayout {
    fn place(&self, control: &ControlBox) -> ControlPlace {
        let ControlBox { node, x, y, width, height, scale, rtl, .. } = *control;
        ControlPlace { node, x, y, width, height, scale, rtl, image: control.image.as_ref().map(|image| (image.x, image.y)) }
    }

    /// Without a window every drawing gets its targets.
    fn aims(&self, window: Option<ClipRect>) -> Aims {
        let seen: Vec<usize> = self.hits.iter().filter(|hit| hit.drawing.is_some() && window.is_none_or(|window| {
            let part = ClipRect::new(hit.x, hit.y, hit.width, hit.height).intersect(window);
            part.right > part.left && part.bottom > part.top
        })).map(|hit| hit.node).collect();
        Aims {
            regions: Arc::new(self.hits.iter().map(|hit| Region {
                node: hit.node, area: ClipRect::new(hit.x, hit.y, hit.width, hit.height),
                link: hit.link, control: hit.control, drawing: hit.drawing, own: hit.own,
            }).collect()),
            links: Arc::new(self.target_nodes.iter().copied().zip(self.targets.iter().cloned()).collect()),
            drawings: seen.iter().filter_map(|node| Some((*node, self.drawings.get(node)?.targets()?))).collect(),
            formulas: self.formulas.iter().map(|(node, formula)| (*node, formula.targets().collect())).collect(),
            insets: self.foreign.iter().filter(|(root, _)| seen.contains(root)).map(|(root, contents)| (*root, contents.iter().map(|content| Inset {
                node: content.node, aims: content.page.aims(None), corner: content.corner, area: content.area, placed: content.placed(),
            }).collect())).collect(),
        }
    }

    /// The copy for the window, which shows an area of the page.
    pub(crate) fn shown(&self, window: ClipRect) -> ShownPage {
        ShownPage {
            height: self.height, scroll_width: self.viewport_scroll_width, from_right: self.viewport_from_right, held: self.page_held(), fixed: self.has_fixed_paint(), root: self.root_hit_node,
            limit: ShownContent::reached_limit(self),
            texts: Arc::new(self.runs.iter().enumerate().map(|(index, run)| run.shown(self.run_clip(index))).collect()),
            parts: Arc::new(self.parts().collect()),
            controls: self.controls.iter().map(|control| self.place(control)).collect(),
            summaries: self.rendered_summaries.clone(),
            hints: self.hints.clone(),
            backgrounds: self.background_sources().map(|(node, image)| (node, image.clone())).collect(),
            aims: self.aims(Some(window)),
        }
    }
}

impl ShownContent for ViewportLayout {
    fn height(&self) -> i32 { self.height }
    fn scroll_width(&self) -> i32 { self.viewport_scroll_width }
    fn from_right(&self) -> bool { self.viewport_from_right }
    fn held(&self) -> [bool; 2] { self.page_held() }
    fn has_fixed_paint(&self) -> bool { self.has_fixed_paint() }
    fn root(&self) -> Option<usize> { self.root_hit_node }
    fn reached_limit(&self) -> Option<LayoutLimit> { self.reached_limit.get().map(|reached| reached.limit) }
    fn text_count(&self) -> usize { self.runs.len() }
    fn text(&self, index: usize) -> Option<&dyn ShownText> { self.runs.get(index).map(|run| run as &dyn ShownText) }
    fn text_clip(&self, index: usize) -> Option<ClipRect> { self.run_clip(index) }
    fn parts(&self) -> Box<dyn DoubleEndedIterator<Item = Part> + '_> {
        Box::new(self.items.iter().enumerate().filter_map(|(index, item)| {
            let (kind, x, y, width, height) = match *item {
                PaintItem::Text(text) => {
                    let run = &self.runs[text];
                    (PartKind::Text(text), run.x, run.y, run.width(), run.height())
                }
                PaintItem::Rect { x, y, width, height, .. } | PaintItem::RoundedRect { x, y, width, height, .. } =>
                    (PartKind::Color(self.paint_is_positioned(index)), x, y, width, height),
                PaintItem::Background { node, x, y, width, height, .. } => (PartKind::Background(node), x, y, width, height),
                PaintItem::Image { node, x, y, width, height, .. } => (PartKind::Image(node), x, y, width, height),
                PaintItem::Control(control) => {
                    let control = &self.controls[control];
                    (PartKind::Control(control.node, self.button_icons.get(&control.node).map(|icon| icon.node)),
                        control.x, control.y, control.width, control.height)
                }
                PaintItem::HitBox { .. } => return None,
            };
            Some(Part { kind, area: ClipRect::new(x, y, width, height), clip: self.paint_clip(index) })
        }))
    }
    fn control(&self, node: usize) -> Option<ControlPlace> {
        self.controls.iter().find(|control| control.node == node).map(|control| self.place(control))
    }
    fn backgrounds(&self) -> Box<dyn Iterator<Item = (usize, &css::BackgroundImage)> + '_> { self.background_sources() }
    fn hints(&self) -> &crate::mathml::action::Hints { &self.hints }
    fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>> {
        self.hit_at(x, y).map(|hit| Hit { node: hit.node, control: hit.region.control, link: hit.link })
    }
}
