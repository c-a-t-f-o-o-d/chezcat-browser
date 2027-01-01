//! Bounded CSSOM scroll offsets from the actual viewport scrolling state.
//!
//! An offset is 0 where the content of the page or of a box starts, and
//! negative to the left of it or above it: in text from right to left and in
//! reversed flex containers.
//! Ordinary non-scrollable CSS axes and genuine no-box elements stay at zero.
//! Native control internals and unmeasured areas remain unavailable. In
//! particular, an extent equal to the client size is not a completeness proof.
//! https://drafts.csswg.org/cssom-view/#dom-element-scrolltop
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}

fn native_scroll_internals(doc: &Document, node: usize) -> bool {
    crate::forms::kind(doc, node).is_some()
        || matches!(
            &doc.nodes[node].kind,
            crate::html::NodeKind::Element { tag, .. }
                if matches!(tag.as_str(), "img" | "video" | "audio" | "canvas" | "iframe"
                    | "object" | "embed" | "option" | "optgroup")
        )
}

impl Geometry {
    /// Read the current offset, or apply an already-converted CSS-pixel value
    /// and return the resulting offset. The caller supplies the validated real
    /// root identity; body is an ordinary element in this standards-only engine.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scroll_offset(
        &mut self,
        doc: &Document,
        forms: &Forms,
        node: usize,
        is_root: bool,
        axis: Axis,
        request: Option<f64>,
        host_work: &mut usize,
        copy_work: &mut usize,
    ) -> Result<f64, String> {
        crate::css::CssBudget::new(host_work, copy_work).work(1)?;
        if !doc.nodes.get(node).is_some_and(|node| {
            node.namespace == crate::html::Namespace::Html
                && matches!(node.kind, crate::html::NodeKind::Element { .. })
        }) {
            return Err("Scroll offsets require a known HTML Element.".into());
        }
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        let request = request.map(|value| if value.is_finite() { value } else { 0.0 });
        if is_root {
            return match axis {
                Axis::X => {
                    if self.nodes.viewport_scroll_unavailable && request.is_some() {
                        return Err("Horizontal viewport scroll range is not measured.".into());
                    }
                    if let Some(value) = request {
                        let pixels = (value * f64::from(self.zoom)).round()
                            .clamp(f64::from(self.viewport_scroll_range_x.0), f64::from(self.viewport_scroll_range_x.1)) as i32;
                        if self.smooth_root_active {
                            self.smooth_root_target.get_or_insert((self.scroll_x, self.scroll)).0 = pixels;
                            return Ok(self.css_scroll_x());
                        }
                        self.smooth_root_target = None;
                        self.pending_instant_root_scroll = true;
                        if pixels != self.scroll_x {
                            self.scroll_x = pixels;
                            self.pending_scroll_x = Some(pixels);
                        }
                    }
                    Ok(self.css_scroll_x())
                }
                Axis::Y => {
                    if let Some(value) = request {
                        let pixels = (value * f64::from(self.zoom))
                            .round()
                            .clamp(0.0, f64::from(self.viewport_max_scroll.max(0)))
                            as i32;
                        if self.smooth_root_active {
                            self.smooth_root_target.get_or_insert((self.scroll_x, self.scroll)).1 = pixels;
                            return Ok(self.css_scroll_y());
                        }
                        self.smooth_root_target = None;
                        self.pending_instant_root_scroll = true;
                        if pixels != self.scroll {
                            self.scroll = pixels;
                            self.pending_scroll = Some(pixels);
                        }
                    }
                    Ok(f64::from(self.scroll) / f64::from(self.zoom))
                }
            };
        }

        let client = self.client(node);
        if client.is_none() && !self.nodes.offset_unavailable.get(node).copied().unwrap_or(true) {
            return Ok(0.0);
        }
        let computed = self.computed_properties.as_ref().ok_or("Scroll offsets require current computed style.")?;
        let overflow = self.nodes.used_overflow(computed, node)
            .map_err(|_| "Scroll offsets require a complete computed overflow value.".to_owned())?;
        let Some(overflow) = overflow else {
            // The shared cascade excludes detached and inert elements.
            return Ok(0.0);
        };
        if native_scroll_internals(doc, node) {
            return Err(
                "Native control or replaced-content scroll offsets are not measured.".into(),
            );
        }
        let value = match axis {
            Axis::X => overflow.x,
            Axis::Y => overflow.y,
        };
        if matches!(
            value,
            crate::css::OverflowValue::Visible | crate::css::OverflowValue::Clip
        ) {
            return Ok(0.0);
        }
        if client.is_none() {
            return Err("Scroll offsets require unmeasured layout fragments.".into());
        }
        let (least, most) = self.nodes.scroll_range(node, axis == Axis::X)
            .ok_or("Nested scroll range requires a measured scrolling area.")?;
        let offsets = if axis == Axis::X { &self.nested_scrolls_x } else { &self.nested_scrolls };
        let previous = offsets.get(&node).copied().unwrap_or(0);
        let next = request.map_or(previous, |value| {
            (value * f64::from(self.zoom)).round()
                .clamp(f64::from(least), f64::from(most)) as i32
        });
        if next != previous {
            let mut budget = crate::css::CssBudget::new(host_work, copy_work);
            budget.work(doc.nodes.len().saturating_add(self.scene_items.saturating_mul(3)))?;
            budget.copies(doc.nodes.len().saturating_mul(
                std::mem::size_of::<usize>() + std::mem::size_of::<bool>()
                    + std::mem::size_of::<Option<crate::layout::VisualBorderRect>>()
            ))?;
            let horizontal = axis == Axis::X;
            self.shift_nested_rects(doc, node, previous.saturating_sub(next), horizontal);
            let (offsets, pending) = if horizontal {
                (&mut self.nested_scrolls_x, &mut self.pending_nested_scrolls_x)
            } else {
                (&mut self.nested_scrolls, &mut self.pending_nested_scrolls)
            };
            if next == 0 { offsets.remove(&node); } else { offsets.insert(node, next); }
            pending.push((node, next));
        }
        Ok(f64::from(next) / f64::from(self.zoom))
    }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollIntoViewBlock {
    Start,
    Center,
    End,
    Nearest,
    /// In the middle, if it is not seen as a whole.
    Focused,
}

