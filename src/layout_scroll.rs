//! Scrolling areas, measured from their start and before paint clipping. The
//! receiver's overflow is retained; only propagation to ancestors is clipped.
use super::*;

#[path = "layout_shown.rs"]
mod shown;

/// Whether the page is written from right to left. The `body` element decides
/// for the whole window if there is one.
/// https://www.w3.org/TR/css-writing-modes-4/#principal-flow
pub(super) fn page_is_rtl(doc: &Document, styles: &[std::sync::Arc<Style>]) -> bool {
    let [root, body] = page_elements(doc, styles);
    body.or(root).is_some_and(|node| block_starts(&styles[node], styles[node].writing.mode)[0])
}

/// The root element and its body, as far as they have boxes.
pub(super) fn page_elements(doc: &Document, styles: &[std::sync::Arc<Style>]) -> [Option<usize>; 2] {
    let child = |parent: usize, name: Option<&str>| doc.nodes.get(parent)?.children.iter().copied().find(|&node| {
        doc.nodes[node].namespace == crate::html::Namespace::Html && styles[node].display != Display::None
            && matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if name.is_none_or(|name| tag == name))
    });
    let root = child(0, None);
    [root, root.and_then(|root| child(root, Some("body")))]
}

/// Whether the lines and blocks of a box begin at its right side, and at its
/// bottom.
pub(super) fn block_starts(style: &Style, mode: crate::css::writing_mode::WritingMode) -> [bool; 2] {
    turn::Turn::of(mode).ends([style.spacing_rtl, false])
}

/// Whether the scrolling area of a box starts at its right side, and at its
/// bottom. A flex container starts where its items do.
/// https://www.w3.org/TR/css-overflow-3/#scroll-origin-position
fn starts(style: &Style, mode: crate::css::writing_mode::WritingMode) -> [bool; 2] {
    let rtl = style.spacing_rtl;
    if !style.display.flex_container() { return block_starts(style, mode); }
    let across = style.flex_wrap && style.flex_wrap_reverse;
    turn::Turn::of(mode).ends(match style.flex_direction {
        FlexDirection::Row => [rtl, across],
        FlexDirection::RowReverse => [!rtl, across],
        FlexDirection::Column => [rtl != across, false],
        FlexDirection::ColumnReverse => [rtl != across, true],
    })
}

/// The size of the scrolling areas while they are measured, each from its start.
struct Areas {
    heights: Vec<Option<i32>>,
    widths: Vec<Option<i32>>,
    page: (i32, i32),
    /// The largest area that has reached each box, and whether it is fixed.
    reached: Vec<Option<(ClipRect, bool)>>,
}

