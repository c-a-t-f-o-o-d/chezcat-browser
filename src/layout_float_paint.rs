//! The painting order around floats: the backgrounds of blocks, then the
//! floats, then lines and what stands in them.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/zindex.html#painting-order
use super::*;

/// A box that is painted as a whole within the one around it.
#[derive(Default)]
struct Whole {
    parts: Vec<(Part, Phase)>,
    floats: bool,
}

#[derive(Clone, Copy)]
enum Part { Item(usize), Whole(usize) }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase { Background, Float, Content }

/// What is known about an element: the innermost whole box that holds it.
#[derive(Clone, Copy)]
struct Place { holder: usize, in_float: bool }

impl Engine<'_> {
    /// Whether the element is laid out as a float.
    fn floating(&self, node: usize) -> bool {
        self.styles[node].float != css::FloatSide::None && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. })
            && self.parents[node].is_some_and(|parent| parent != 0
                && !self.styles[parent].display.flex_container() && self.styles[parent].display != Display::Grid)
    }

    /// Whether the element starts a layer, which was sorted before.
    fn layered(&self, node: usize) -> bool {
        self.styles[node].position != Position::Static || self.transform_establishes_cb(node)
    }

    fn painted_whole(&self, node: usize) -> bool {
        matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) && (self.layered(node)
            || self.styles[node].display.atomic_inline() || self.floating(node)
            || self.parents[node].is_some_and(|parent| self.styles[parent].display.flex_container() || self.styles[parent].display == Display::Grid))
    }

    fn whole_around(&self, places: &mut [Option<Place>], node: usize) -> Place {
        let (mut path, mut at) = (Vec::new(), Some(node));
        let mut place = None;
        while let Some(node) = at {
            place = places[node];
            if place.is_some() { break; }
            path.push(node);
            at = self.parents[node];
        }
        for node in path.into_iter().rev() {
            if place.is_none() || self.painted_whole(node) {
                let in_float = self.floating(node) || !self.layered(node) && place.is_some_and(|place| place.in_float);
                place = Some(Place { holder: node, in_float });
            }
            places[node] = place;
        }
        place.unwrap_or(Place { holder: node, in_float: false })
    }

    /// Put the paint of floats between backgrounds and lines. The items are in
    /// the order of their layers, and each layer keeps its place.
    pub(super) fn order_floats(&mut self, budget: Option<&mut css::CssBudget<'_>>) -> Result<(), String> {
        if !self.floated { return Ok(()); }
        let (nodes, count) = (self.doc.nodes.len(), self.layout.items.len());
        if let Some(meter) = budget {
            meter.work(nodes.saturating_mul(2).saturating_add(count.saturating_mul(8)))?;
            meter.copies(nodes.saturating_mul(2 * std::mem::size_of::<Option<Place>>())
                .saturating_add(count.saturating_mul(2 * std::mem::size_of::<PaintItem>() + 8 * std::mem::size_of::<usize>())))?;
        }
        let mut places = vec![None; nodes];
        let mut order: Vec<usize> = Vec::with_capacity(count);
        let mut start = 0;
        while start < count {
            let layer = self.layout.positioned_items[start];
            let end = (start..count).find(|&index| self.layout.positioned_items[index] != layer).unwrap_or(count);
            let holders: Vec<Place> = (start..end).map(|index| self.whole_around(&mut places, self.paint_owner(&self.layout.items[index]))).collect();
            if holders.iter().any(|place| place.in_float) { self.order_layer(&mut places, start, &holders, &mut order); }
            else { order.extend(start..end); }
            start = end;
        }
        fn sorted<T>(values: &mut Vec<T>, order: &[usize]) {
            if values.len() != order.len() { return; }
            let mut from: Vec<Option<T>> = std::mem::take(values).into_iter().map(Some).collect();
            values.extend(order.iter().filter_map(|&index| from[index].take()));
        }
        sorted(&mut self.layout.items, &order);
        sorted(&mut self.layout.fixed_items, &order);
        sorted(&mut self.layout.positioned_items, &order);
        sorted(&mut self.layout.item_clips, &order);
        sorted(&mut self.opacity_items, &order);
        Ok(())
    }

    fn order_layer(&self, places: &mut [Option<Place>], start: usize, holders: &[Place], order: &mut Vec<usize>) {
        let mut wholes = vec![Whole::default()];
        let mut known: HashMap<usize, usize> = HashMap::new();
        let mut path = Vec::new();
        for (offset, place) in holders.iter().enumerate() {
            // The boxes around the item that this layer has not seen yet.
            let mut at = place.holder;
            let mut whole = loop {
                if let Some(&whole) = known.get(&at) { break whole; }
                let Some(parent) = self.parents[at].filter(|_| !self.layered(at)) else { known.insert(at, 0); break 0; };
                path.push(at);
                at = self.whole_around(places, parent).holder;
            };
            while let Some(node) = path.pop() {
                let phase = if self.floating(node) { Phase::Float } else { Phase::Content };
                let id = wholes.len();
                wholes.push(Whole::default());
                wholes[whole].parts.push((Part::Whole(id), phase));
                wholes[whole].floats |= phase == Phase::Float;
                known.insert(node, id);
                whole = id;
            }
            let item = &self.layout.items[start + offset];
            let phase = match item {
                PaintItem::Rect { .. } | PaintItem::RoundedRect { .. } | PaintItem::Background { .. } | PaintItem::HitBox { .. }
                    if self.styles[self.paint_owner(item)].display != Display::Inline => Phase::Background,
                _ => Phase::Content,
            };
            wholes[whole].parts.push((Part::Item(start + offset), phase));
        }
        let mut tasks = vec![Part::Whole(0)];
        while let Some(task) = tasks.pop() {
            match task {
                Part::Item(index) => order.push(index),
                Part::Whole(id) => {
                    let whole = std::mem::take(&mut wholes[id]);
                    if whole.floats {
                        for phase in [Phase::Content, Phase::Float, Phase::Background] {
                            tasks.extend(whole.parts.iter().rev().filter(|part| part.1 == phase).map(|part| part.0));
                        }
                    } else { tasks.extend(whole.parts.iter().rev().map(|part| part.0)); }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "layout_float_paint_tests.rs"]
mod tests;