impl Geometry {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn smooth_root_scroll_offsets(
        &mut self, doc: &Document, forms: &Forms, root: usize,
        left: Option<f64>, top: Option<f64>, relative: bool,
        host_work: &mut usize, copy_work: &mut usize,
    ) -> Result<(), String> {
        if left.is_none() && top.is_none() { return Ok(()); }
        let left = if let Some(left) = left {
            let origin = if relative { self.scroll_offset(doc, forms, root, true, Axis::X,
                None, host_work, copy_work)? } else { 0.0 };
            Some(origin + left)
        } else { None };
        let top = if let Some(top) = top {
            let origin = if relative { self.scroll_offset(doc, forms, root, true, Axis::Y,
                None, host_work, copy_work)? } else { 0.0 };
            Some(origin + top)
        } else { None };
        self.smooth_root_active = true;
        self.smooth_root_target = None;
        let result = (|| {
            if let Some(left) = left {
                self.scroll_offset(doc, forms, root, true, Axis::X, Some(left), host_work, copy_work)?;
            }
            if let Some(top) = top {
                self.scroll_offset(doc, forms, root, true, Axis::Y, Some(top), host_work, copy_work)?;
            }
            Ok(())
        })();
        self.smooth_root_active = false;
        if result.is_err() { self.smooth_root_target = None; }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn smooth_scroll_into_view(
        &mut self, doc: &Document, forms: &Forms, node: usize, root: usize,
        parents: &[Option<usize>], block: ScrollIntoViewBlock,
        inline: ScrollIntoViewBlock, nearest_container: bool,
        host_work: &mut usize, copy_work: &mut usize,
    ) -> Result<(), String> {
        self.smooth_root_active = true;
        self.smooth_root_target = None;
        let result = self.scroll_into_view(doc, forms, node, root, parents, block, inline,
            nearest_container, host_work, copy_work);
        self.smooth_root_active = false;
        if result.is_err() { self.smooth_root_target = None; }
        result
    }

    /// Align a measured element through its nested scroll containers, then
    /// the root.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scroll_into_view(
        &mut self,
        doc: &Document,
        forms: &Forms,
        node: usize,
        root: usize,
        parents: &[Option<usize>],
        block: ScrollIntoViewBlock,
        inline: ScrollIntoViewBlock,
        nearest_container: bool,
        host_work: &mut usize,
        copy_work: &mut usize,
    ) -> Result<(), String> {
        self.bounding_rect(doc, forms, node, host_work, copy_work)?;
        let measured = if self.nodes.visual_border_rects.is_empty() {
            self.nodes.border_rects.get(node).copied().flatten().map(|rect| rect.fixed)
        } else {
            self.nodes.visual_border_rects.get(node).copied().flatten().map(|rect| rect.fixed)
        };
        let Some(fixed) = measured else { return Ok(()); };
        if fixed { return Ok(()); }
        let margins = self.presentation_snapshot(doc, forms, host_work, copy_work)?
            .read_presentation(node)
            .map_err(|_| "scrollIntoView requires complete computed scroll margin.".to_owned())?
            .ok_or("scrollIntoView requires eligible computed scroll margin.")?
            .scroll_margin;
        let [top_margin, right_margin, bottom_margin, left_margin] = margins
            .map(|value| value.map(f64::from));
        let (Some(top_margin), Some(right_margin), Some(bottom_margin), Some(left_margin)) =
            (top_margin, right_margin, bottom_margin, left_margin) else {
                return Err("scrollIntoView requires resolved scroll margin.".into());
            };
        let alignment = |mode: ScrollIntoViewBlock, position: f64, size: f64, viewport: f64| {
            let start = position;
            let end = position + size - viewport;
            match mode {
                ScrollIntoViewBlock::Start => start,
                ScrollIntoViewBlock::Focused if position >= 0.0 && position + size <= viewport => 0.0,
                ScrollIntoViewBlock::Center | ScrollIntoViewBlock::Focused => (start + end) / 2.0,
                ScrollIntoViewBlock::End => end,
                ScrollIntoViewBlock::Nearest => {
                    let far = position + size;
                    if (position >= 0.0 && far <= viewport)
                        || (position < 0.0 && far > viewport)
                    {
                        0.0
                    } else if position < 0.0 {
                        if size <= viewport { start } else { end }
                    } else if size <= viewport {
                        end
                    } else {
                        start
                    }
                }
            }
        };
        // Where the scrolling box is written from right to left, the start of
        // the element meets the right side of the box.
        // https://drafts.csswg.org/cssom-view/#element-scrolling-members
        let sideways = |rtl: bool| match inline {
            ScrollIntoViewBlock::Start if rtl => ScrollIntoViewBlock::End,
            ScrollIntoViewBlock::End if rtl => ScrollIntoViewBlock::Start,
            other => other,
        };
        let padding = |sides: [Option<(f32, f32)>; 4], width: f64, height: f64| -> Result<[f64; 4], String> {
            let mut resolved = [0.0; 4];
            for (index, side) in sides.into_iter().enumerate() {
                let (pixels, percentage) = side.ok_or("scrollIntoView requires resolved scroll padding.")?;
                let reference = if index == 0 || index == 2 { height } else { width };
                let value = f64::from(pixels) + f64::from(percentage) * reference / 100.0;
                if !value.is_finite() { return Err("scrollIntoView requires finite scroll padding.".into()); }
                resolved[index] = value.clamp(0.0, 100_000.0);
            }
            Ok(resolved)
        };
        let mut ancestor = parents.get(node).copied().flatten();
        let mut depth = 0usize;
        while let Some(parent) = ancestor {
            depth += 1;
            if depth > doc.nodes.len() || parent >= doc.nodes.len() {
                return Err("scrollIntoView ancestor chain exceeds the document limit.".into());
            }
            crate::css::CssBudget::new(host_work, copy_work).work(1)?;
            if parent != 0 && parent != root
                && matches!(doc.nodes[parent].kind, crate::html::NodeKind::Element { .. })
            {
                if doc.nodes[parent].namespace != crate::html::Namespace::Html {
                    return Err("Ancestor scrolling in a foreign namespace is not measured.".into());
                }
                let computed = self.computed_properties.as_ref().ok_or("scrollIntoView requires current computed style.")?;
                let overflow = self.nodes.used_overflow(computed, parent)
                    .map_err(|_| "scrollIntoView requires a complete computed overflow value.".to_owned())?;
                let horizontal = overflow.is_some_and(|value| value.x.scrollable());
                let vertical = overflow.is_some_and(|value| value.y.scrollable());
                if horizontal || vertical {
                    let client = self.client(parent)
                        .ok_or("Nested scrollIntoView requires a measured client box.")?;
                    let scroll_width = if horizontal {
                        self.nodes.scroll_widths.get(parent).copied().flatten()
                            .ok_or("Nested scrollIntoView requires measured forward horizontal range.")?
                    } else { client.width };
                    let scroll_height = if vertical {
                        self.nodes.scroll_heights.get(parent).copied().flatten()
                            .ok_or("Nested scrollIntoView requires measured forward vertical range.")?
                    } else { client.height };
                    let move_x = horizontal && scroll_width > client.width;
                    let move_y = vertical && scroll_height > client.height;
                    if move_x || move_y {
                        if self.smooth_root_active {
                            return Err("Smooth nested scrollIntoView requires measured animation support.".into());
                        }
                        if client.width <= 0 || client.height <= 0 {
                            return Err("Nested scrollIntoView requires positive client dimensions.".into());
                        }
                        let [target_x, target_y, target_width, target_height] =
                            self.bounding_rect(doc, forms, node, host_work, copy_work)?;
                        let [panel_x, panel_y, _, _] =
                            self.bounding_rect(doc, forms, parent, host_work, copy_work)?;
                        let zoom = f64::from(self.zoom);
                        let left = panel_x + f64::from(client.left) / zoom;
                        let top = panel_y + f64::from(client.top) / zoom;
                        let right = left + f64::from(client.width) / zoom;
                        let viewport_width = f64::from(client.width) / zoom;
                        let viewport_height = f64::from(client.height) / zoom;
                        let panel = self.computed_properties.as_ref()
                            .ok_or("Nested scrollIntoView requires current computed style.")?
                            .read_presentation(parent)
                            .map_err(|_| "Nested scrollIntoView requires complete scroll padding.".to_owned())?
                            .ok_or("Nested scrollIntoView requires eligible scroll padding.")?;
                        let (panel_padding, inline) = (panel.scroll_padding, sideways(panel.rtl));
                        let [pad_top, pad_right, pad_bottom, pad_left] =
                            padding(panel_padding, viewport_width, viewport_height)?;
                        if (move_x && pad_left + pad_right >= viewport_width)
                            || (move_y && pad_top + pad_bottom >= viewport_height) {
                            return Err("Nested scrollIntoView requires a positive padded scrollport.".into());
                        }
                        let target_left = target_x - left - left_margin - pad_left;
                        if move_x {
                            let delta = alignment(inline, target_left, target_width + left_margin + right_margin, viewport_width - pad_left - pad_right);
                            if delta != 0.0 {
                                let current = self.scroll_offset(doc, forms, parent, false, Axis::X,
                                    None, host_work, copy_work)?;
                                self.scroll_offset(doc, forms, parent, false, Axis::X,
                                    Some(current + delta), host_work, copy_work)?;
                            }
                        } else if target_x - left_margin < left + pad_left - 0.000001
                            || target_x + target_width + right_margin > right - pad_right + 0.000001
                        {
                            return Err("Horizontal nested scrollIntoView alignment is not measured.".into());
                        }
                        if move_y {
                            let delta = alignment(block, target_y - top - top_margin - pad_top, target_height + top_margin + bottom_margin,
                                viewport_height - pad_top - pad_bottom);
                            let current = self.scroll_offset(doc, forms, parent, false, Axis::Y,
                                None, host_work, copy_work)?;
                            self.scroll_offset(doc, forms, parent, false, Axis::Y,
                                Some(current + delta), host_work, copy_work)?;
                        }
                        if nearest_container { return Ok(()); }
                    }
                }
            }
            ancestor = parents.get(parent).copied().flatten();
        }
        let [x, y, width, height] = self.bounding_rect(doc, forms, node, host_work, copy_work)?;
        let viewport_width = f64::from(self.width) / f64::from(self.zoom);
        let viewport_height = f64::from(self.height) / f64::from(self.zoom);
        let root_padding = self.computed_properties.as_ref()
            .ok_or("Viewport scrollIntoView requires current computed style.")?
            .read_presentation(root)
            .map_err(|_| "Viewport scrollIntoView requires complete scroll padding.".to_owned())?
            .ok_or("Viewport scrollIntoView requires eligible scroll padding.")?
            .scroll_padding;
        let [pad_top, pad_right, pad_bottom, pad_left] =
            padding(root_padding, viewport_width, viewport_height)?;
        if pad_top + pad_bottom >= viewport_height || pad_left + pad_right >= viewport_width {
            return Err("Viewport scrollIntoView requires a positive padded scrollport.".into());
        }
        if self.nodes.viewport_scroll_unavailable {
            return Err("Horizontal viewport scroll range is not measured.".into());
        }
        let target_x = self.css_scroll_x() + alignment(sideways(self.nodes.viewport_from_right), x - left_margin - pad_left,
            width + left_margin + right_margin, viewport_width - pad_left - pad_right);
        self.scroll_offset(doc, forms, root, true, Axis::X, Some(target_x), host_work, copy_work)?;
        let target = self.css_scroll_y() + alignment(block, y - top_margin - pad_top, height + top_margin + bottom_margin, viewport_height - pad_top - pad_bottom);
        self.scroll_offset(doc, forms, root, true, Axis::Y, Some(target), host_work, copy_work)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(body: &str, zoom: f32) -> (Document, Forms, Geometry) {
        let doc = crate::html::parse(&format!(
            "<html id=root><head><style>body{{margin:0}}</style></head><body id=body>{body}</body></html>"
        ));
        let forms = Forms::new(&doc);
        let geometry = Geometry::new(
            320,
            80,
            zoom,
            &HashMap::new(),
            HashMap::new(),
            &Book::empty(),
        );
        (doc, forms, geometry)
    }

    fn node(doc: &Document, id: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some(id))
            .unwrap()
    }