impl Engine<'_> {
    pub(super) fn finish_scroll_heights(&mut self, fixed_boxes: &[bool]) {
        let clients = &self.geometry.client_boxes;
        let mut areas = Areas {
            heights: clients.iter().map(|client| client.map(|client| client.height)).collect(),
            widths: clients.iter().map(|client| client.map(|client| client.width)).collect(),
            page: (0, 0),
            reached: vec![None; clients.len()],
        };
        let from_end: Vec<[bool; 2]> = self.styles.iter().enumerate().map(|(node, style)| starts(style, self.turns.mode(node))).collect();
        self.geometry.scroll_from_end = if from_end.iter().any(|&starts| starts != [false; 2]) { from_end } else { Vec::new() };
        self.geometry.viewport_from_right = self.viewport.rtl;
        for (node, b) in self.boxes.by_node() {
            let origin_y = b.y.saturating_add(b.border[0]);
            let flow = match &b.formatting {
                Some(FormattingContext::Flex(group)) => group
                    .items
                    .iter()
                    .map(|item| {
                        let margin = item
                            .nodes
                            .first()
                            .and_then(|node| self.used_margins.get(node))
                            .unwrap_or(&item.margin);
                        item.y
                            .saturating_add(item.height)
                            .saturating_add(margin[2].max(0))
                    })
                    .max()
                    .unwrap_or(0),
                Some(FormattingContext::Grid(group)) => group.track_end,
                Some(FormattingContext::Table(_)) | None => b.natural_height,
            };
            // Lines and items that begin at the bottom go over the top.
            let above = match &b.formatting {
                Some(FormattingContext::Flex(group)) if self.scroll_starts(node)[1] => group.items.iter()
                    .map(|item| item.y.saturating_sub(item.margin[0].max(0))).min().unwrap_or(0).min(0),
                _ => 0,
            };
            let natural = b
                .height
                .max(flow)
                .saturating_add(b.padding[0])
                .saturating_add(b.padding[2])
                .saturating_sub(above);
            // Normal-flow end padding belongs to this box, unlike overflow
            // propagated from a constrained descendant or positioned child.
            let area = ClipRect::new(
                b.x.saturating_add(b.border[3]),
                origin_y.saturating_add(above),
                b.width
                    .saturating_add(b.padding[1])
                    .saturating_add(b.padding[3]),
                natural,
            );
            self.scroll_contribution(
                node,
                area,
                true,
                fixed_boxes.get(node).copied().unwrap_or(false),
                &mut areas,
            );
        }
        let sideways = self.styles.iter().any(|style| style.overflow.x.scrollable());
        for (node, rect) in self.geometry.border_rects.iter().enumerate() {
            let Some(rect) = rect else {
                continue;
            };
            let item = self.parents[node].is_some_and(|parent| self.styles[parent].display.flex_container() || self.styles[parent].display.grid());
            // A box without an area needs no scrolling, other than a flex or
            // grid item with its margins. What goes out of it counts by itself.
            // https://www.w3.org/TR/css-overflow-3/#scrollable
            if !item && (rect.width <= 0 || rect.height <= 0) { continue; }
            let margin = self.used_margins.get(&node).copied().unwrap_or([0; 4]);
            let area = ClipRect::new(
                rect.x.saturating_sub(margin[3].max(0)),
                rect.y.saturating_sub(margin[0].max(0)),
                rect.width
                    .saturating_add(margin[3].max(0))
                    .saturating_add(margin[1].max(0)),
                rect.height
                    .saturating_add(margin[0].max(0))
                    .saturating_add(margin[2].max(0)),
            );
            if sideways && self.styles[node].position == Position::Static { self.end_padding(node, area, &mut areas); }
            self.scroll_contribution(node, area, false, rect.fixed, &mut areas);
        }
        // The letters of inline elements count below, and their edges here.
        for &TextInlineBox { node, edges, own } in self.text_inline_boxes.iter().filter(|part| part.edges != [0; 4]) {
            let Some(span) = self.spans[node].filter(|span| span.start.atoms < span.end.atoms) else { continue };
            let fixed = self.layout.fixed_hits.get(span.start.atoms).copied().unwrap_or(false);
            for [x, y, width, height] in self.inline_fragments(node, span, edges, own, self.begins_right(node)) {
                let area = ClipRect::new(x, y, width, height);
                if width <= 0 || height <= 0 { continue; }
                if sideways { self.end_padding(node, area, &mut areas); }
                self.scroll_contribution(node, area, false, fixed, &mut areas);
            }
        }
        for (index, atom) in self.atoms.iter().enumerate() {
            if let AtomKind::Text(run) = atom.kind {
                if let Some(node) = self.layout.runs.get(run).map(|run| run.node) {
                    // Hanging signs are ink and need no scrolling.
                    let area = ClipRect::new(atom.x.saturating_add(atom.overhang[0]), atom.y, atom.width.saturating_sub(atom.overhang[0]).saturating_sub(atom.overhang[1]), atom.height);
                    if sideways { self.end_padding(node, area, &mut areas); }
                    self.scroll_contribution(
                        node,
                        area,
                        false,
                        self.layout.fixed_hits.get(index).copied().unwrap_or(false),
                        &mut areas,
                    );
                }
            }
        }
        self.geometry.scroll_heights = areas.heights;
        self.geometry.scroll_widths = areas.widths;
        (self.geometry.viewport_scroll_width, self.geometry.viewport_scroll_height) = areas.page;
    }

    fn scroll_starts(&self, node: usize) -> [bool; 2] {
        self.geometry.scroll_from_end.get(node).copied().unwrap_or_default()
    }

    /// Give the page an area of its content. What lies wholly beyond the start
    /// of the page cannot be reached and does not count.
    fn page_contribution(&self, area: ClipRect, fixed: bool, page: &mut (i32, i32)) {
        let width = if self.viewport.rtl { self.viewport.width.saturating_sub(area.left) } else { area.right };
        if !fixed && width >= 0 && area.bottom >= 0 {
            *page = (page.0.max(width), page.1.max(area.bottom));
        }
    }

    /// Content in the flow of a box that scrolls sideways keeps the padding
    /// behind it, so that the end of the box can be reached.
    fn end_padding(&self, node: usize, area: ClipRect, areas: &mut Areas) {
        let mut parent = self.clip_parent(node);
        // Inline elements have no box of their own.
        while let Some(inline) = parent.filter(|&parent| self.geometry.client_boxes[parent].is_none() && self.styles[parent].position == Position::Static) {
            parent = self.clip_parent(inline);
        }
        let Some(parent) = parent.filter(|&parent| self.styles[parent].overflow.x.scrollable()) else { return };
        let (Some(client), Some(rect), Some(own)) = (self.geometry.client_boxes[parent], self.geometry.border_rects[parent], self.boxes.get(parent)) else { return };
        let left = rect.x.saturating_add(client.left);
        let width = if self.scroll_starts(parent)[0] { left.saturating_add(client.width).saturating_sub(area.left).saturating_add(own.padding[3]) }
            else { area.right.saturating_sub(left).saturating_add(own.padding[1]) };
        if let Some(known) = &mut areas.widths[parent] { *known = (*known).max(width); }
    }

    fn scroll_contribution(
        &self,
        node: usize,
        mut area: ClipRect,
        own: bool,
        fixed: bool,
        areas: &mut Areas,
    ) {
        let mut current = if own {
            Some(node)
        } else {
            self.clip_parent(node)
        };
        for _ in 0..=self.parents.len() {
            let Some(parent) = current else {
                self.page_contribution(area, fixed, &mut areas.page);
                return;
            };
            // A larger area before this one has already counted everywhere.
            let covers = |(outer, outer_fixed): (ClipRect, bool), (inner, inner_fixed): (ClipRect, bool)|
                (inner_fixed || !outer_fixed) && outer.left <= inner.left && outer.top <= inner.top
                    && outer.right >= inner.right && outer.bottom >= inner.bottom;
            // A box without an area adds nothing to those around it, and does
            // not stand for its content.
            let empty = own && parent == node && self.geometry.border_rects[node].is_some_and(|rect| rect.width <= 0 || rect.height <= 0);
            if !empty { match areas.reached[parent] {
                Some(before) if covers(before, (area, fixed)) => return,
                Some(before) if !covers((area, fixed), before) => {}
                _ => areas.reached[parent] = Some((area, fixed)),
            } }
            if let Some(rect) = self.geometry.border_rects[parent] {
                if let Some(client) = self.geometry.client_boxes[parent] {
                    let left = rect.x.saturating_add(client.left);
                    let top = rect.y.saturating_add(client.top);
                    let [from_right, from_bottom] = self.scroll_starts(parent);
                    let width = if from_right { left.saturating_add(client.width).saturating_sub(area.left) }
                        else { area.right.saturating_sub(left) };
                    let height = if from_bottom { top.saturating_add(client.height).saturating_sub(area.top) }
                        else { area.bottom.saturating_sub(top) };
                    // Content entirely in an unreachable region before the
                    // start must not create an extent on the other axis.
                    if width >= 0 && height >= 0 {
                        for (size, area) in [(height, &mut areas.heights), (width, &mut areas.widths)] {
                            if let Some(known) = &mut area[parent] { *known = (*known).max(size); }
                        }
                    }
                    if empty { return; }
                    let padding = ClipRect::new(left, top, client.width, client.height);
                    if let Some(bounds) = overflow_clip(padding, self.styles[parent].overflow) {
                        area = area.intersect(bounds);
                        if area.left >= area.right || area.top >= area.bottom {
                            return;
                        }
                    }
                }
            }
            current = self.clip_parent(parent);
        }
        if current.is_none() { self.page_contribution(area, fixed, &mut areas.page); }
    }
}

#[cfg(test)]
#[path = "layout_scroll_start_tests.rs"]
mod start_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn measure(body: &str) -> (Document, Layout) {
        let doc = crate::html::parse(&format!(
            "<html><head><style>body{{margin:0}}</style></head><body>{body}</body></html>"
        ));
        let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
        (doc, layout)
    }
    fn node(doc: &Document, id: &str) -> usize {
        (0..doc.nodes.len())
            .find(|n| doc.attr(*n, "id") == Some(id))
            .unwrap()
    }
    fn height(doc: &Document, layout: &Layout, id: &str) -> i32 {
        layout.scroll_heights[node(doc, id)].unwrap()
    }
    #[test]
    fn scroll_height_normal_flow_padding_and_nested_overflow_are_distinct() {
        for (inner,expected) in [("<div style='width:250px;height:150px'></div>",200),("<div style='width:60px;height:30px'><div style='width:250px;height:150px'></div></div>",150)] {
            let (doc,page)=measure(&format!("<div id=p style='overflow:hidden;width:200px;height:40px;padding-right:40px;padding-bottom:50px'>{inner}</div>"));
            assert_eq!(height(&doc,&page,"p"),expected);assert_eq!(page.viewport_scroll_height,90);
        }
        let (doc,page)=measure("<div id=p style='height:40px;padding-bottom:50px'><div style='height:30px'><div style='height:150px'></div></div></div>");
        assert_eq!(height(&doc, &page, "p"), 150);
        assert_eq!(page.viewport_scroll_height, 150);
    }
    #[test]
    fn scroll_height_relative_absolute_fixed_and_clipping_follow_containing_blocks() {
        for (position, expected, viewport) in [
            ("relative;top:300px", 340, 340),
            ("relative;top:-300px", 40, 40),
            ("fixed;top:1000px", 0, 0),
        ] {
            let (doc, page) = measure(&format!(
                "<div id=p><div style='position:{position};height:40px'></div></div>"
            ));
            assert_eq!(height(&doc, &page, "p"), expected, "{position}");
            assert_eq!(page.viewport_scroll_height, viewport, "{position}");
        }
        let (doc,page)=measure("<div id=p style='position:relative;height:40px'><div id=clip style='overflow:hidden;height:20px'><div style='position:absolute;top:300px;height:30px;width:20px'></div></div></div>");
        assert_eq!(height(&doc, &page, "p"), 330);
        assert_eq!(height(&doc, &page, "clip"), 20);
        assert_eq!(page.viewport_scroll_height, 330);
        let (doc,page)=measure("<div id=p style='height:40px'><div style='position:absolute;top:300px;height:30px;width:20px'></div></div>");
        assert_eq!(height(&doc, &page, "p"), 40);
        assert_eq!(page.viewport_scroll_height, 330);
    }

    #[test]
    fn overflow_axes_propagate_vertical_extent_only_within_the_horizontal_clip() {
        for (rule, child_left, expected_viewport) in [
            ("clip visible", 10, 120),
            ("clip visible", 90, 40),
            ("visible clip", 90, 40),
            ("visible", 90, 120),
        ] {
            let (doc, page) = measure(&format!(
                "<div id=p style='position:relative;width:80px;height:40px;overflow:{rule}'>\
                 <div style='position:absolute;left:{child_left}px;top:100px;width:20px;height:20px'></div></div>"
            ));
            assert_eq!(height(&doc, &page, "p"), 120, "{rule} at {child_left}");
            assert_eq!(page.viewport_scroll_height, expected_viewport, "{rule} at {child_left}");
            assert_eq!(page.height, expected_viewport, "{rule} at {child_left}");
        }
    }
    #[test]
    fn scroll_height_own_margin_border_and_negative_regions_do_not_inflate() {
        let (doc,page)=measure("<div id=p style='margin:17px;border:3px solid black;padding:5px;height:40px'><div style='height:20px'></div></div>");
        assert_eq!(height(&doc, &page, "p"), 50);
        assert_eq!(page.height, page.viewport_scroll_height);
        let (doc,page)=measure("<div id=p style='height:40px;position:relative'><div style='position:absolute;left:-300px;top:800px;width:10px;height:30px'></div></div>");
        assert_eq!(height(&doc, &page, "p"), 40);
        assert_eq!(page.viewport_scroll_height, 40);
    }
    #[test]
    fn scroll_height_flex_replaced_margins_and_nested_shrink_use_final_measurements() {
        for parent in [10, 40] {
            let (doc,page)=measure(&format!("<div id=p style='display:flex;flex-direction:column;height:{parent}px'><div style='height:1px;flex:none;margin-top:auto;margin-bottom:auto'></div></div>"));
            assert_eq!(height(&doc, &page, "p"), parent);
        }
        for child in [
            "<img style='width:10px;height:80px;flex:none;margin-bottom:25px'>",
            "<video style='width:10px;height:80px;flex:none;margin-bottom:25px'></video>",
            "<input type=button style='width:10px;height:80px;flex:none;margin-bottom:25px'>",
        ] {
            let (doc, page) = measure(&format!(
                "<div id=p style='display:flex;height:40px;align-items:flex-start'>{child}</div>"
            ));
            assert_eq!(height(&doc, &page, "p"), 105, "{child}");
        }
        let (doc,page)=measure("<div id=p style='display:flex;flex-direction:column;height:40px'><div id=inner style='display:flex;flex-direction:column;flex:1;min-height:0'><div style='height:200px;flex:1;min-height:0'></div></div></div>");
        assert_eq!(height(&doc, &page, "p"), 40);
        assert_eq!(height(&doc, &page, "inner"), 40);
        let (doc,page)=measure("<div id=p style='position:relative;height:40px'><div style='position:absolute;top:300px;width:10px;height:30px;margin-bottom:25px'></div></div>");
        assert_eq!(height(&doc, &page, "p"), 355);
    }
    #[test]
    fn scroll_height_depth_boundary_keeps_last_ancestor_viewport_transition() {
        let mut measured = 0;
        let mut longest = 0;
        for depth in 118..=128 {
            let markup = format!(
                "<div id=p style='height:1px'>{}<img id=deep width=1 height=900>{}</div>",
                "<div style='height:1px'>".repeat(depth),
                "</div>".repeat(depth)
            );
            let (doc, page) = measure(&markup);
            let Some(image) = (0..doc.nodes.len()).find(|n| doc.attr(*n, "id") == Some("deep"))
            else {
                continue;
            };
            if let Some(rect) = page.border_rects[image] {
                measured += 1;
                let mut current = image;
                let mut ancestors = 0;
                while let Some(parent) =
                    (0..doc.nodes.len()).find(|p| doc.nodes[*p].children.contains(&current))
                {
                    ancestors += 1;
                    current = parent;
                }
                longest = longest.max(ancestors);
                assert!(
                    page.viewport_scroll_height >= rect.y + rect.height,
                    "depth={depth}; viewport={}; image bottom={}",
                    page.viewport_scroll_height,
                    rect.y + rect.height
                );
                assert!(height(&doc, &page, "p") >= 900);
            }
        }
        assert!(measured >= 6, "Measured {measured} deep renderer controls.");
        assert!(
            longest >= 128,
            "Deepest measured ancestor chain was {longest}."
        );
    }
    #[test]
    fn scroll_height_of_a_reversed_column_goes_up() {
        let (doc,page)=measure("<div id=p style='display:flex;flex-direction:column-reverse;height:40px'><div style='height:100px;flex:none'></div><div style='height:100px;flex:none'></div></div>");
        let node = node(&doc, "p");
        assert!(page.client_boxes[node].is_some());
        assert_eq!(page.scroll_heights[node], Some(200));
        assert_eq!(page.scroll_range(node, false), Some((-160, 0)));
    }
}