    fn access(
        geometry: &mut Geometry,
        doc: &Document,
        forms: &Forms,
        id: &str,
        axis: Axis,
        request: Option<f64>,
    ) -> Result<f64, String> {
        geometry.scroll_offset(
            doc,
            forms,
            node(doc, id),
            id == "root",
            axis,
            request,
            &mut 64_000_000,
            &mut 64_000_000,
        )
    }

    #[test]
    fn scroll_offset_geometry_root_y_moves_immediately_with_fractional_css_readback_and_clamps() {
        let (doc, forms, mut geometry) = fixture("<div style='height:600px'></div>", 1.5);
        assert_eq!(
            access(&mut geometry, &doc, &forms, "root", Axis::Y, None).unwrap(),
            0.0
        );
        assert!(geometry.viewport_max_scroll > 0);
        let one_pixel = 1.0 / f64::from(geometry.zoom);
        assert_eq!(
            access(
                &mut geometry,
                &doc,
                &forms,
                "root",
                Axis::Y,
                Some(one_pixel)
            )
            .unwrap(),
            one_pixel
        );
        assert_eq!(geometry.pending_scroll, Some(1));
        assert_eq!(
            access(&mut geometry, &doc, &forms, "root", Axis::Y, None).unwrap(),
            one_pixel
        );
        assert_eq!(geometry.pending_scroll, Some(1));

        let maximum = f64::from(geometry.viewport_max_scroll) / f64::from(geometry.zoom);
        assert_eq!(
            access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(f64::MAX)).unwrap(),
            maximum
        );
        assert_eq!(geometry.pending_scroll, Some(geometry.viewport_max_scroll));
        assert_eq!(
            access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(-10.0)).unwrap(),
            0.0
        );
        assert_eq!(geometry.pending_scroll, Some(0));
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            access(
                &mut geometry,
                &doc,
                &forms,
                "root",
                Axis::Y,
                Some(one_pixel),
            )
            .unwrap();
            assert_eq!(
                access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(value)).unwrap(),
                0.0
            );
            assert_eq!(geometry.pending_scroll, Some(0));
        }
    }

    #[test]
    fn scroll_offset_geometry_root_x_range_preserves_y_and_pending() {
        let (doc, forms, mut geometry) =
            fixture("<div style='height:600px;width:900px'></div>", 1.0);
        access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(25.0)).unwrap();
        for request in [None, Some(0.0), Some(f64::NAN), Some(f64::INFINITY)] {
            assert_eq!(
                access(&mut geometry, &doc, &forms, "root", Axis::X, request).unwrap(),
                0.0
            );
        }
        assert_eq!(access(&mut geometry, &doc, &forms, "root", Axis::X, Some(1.0)).unwrap(), 1.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "root", Axis::X, Some(-4.0)).unwrap(), 0.0);
        assert_eq!((geometry.scroll_x, geometry.pending_scroll_x), (0, Some(0)));
        assert_eq!((geometry.scroll, geometry.pending_scroll), (25, Some(25)));
    }

    #[test]
    fn unmeasured_root_horizontal_range_allows_offset_read_but_refuses_write() {
        let (doc, forms, mut geometry) = fixture("<div style='height:600px'></div>", 1.0);
        geometry.ensure_layout(&doc, &forms, &mut 64_000_000, &mut 64_000_000).unwrap();
        std::sync::Arc::make_mut(&mut geometry.nodes).viewport_scroll_unavailable = true;
        assert_eq!(access(&mut geometry, &doc, &forms, "root", Axis::X, None).unwrap(), 0.0);
        let before = (geometry.scroll_x, geometry.pending_scroll_x);
        assert!(access(&mut geometry, &doc, &forms, "root", Axis::X, Some(1.0))
            .unwrap_err().contains("Horizontal viewport scroll range is not measured"));
        assert_eq!((geometry.scroll_x, geometry.pending_scroll_x), before);
    }

    #[test]
    fn scroll_offset_geometry_non_scrollable_axes_and_no_boxes_are_zero_without_body_aliasing() {
        let (mut doc, forms, mut geometry) = fixture(
            "<div id=visible style='width:40px;height:20px'><div style='width:200px;height:200px'></div></div><div id=clip style='overflow:clip;width:40px;height:20px'><div style='width:200px;height:200px'></div></div><span id=inline>Inline</span><div id=hidden style='display:none;overflow:auto'></div><input id=hidden-input type=hidden><div id=detached style='overflow:auto'></div>", 1.0);
        let detached = node(&doc, "detached");
        for entry in &mut doc.nodes {
            entry.children.retain(|&child| child != detached);
        }
        access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(30.0)).unwrap();
        for id in [
            "body",
            "visible",
            "clip",
            "inline",
            "hidden",
            "hidden-input",
            "detached",
        ] {
            for axis in [Axis::X, Axis::Y] {
                assert_eq!(
                    access(&mut geometry, &doc, &forms, id, axis, None).unwrap(),
                    0.0,
                    "{id} {axis:?}"
                );
                assert_eq!(
                    access(&mut geometry, &doc, &forms, id, axis, Some(55.5)).unwrap(),
                    0.0,
                    "{id} {axis:?}"
                );
            }
        }
        assert_eq!(geometry.scroll, 30);
    }

    #[test]
    fn scroll_offset_geometry_nested_axes_keep_native_internals_unavailable() {
        let (doc, forms, mut geometry) = fixture(
            "<div id=hidden style='overflow:hidden;width:40px;height:20px'><div style='width:200px;height:200px'></div></div><div id=fit style='overflow:auto;width:40px;height:20px'></div><div id=reverse style='overflow:auto;display:flex;flex-direction:column-reverse;height:20px'><div style='height:80px;flex:none'></div></div><input id=input value=editing><textarea id=textarea>Text</textarea><button id=button>Choose</button>", 1.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "hidden", Axis::X, Some(3.0)).unwrap(), 3.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "hidden", Axis::X, None).unwrap(), 3.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "fit", Axis::X, Some(3.0)).unwrap(), 0.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::X, Some(3.0)).unwrap(), 0.0);
        for id in ["input", "textarea", "button"] {
            assert!(access(&mut geometry, &doc, &forms, id, Axis::X, None).is_err(), "{id} X");
            assert!(access(&mut geometry, &doc, &forms, id, Axis::X, Some(3.0)).is_err(), "{id} X write");
        }
        assert_eq!(access(&mut geometry, &doc, &forms, "hidden", Axis::Y, None).unwrap(), 0.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "hidden", Axis::Y, Some(3.0)).unwrap(), 3.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "hidden", Axis::Y, None).unwrap(), 3.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "fit", Axis::Y, Some(3.0)).unwrap(), 0.0);
        // The last row of a reversed column is at its start.
        for (asked, got) in [(None, 0.0), (Some(3.0), 0.0), (Some(-3.0), -3.0), (Some(-90.0), -60.0), (Some(0.0), 0.0)] {
            assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::Y, asked).unwrap(), got);
        }
        for id in ["input", "textarea", "button"] {
            assert!(access(&mut geometry, &doc, &forms, id, Axis::Y, None).is_err(), "{id} Y");
            assert!(access(&mut geometry, &doc, &forms, id, Axis::Y, Some(3.0)).is_err(), "{id} Y write");
        }
        let reverse = node(&doc, "reverse");
        assert_eq!(geometry.take_nested_scroll_requests(), vec![(node(&doc, "hidden"), 3), (reverse, -3), (reverse, -60), (reverse, 0)]);
        assert_eq!(geometry.take_nested_scroll_x_requests(), vec![(node(&doc, "hidden"), 3)]);
        assert_eq!((geometry.scroll, geometry.pending_scroll), (0, None));
    }


    #[test]
    fn a_reversed_row_scrolls_to_the_left() {
        let (doc, forms, mut geometry) = fixture(
            "<div id=reverse style='display:flex;flex-direction:row-reverse;overflow:auto;width:40px;height:20px'><div style='width:200px;height:20px;flex:none'></div></div>", 1.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::X, None).unwrap(), 0.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::X, Some(10.0)).unwrap(), 0.0);
        assert!(geometry.nested_scrolls_x().is_empty());
        assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::X, Some(-10.0)).unwrap(), -10.0);
        assert_eq!(access(&mut geometry, &doc, &forms, "reverse", Axis::X, Some(-900.0)).unwrap(), -160.0);
    }

    #[test]
    fn nested_scroll_range_revalidates_after_style_change() {
        let (doc, forms, mut geometry) = fixture(
            "<link id=sheet rel=stylesheet href=theme.css><div id=panel><div id=content style='height:300px'></div></div>",
            1.0,
        );
        let sheet = node(&doc, "sheet");
        geometry.set_stylesheet(sheet, Some("#panel{width:40px;height:20px;overflow:auto}"));
        assert_eq!(access(&mut geometry, &doc, &forms, "panel", Axis::Y, Some(50.0)).unwrap(), 50.0);
        let child = node(&doc, "content");
        let moved = geometry.bounding_rect(&doc, &forms, child, &mut 64_000_000, &mut 64_000_000).unwrap()[1];
        geometry.set_stylesheet(sheet, Some("#panel{width:40px;height:280px;overflow:auto}"));
        assert_eq!(access(&mut geometry, &doc, &forms, "panel", Axis::Y, None).unwrap(), 20.0);
        geometry.set_stylesheet(sheet, Some("#panel{width:40px;height:20px;overflow:visible}"));
        assert_eq!(access(&mut geometry, &doc, &forms, "panel", Axis::Y, None).unwrap(), 0.0);
        assert!(geometry.nested_scrolls().is_empty());
        let restored = geometry.bounding_rect(&doc, &forms, child, &mut 64_000_000, &mut 64_000_000).unwrap()[1];
        assert_eq!(restored, moved + 50.0);
    }

    #[test]
    fn scroll_offset_geometry_cache_hits_debit_one_lookup_and_zero_copy_work() {
        let (doc, forms, mut geometry) = fixture("<div id=box></div>", 1.0);
        access(&mut geometry, &doc, &forms, "box", Axis::Y, None).unwrap();
        let (mut work, mut copies) = (1, 0);
        assert_eq!(
            geometry
                .scroll_offset(
                    &doc,
                    &forms,
                    node(&doc, "box"),
                    false,
                    Axis::Y,
                    None,
                    &mut work,
                    &mut copies
                )
                .unwrap(),
            0.0
        );
        assert_eq!((work, copies), (0, 0));
        assert!(geometry
            .scroll_offset(
                &doc,
                &forms,
                node(&doc, "box"),
                false,
                Axis::Y,
                None,
                &mut work,
                &mut copies
            )
            .is_err());
        assert_eq!((geometry.scroll, geometry.pending_scroll), (0, None));
    }

    #[test]
    fn scroll_offset_geometry_uses_current_admitted_styles_and_viewport_after_invalidation() {
        let (doc, forms, mut geometry) = fixture(
            "<link id=sheet rel=stylesheet href=theme.css><div id=box style='width:40px;height:20px'></div>", 1.0);
        let sheet = node(&doc, "sheet");
        geometry.set_stylesheet(
            sheet,
            Some("#box{overflow:visible}@media(min-width:400px){#box{overflow:auto}}"),
        );
        assert_eq!(
            access(&mut geometry, &doc, &forms, "box", Axis::X, None).unwrap(),
            0.0
        );
        geometry.update(640, 80, 1.0, HashMap::new());
        assert_eq!(access(&mut geometry, &doc, &forms, "box", Axis::X, None).unwrap(), 0.0);
        geometry.set_stylesheet(sheet, Some("#box{overflow:clip}"));
        assert_eq!(
            access(&mut geometry, &doc, &forms, "box", Axis::X, None).unwrap(),
            0.0
        );
        assert_eq!((geometry.scroll, geometry.pending_scroll), (0, None));
    }

    #[test]
    fn scroll_offset_geometry_refused_overflow_cannot_become_a_zero_fallback() {
        let many = crate::css::overflowing_map();
        let (doc, forms, mut geometry) = fixture(&format!(
            "<div style='height:600px'></div><div id=blocked style='{many}overflow:var(--large)'></div><div id=neighbor style='overflow:clip'></div>"
        ), 1.0);
        access(&mut geometry, &doc, &forms, "root", Axis::Y, Some(25.0)).unwrap();
        for axis in [Axis::X, Axis::Y] {
            assert!(access(&mut geometry, &doc, &forms, "blocked", axis, None).is_err());
            assert!(access(&mut geometry, &doc, &forms, "blocked", axis, Some(8.0)).is_err());
            assert_eq!(
                access(&mut geometry, &doc, &forms, "neighbor", axis, None).unwrap(),
                0.0
            );
        }
        assert_eq!((geometry.scroll, geometry.pending_scroll), (25, Some(25)));
    }

    #[test]
    fn scroll_into_view_moves_a_reversed_row() {
        let (doc, forms, mut geometry) = fixture(
            "<div id=panel style='display:flex;flex-direction:row-reverse;overflow:auto;width:40px;height:20px'><div id=target style='width:200px;height:20px;flex:none'></div></div>",
            1.0,
        );
        let root = node(&doc, "root");
        let target = node(&doc, "target");
        let mut parents = vec![None; doc.nodes.len()];
        for (parent, item) in doc.nodes.iter().enumerate() {
            for &child in &item.children { parents[child] = Some(parent); }
        }
        let mut place = |inline| {
            geometry.scroll_into_view(&doc, &forms, target, root, &parents,
                ScrollIntoViewBlock::Nearest, inline, true, &mut 64_000_000, &mut 64_000_000).unwrap();
            geometry.nested_scrolls_x().get(&node(&doc, "panel")).copied().unwrap_or(0)
        };
        // A wide element that covers the box is in view. The text goes from
        // left to right, so its start is at the left.
        assert_eq!(place(ScrollIntoViewBlock::Nearest), 0);
        assert_eq!(place(ScrollIntoViewBlock::Start), -160);
        assert_eq!(place(ScrollIntoViewBlock::End), 0);
    }

    #[test]
    fn scroll_into_view_nearest_moves_measured_root_horizontally() {
        let (doc, forms, mut geometry) = fixture(
            "<div id=target style='position:absolute;left:500px;top:20px;width:40px;height:20px'></div>",
            1.0,
        );
        let root = node(&doc, "root");
        let target = node(&doc, "target");
        let mut parents = vec![None; doc.nodes.len()];
        for (parent, item) in doc.nodes.iter().enumerate() {
            for &child in &item.children { parents[child] = Some(parent); }
        }
        geometry.scroll_into_view(&doc, &forms, target, root, &parents,
            ScrollIntoViewBlock::Nearest, ScrollIntoViewBlock::Nearest, false, &mut 64_000_000, &mut 64_000_000).unwrap();
        assert_eq!((geometry.scroll_x, geometry.pending_scroll_x), (220, Some(220)));
        assert_eq!((geometry.scroll, geometry.pending_scroll), (0, None));
    }

    #[test]
    fn scroll_into_view_explicit_inline_clamps_at_root_origin() {
        let (doc, forms, mut geometry) = fixture(
            "<div id=target style='position:absolute;left:20px;top:20px;width:40px;height:20px'></div><div style='position:absolute;left:900px;top:0;width:20px;height:20px'></div>",
            1.0,
        );
        let root = node(&doc, "root");
        let target = node(&doc, "target");
        let mut parents = vec![None; doc.nodes.len()];
        for (parent, item) in doc.nodes.iter().enumerate() {
            for &child in &item.children { parents[child] = Some(parent); }
        }
        geometry.ensure_layout(&doc, &forms, &mut 64_000_000, &mut 64_000_000).unwrap();
        assert!(geometry.nodes.viewport_scroll_width > geometry.width);
        geometry.scroll_into_view(&doc, &forms, target, root, &parents,
            ScrollIntoViewBlock::Nearest, ScrollIntoViewBlock::Center, false,
            &mut 64_000_000, &mut 64_000_000).unwrap();
        assert_eq!(geometry.scroll_x, 0);
        assert!(geometry.nested_scrolls_x().is_empty());
        assert_eq!((geometry.scroll, geometry.pending_scroll), (0, None));
    }

    #[test]
    fn scroll_into_view_geometry_block_modes() {
        let (doc, forms, mut geometry) = fixture(
            "<div style='height:1200px'></div><div id=target style='position:absolute;top:900px;height:40px;width:40px'></div>",
            1.0,
        );
        let root = node(&doc, "root");
        let target = node(&doc, "target");
        let mut parents = vec![None; doc.nodes.len()];
        for (parent, item) in doc.nodes.iter().enumerate() {
            for &child in &item.children { parents[child] = Some(parent); }
        }
        for (block, expected) in [
            (ScrollIntoViewBlock::Start, 900),
            (ScrollIntoViewBlock::End, 860),
            (ScrollIntoViewBlock::Center, 880),
            (ScrollIntoViewBlock::Nearest, 860),
        ] {
            geometry.scroll_offset(&doc, &forms, root, true, Axis::Y, Some(0.0),
                &mut 64_000_000, &mut 64_000_000).unwrap();
            geometry.scroll_into_view(&doc, &forms, target, root, &parents, block, ScrollIntoViewBlock::Nearest, false,
                &mut 64_000_000, &mut 64_000_000).unwrap();
            assert_eq!(geometry.scroll, expected, "{block:?}");
        }
        geometry.scroll_into_view(&doc, &forms, target, root, &parents,
            ScrollIntoViewBlock::Nearest, ScrollIntoViewBlock::Nearest, false, &mut 64_000_000, &mut 64_000_000).unwrap();
        assert_eq!(geometry.scroll, 860, "nearest preserves a fully visible element");
    }

}
