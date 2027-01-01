//! Size and place of images, canvases, formulas and form controls.
use super::*;
use super::size_hints::DrawingSize;
use crate::text_line::ControlLines;

#[cfg(test)]
#[path = "layout_control_lines_tests.rs"]
mod control_lines_tests;

impl Engine<'_> {
    /// The room for the text of a button or a list of options.
    pub(super) fn caption_width(&self, node: usize, kind: Kind, style: &Style) -> i32 {
        let caption: String = forms::caption(self.doc, node, kind).chars().take(80).collect();
        self.control_font(style)
            .map_or_else(|| self.text_width(&caption, style), |font| font.line(&caption, css::field_direction(self.doc, node, style)).width())
            .max(1)
    }

    /// How a control places its lines, if it is not in the usual way.
    fn control_lines(&self, style: &Style, kind: Kind, room: i32) -> Option<ControlLines> {
        let button = matches!(kind, Kind::Button | Kind::Submit | Kind::Reset);
        let usual = if button { (Align::Center, None) } else { (Align::Left, Some(false)) };
        let align = if style.align_end.is_some() { Align::Left } else { style.align };
        let indent = self.length(style.text_indent.length.clone(), room, style).unwrap_or(0);
        if (align, style.align_end) == usual && style.align_last == css::LastAlign::Auto && indent == 0 && style.hanging == css::HangingPunctuation::NONE { return None; }
        Some(ControlLines { room, align, end: style.align_end, last: style.align_last, justify: style.text_justify, korean: style.language == Some(*b"KOR "),
            half: (style.font_size * self.zoom / 2.0).max(0.0) as i32, indent, indent_hanging: style.text_indent.hanging, indent_each: style.text_indent.each_line, hanging: style.hanging })
    }

    pub(super) fn control(&mut self, node: usize, style: &Style, kind: Kind) {
        if self.leaves.controls.len() >= forms::limits::limits().controls {
            self.reached(LayoutLimit::Controls, self.current_node);
            return;
        }
        let available = (self.flow.right - self.flow.left).max(1);
        let scale = self.scale(style);
        let margin = self.edges(style.margin.clone(), available, style, true);
        let button_padding = native_button_padding(Some(kind));
        let padding = if button_padding {self.edges(style.padding.clone(),available,style,false)} else {[0;4]};
        let horizontal = padding[1] + padding[3];
        let vertical = padding[0] + padding[2];
        let toggle = matches!(kind, Kind::Checkbox | Kind::Radio);
        let default_width = if toggle {
            (GLYPH_HEIGHT + 4) * scale
        } else if matches!(kind, Kind::Text | Kind::TextArea) {
            let cells=(if kind==Kind::TextArea{crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"cols").unwrap_or(""),20) as i32}else{self.doc.attr(node,"size").and_then(|s|s.parse::<i32>().ok()).filter(|n|*n>0).unwrap_or(20)}).clamp(1,200);
            cells * self.text_width("0", style).max(1) + 12
        } else {
            self.caption_width(node, kind, style)
                + if kind == Kind::Select { 36 } else { 20 }
        };
        // An image button without its file has the shape that its attributes give.
        let shape = if kind == Kind::Image { self.given_shape(node) } else { None };
        let reference = self.flow.definite_height;
        let given_height = self.dimension(style.height.clone(), reference, style, vertical);
        let default_width = shape.zip(given_height)
            .map_or(default_width, |((w, h), height)| (height as f32 * w / h).round().min(MAX_WIDTH as f32) as i32);
        let mut width = self
            .dimension(style.width.clone(), Some(available), style, horizontal)
            .unwrap_or(default_width)
            .clamp(0, MAX_WIDTH);
        // Intrinsic controls fit the column. An explicit CSS width may overflow it.
        if style.width == Length::Auto {
            width = width.min((available-horizontal).max(0));
        }
        let width = self.constrained(width, style.min_width.clone(), style.max_width.clone(),
            Some(available), style, horizontal).saturating_add(horizontal).clamp(0, MAX_WIDTH);
        let default_height = if kind == Kind::TextArea {
            let rows=(crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"rows").unwrap_or(""),2) as i32).clamp(1,100);
            let line = self
                .font_spec(style)
                .map_or((GLYPH_HEIGHT + 2) * scale, |font| font.height() + 2);
            rows * line + 8
        } else {
            self.font_spec(style)
                .map_or((GLYPH_HEIGHT + 6) * scale, |font| font.height() + 10)
        };
        let default_height = shape.filter(|_| style.width != Length::Auto)
            .map_or(default_height, |(w, h)| ((width - horizontal) as f32 * h / w).round().clamp(0.0, MAX_WIDTH as f32) as i32);
        let content_height = given_height.unwrap_or(default_height);
        let height = self.constrained_height(content_height, default_height, style, reference, vertical).saturating_add(vertical).clamp(0, MAX_WIDTH);
        if width == 0 || height == 0 {
            return;
        }
        let depths = [height + margin[0], margin[2]];
        let stand = self.stand_of_box(node, style, depths);
        self.enter_line(margin[3] + width + margin[1], self.reach(stand, depths));
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let index = self.control_leaf(ControlBox {
            node,
            x,
            y,
            width,
            height,
            scale,
            text_font: self.control_font(style).map(|font| font.with_control_lines(self.control_lines(style, kind, (width - horizontal - if kind == Kind::Select { 32 } else { 12 }).max(0)))),
            // Upright letters go from top to bottom in any language.
            rtl: if style.writing.upright() { Some(false) } else { css::field_direction(self.doc, node, style) },
            rows: line_breaks::RowRules::of(style),
            color: style.color,
            background: style.background,
            background_image: if button_padding {
                style.background_image.as_ref().map(|image| ControlBackground {
                    image: image.clone(),
                    presentation: self.background_presentation(style),
                })
            } else {
                None
            },
            padding,
            image: None,
            quarters: 0,
            mirrored: self.mirrored,
        });
        self.used_margins.insert(node,margin);
        let order = self.box_order(node, [margin[3], margin[1]]);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Control(index),
            x,
            y,
            width,
            height,
            ascent: height,
            line: self.line_number,
            link: None,
            control: Some(node),
            context: self.inline_context,
            order,
            stand,
            above: 0,
            overhang: [0; 2],
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents {
            self.retain_inline_strut();
        }
        self.flow.x = (x + width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.contribute(stand, depths[0], depths[1]);
        self.flow.space_pending = false;
        self.separate(" ");
        // The ordinary control's completed outer atom is occupied output.
        // Refusal/zero-size paths return earlier; the parent retains line guards.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && !self.finished()).then_some((node, false));
    }

    pub(super) fn image_control(&mut self, node: usize, style: &Style) {
        if self.leaves.controls.len() >= forms::limits::limits().controls || self.drawn >= limits::budget().items
        {
            self.reached(if self.drawn >= limits::budget().items { LayoutLimit::PaintItems } else { LayoutLimit::Controls }, node);
            return;
        }
        let available = (self.flow.right - self.flow.left).max(1);
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let mut margin = self.edges(style.margin.clone(), available, style, true);
        let (content_width, content_height) = self.image_dimensions(node, style, available, self.flow.definite_height);
        let width = content_width + padding[1] + padding[3] + border[1] + border[3];
        let height = content_height + padding[0] + padding[2] + border[0] + border[2];
        if (content_width == 0 || content_height == 0)
            && !(self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0)
                && width > 0 && height > 0)
        {
            return;
        }
        if style.display.block_level() {
            let spare = (available - width - margin[1] - margin[3]).max(0);
            match (
                style.margin[3] == Length::Auto,
                style.margin[1] == Length::Auto,
            ) {
                (true, true) => {
                    margin[3] = spare / 2;
                    margin[1] = spare - margin[3];
                }
                (true, false) => margin[3] = spare,
                (false, true) => margin[1] = spare,
                _ => {}
            }
        }
        // A picture has no baseline. The lower edge of its margin is one.
        let depths = [height + margin[0] + margin[2], 0];
        let stand = self.stand_of_box(node, style, depths);
        self.enter_line(margin[3] + width + margin[1], self.reach(stand, depths));
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let index = self.control_leaf(ControlBox {
            node,
            x,
            y,
            width,
            height,
            scale: self.scale(style),
            text_font: self.control_font(style),
            rtl: Some(style.spacing_rtl),
            rows: line_breaks::RowRules::of(style),
            color: style.color,
            background: style.background,
            background_image: None,
            padding: [0;4],
            image: Some(ImageControl {
                x: border[3] + padding[3],
                y: border[0] + padding[0],
                width: content_width,
                height: content_height,
                border,
                border_color: style.border_color.map(|color| color.unwrap_or(style.color)),
                border_alpha: style.border_alpha,
                presentation: self.image_presentation(node, style),
            }),
            quarters: 0,
            mirrored: false,
        });
        self.used_margins.insert(node,margin);
        let order = self.box_order(node, [margin[3], margin[1]]);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Control(index),
            x,
            y,
            width,
            height,
            ascent: height + margin[2],
            line: self.line_number,
            link: None,
            control: Some(node),
            context: self.inline_context,
            order,
            stand,
            above: 0,
            overhang: [0; 2],
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents {
            self.retain_inline_strut();
        }
        self.flow.x = (x + width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.contribute(stand, depths[0], depths[1]);
        self.flow.space_pending = false;
        self.separate(" ");
        // A completed loaded image control owns this admitted outer atom.
        // Resource and empty-outer-box refusal paths cannot export a witness.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && !self.finished()).then_some((node, false));
    }

    pub(super) fn background_presentation(&self, style: &Style) -> crate::paint::BackgroundPresentation {
        crate::paint::BackgroundPresentation {
            size: style.background_size.clone(),
            repeat: style.background_repeat,
            position: style.background_position.clone().map(|position| {
                (
                    position.fraction,
                    self.length(position.offset, 0, style).unwrap_or(0) as f32,
                )
            }),
            scale: self.zoom,
            rendering: style.image_rendering,
        }
    }

    pub(super) fn image_presentation(&self, node: usize, style: &Style) -> crate::paint::ImagePresentation {
        let natural = if let Some(&(width, height)) = self.canvas_sizes.get(&node) {
            (width.bounded_value(32_768.0) as f32, height.bounded_value(32_768.0) as f32)
        } else {
            let (width, height) = self.natural_size(node).unwrap_or_default().0;
            (width.min(32_768) as f32, height.min(32_768) as f32)
        };
        crate::paint::ImagePresentation {
            // Without a size of its own a picture is as large as its box
            // allows, and without a shape it fills it.
            fit: match self.drawing_size(node) {
                DrawingSize::Sides(..) if !self.inline_svg(node) => css::ObjectFit::Fill,
                DrawingSize::Shape(..) if !self.inline_svg(node) && !matches!(style.object_fit, css::ObjectFit::Fill | css::ObjectFit::Cover) => css::ObjectFit::Contain,
                _ => style.object_fit,
            },
            rendering: style.image_rendering,
            position: style.object_position.clone().map(|position| {
                (
                    position.fraction,
                    self.length(position.offset, 0, style).unwrap_or(0) as f32,
                )
            }),
            natural: (natural.0 * self.zoom, natural.1 * self.zoom),
        }
    }

    /// An image with automatic sizes has a size of its own, so that its file
    /// can depend on it. This is what `contain: size` and
    /// `contain-intrinsic-size: 300px 150px` do in the standard.
    /// https://html.spec.whatwg.org/multipage/rendering.html#img-contain-size
    pub(super) fn sized_alone(&self, node: usize) -> bool {
        let item = &self.doc.nodes[node];
        item.namespace == crate::html::Namespace::Html && matches!(&item.kind, NodeKind::Element { tag, .. } if tag == "img")
            && self.doc.attr(node, "sizes").is_some_and(crate::image_selection::sizes_auto)
    }

    pub(super) fn image_dimensions(&self, node: usize, style: &Style, available: i32, height_reference: Option<i32>) -> (i32, i32) {
        let taken = || {
            let (margin, padding, border) = (self.edges(style.margin.clone(), available, style, true), self.edges(style.padding.clone(), available, style, false), self.border(style, available));
            [margin, padding, border].iter().map(|edges| edges[1] + edges[3]).sum::<i32>()
        };
        let room = if matches!(self.drawing_size(node), DrawingSize::Shape(..)) { available - taken() } else { available };
        self.image_dimensions_in(node, style, available, room, height_reference)
    }

    /// The width of the content that a picture has beside this height of it.
    pub(super) fn picture_width(&self, node: usize, style: &Style, available: i32, height: i32) -> i32 {
        let edges = if style.border_box { self.content_edges(node, style, available)[1] } else { 0 };
        let mut used = style.clone();
        used.width = Length::Auto;
        used.height = Length::Px(height.saturating_add(edges) as f32 / self.zoom);
        self.image_dimensions(node, &used, available, None).0
    }

    /// Give the picture in this span another size.
    pub(super) fn resize_picture(&mut self, node: usize, span: Span, width: Option<i32>, height: Option<i32>) {
        for atom in &mut self.atoms[span.start.atoms..span.end.atoms] {
            match atom.kind {
                AtomKind::Image { image, node: own, .. } if own == node => {
                    let image = &mut self.leaves.images[image];
                    if let Some(width) = width { (image.width, atom.width) = (width, width); }
                    if let Some(height) = height { (image.height, atom.height, atom.ascent) = (height, height, height); }
                }
                AtomKind::Control(index) if self.leaves.controls[index].node == node => {
                    let control = &mut self.leaves.controls[index];
                    let Some(image) = &mut control.image else { continue };
                    if let Some(width) = width {
                        control.width += width - image.width;
                        (image.width, atom.width) = (width, control.width);
                    }
                    if let Some(height) = height {
                        control.height += height - image.height;
                        (image.height, atom.height, atom.ascent) = (height, control.height, control.height);
                    }
                }
                _ => {}
            }
        }
    }

    /// As above, where a picture with a shape and no size fills this room.
    /// https://www.w3.org/TR/css-sizing-3/#intrinsic-sizes
    pub(super) fn image_dimensions_in(&self, node: usize, style: &Style, available: i32, room: i32, height_reference: Option<i32>) -> (i32, i32) {
        if self.canvas(node) { return self.canvas_dimensions(node, style, available, height_reference); }
        if self.math(node) { let formula = self.formula(node); return (formula.width, formula.height); }
        let alone = self.sized_alone(node);
        let own = self.drawing_size(node);
        let natural = match own {
            _ if alone => Some((300.0, 150.0)),
            DrawingSize::Whole(w, h) | DrawingSize::Sides(w, h) => Some((w, h)),
            _ => self.natural_size(node).map(|((w, h), _)| (w.min(32_768) as f32, h.min(32_768) as f32)),
        };
        let whole = |size: f32| (size * self.zoom).round() as i32;
        let explicit_width = self.length(style.width.clone(), available, style);
        // Intrinsic measurement supplies no basis. Actual placement uses only
        // a specified containing content height, never natural height.
        let explicit_height = if style.height.has_percentage() {
            height_reference.and_then(|reference| self.length(style.height.clone(), reference, style))
        } else { self.length(style.height.clone(), 0, style) };
        let shape = match own {
            DrawingSize::Shape(w, h) => Some((w, h)),
            _ if natural.is_none() => self.given_shape(node),
            _ => None,
        };
        if let (DrawingSize::Shape(w, h), None, None) = (own, explicit_width, explicit_height) {
            let [low, high] = self.image_bounds(style, available, height_reference);
            let side = |size: f32| size.round().clamp(0.0, MAX_WIDTH as f32) as i32;
            let width = room.clamp(low[0], high[0]);
            let height = side(width as f32 * h / w);
            return if height > high[1] { (side(high[1] as f32 * w / h).clamp(low[0], high[0]), high[1]) }
                else if height < low[1] { (side(low[1] as f32 * w / h).clamp(low[0], high[0]), low[1]) }
                else { (width, height) };
        }
        let (natural_width, natural_height) = match (natural, shape) {
            (Some((w, h)), None) => (whole(w.min(32_768.0)), whole(h.min(32_768.0))),
            // Only the shape counts beside a given side.
            (_, Some((w, h))) if explicit_width.is_some() || explicit_height.is_some() => {
                let scale = if w.fract() == 0.0 && h.fract() == 0.0 { 1.0 } else { 16_384.0 / w.max(h) };
                ((w * scale).round() as i32, (h * scale).round() as i32)
            }
            (_, shape) if self.video(node) => {
                let (w, h) = shape.unwrap_or((2.0, 1.0));
                (whole(300.0), whole(300.0 * h / w))
            }
            _ => self.missing_picture(node, style),
        };
        // A drawing that is the page itself fills the window unless it says how
        // large it is. https://www.w3.org/TR/SVG2/geometry.html#Sizing
        let page = self.parents[node] == Some(0) && self.inline_svg(node);
        let share = |style_length: Length, name: &str, natural: i32, whole: i32| page.then(|| {
            if style_length.has_percentage() { return self.length(style_length, whole, style).unwrap_or(whole); }
            match self.doc.attr(node, name).map(str::trim) {
                Some(value) if value.ends_with('%') => value[..value.len() - 1].parse::<f32>().ok().filter(|part| part.is_finite() && *part >= 0.0)
                    .map_or(whole, |part| (whole as f32 * part / 100.0).round().clamp(0.0, MAX_WIDTH as f32) as i32),
                Some(value) if value.starts_with(|ch: char| ch.is_ascii_digit() || matches!(ch, '.' | '+')) => natural,
                _ => whole,
            }
        });
        let explicit_width = explicit_width.or_else(|| share(style.width.clone(), "width", natural_width, available));
        let explicit_height = explicit_height.or_else(|| share(style.height.clone(), "height", natural_height, self.viewport.height));
        // The room for a text says nothing about the width of the picture.
        let explicit_width = explicit_width.or_else(|| (natural.is_none() && shape.is_none() && explicit_height.is_some()
            && !self.video(node)).then_some(natural_width));
        if alone || matches!(own, DrawingSize::Sides(..)) {
            // The two sides are independent. The usual size is that of the
            // content, also where a given one is that of the border box.
            let (padding, border) = (self.edges(style.padding.clone(), available, style, false), self.border(style, available));
            let edges = |a: usize, b: usize| if style.border_box { padding[a] + padding[b] + border[a] + border[b] } else { 0 };
            return self.decoded_image_dimensions(style, available, explicit_width.or(Some(natural_width + edges(1, 3))),
                explicit_height.or(Some(natural_height + edges(0, 2))), (natural_width, natural_height), height_reference);
        }
        self.decoded_image_dimensions(style, available, explicit_width, explicit_height,
            (natural_width, natural_height), height_reference)
    }

    /// The room for the text of a picture that is not there.
    fn missing_picture(&self, node: usize, style: &Style) -> (i32, i32) {
        let alt = self.doc.attr(node, "alt").unwrap_or("Image").chars().count().min(40) as i32;
        // A placeholder is a replaced box, not a short inline line.
        // Preserve its content-font minimum and existing ratio when
        // authored line-height contributes less than the glyph ink.
        let font = self.font_spec(style);
        let font_height = font.as_ref().map_or((GLYPH_HEIGHT + 3) * self.scale(style), FontSpec::line_height);
        let used_height = self.line_height_with_font(style, font.as_ref());
        let content_height = if matches!(style.line_height, LineHeight::Normal) { used_height } else { used_height.max(font_height) };
        ((alt * GLYPH_ADVANCE * self.scale(style) + 20).clamp(64, 360), content_height + 12)
    }

    /// The smallest and the largest width and height of the content.
    fn image_bounds(&self, style: &Style, available: i32, height_reference: Option<i32>) -> [[i32; 2]; 2] {
        let (padding, border) = (self.edges(style.padding.clone(), available, style, false), self.border(style, available));
        let edges = [padding[1] + padding[3] + border[1] + border[3], padding[0] + padding[2] + border[0] + border[2]];
        let references = [Some(available), height_reference];
        let bound = |value: Length, axis: usize| self.dimension(value, references[axis], style, edges[axis]);
        let low = [style.min_width.clone(), style.min_height.clone()];
        let high = [style.max_width.clone(), style.max_height.clone()];
        let low = [0, 1].map(|axis| bound(low[axis].clone(), axis).unwrap_or(0).clamp(0, MAX_WIDTH));
        [low, [0, 1].map(|axis| high[axis].clone().and_then(|value| bound(value, axis)).unwrap_or(MAX_WIDTH).clamp(low[axis], MAX_WIDTH))]
    }

    pub(super) fn decoded_image_dimensions(
        &self, style: &Style, available: i32, width: Option<i32>, height: Option<i32>,
        natural: (i32, i32), height_reference: Option<i32>,
    ) -> (i32, i32) {
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let edges = [padding[1] + padding[3] + border[1] + border[3],
            padding[0] + padding[2] + border[0] + border[2]];
        let definite = |value: Option<i32>, axis: usize| value.map(|value|
            (value - if style.border_box { edges[axis] } else { 0 }).clamp(0, MAX_WIDTH));
        let (width, height) = (definite(width, 0), definite(height, 1));
        let [low, high] = self.image_bounds(style, available, height_reference);
        let (nw, nh) = natural;
        let proportional = |value: i32, numerator: i32, denominator: i32| {
            (i64::from(value) * i64::from(numerator) / i64::from(denominator.max(1)))
                .clamp(0, i64::from(MAX_WIDTH)) as i32
        };
        if width.is_none() && height.is_none() && nw > 0 && nh > 0 {
            // CSS 2 replaced-element constraint table: scale both auto axes
            // together when possible. Opposing bounds may require distortion;
            // minimums take precedence over conflicting authored maximums.
            let (w, h) = (nw.clamp(0, MAX_WIDTH), nh.clamp(0, MAX_WIDTH));
            let by_width = |target| (target, proportional(target, h, w).clamp(low[1], high[1]));
            let by_height = |target| (proportional(target, w, h).clamp(low[0], high[0]), target);
            return match (w < low[0], w > high[0], h < low[1], h > high[1]) {
                (true, _, _, true) => (low[0], high[1]),
                (_, true, true, _) => (high[0], low[1]),
                (_, true, _, true) => {
                    if i64::from(high[0]) * i64::from(h) <= i64::from(high[1]) * i64::from(w) {
                        by_width(high[0])
                    } else { by_height(high[1]) }
                }
                (true, _, true, _) => {
                    if i64::from(low[0]) * i64::from(h) > i64::from(low[1]) * i64::from(w) {
                        by_width(low[0])
                    } else { by_height(low[1]) }
                }
                (_, true, _, _) => by_width(high[0]),
                (true, _, _, _) => by_width(low[0]),
                (_, _, _, true) => by_height(high[1]),
                (_, _, true, _) => by_height(low[1]),
                _ => (w, h),
            };
        }
        // Constrain a definite axis before it supplies an automatic dimension.
        // A bound on the auto dimension does not rewrite the definite axis.
        let width = width.map(|v| v.clamp(low[0], high[0]));
        let height = height.map(|v| v.clamp(low[1], high[1]));
        let w = width.unwrap_or_else(|| height.filter(|_| nh > 0)
            .map_or(nw, |h| proportional(h, nw, nh))).clamp(low[0], high[0]);
        let h = height.unwrap_or_else(|| if nw > 0 { proportional(w, nh, nw) }
            else { nh }).clamp(low[1], high[1]);
        (w, h)
    }

    pub(super) fn canvas_dimensions(&self, node: usize, style: &Style, available: i32, height_reference: Option<i32>) -> (i32, i32) {
        let &(natural_width, natural_height) = self.canvas_sizes.get(&node)
            .expect("Every genuine context-none canvas has preflighted natural dimensions.");
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        let explicit_width = self.dimension(style.width.clone(), Some(available), style, horizontal);
        let explicit_height = self.dimension(style.height.clone(), height_reference, style, vertical);
        let zoom = f64::from(self.zoom);
        let natural_width_px = natural_width.bounded_value(f64::from(MAX_HEIGHT) / zoom) * zoom;
        let natural_height_px = natural_height.bounded_value(f64::from(MAX_HEIGHT) / zoom) * zoom;
        let bounded = |value: f64| value.round().clamp(0.0, f64::from(MAX_HEIGHT)) as i32;
        let low = [
            self.dimension(style.min_width.clone(), Some(available), style, horizontal).unwrap_or(0).clamp(0, MAX_HEIGHT),
            self.dimension(style.min_height.clone(), height_reference, style, vertical).unwrap_or(0).clamp(0, MAX_HEIGHT),
        ];
        let high = [
            style.max_width.clone().and_then(|n| self.dimension(n, Some(available), style, horizontal))
                .unwrap_or(MAX_HEIGHT).clamp(low[0], MAX_HEIGHT),
            style.max_height.clone().and_then(|n| self.dimension(n, height_reference, style, vertical))
                .unwrap_or(MAX_HEIGHT).clamp(low[1], MAX_HEIGHT),
        ];
        // Keep ratios in the admitted raw natural dimensions, even when their
        // individual magnitudes exceed the finite layout coordinate range.
        let ratio_width = |height| natural_width.scaled_ratio(natural_height, f64::from(height));
        let ratio_height = |width| natural_height.scaled_ratio(natural_width, f64::from(width));
        let (width, height) = if explicit_width.is_none() && explicit_height.is_none()
            && !natural_width.is_zero() && !natural_height.is_zero()
        {
            let (w, h) = (bounded(natural_width_px), bounded(natural_height_px));
            let by_width = |width| (width, bounded(ratio_height(width).unwrap()).clamp(low[1], high[1]));
            let by_height = |height| (bounded(ratio_width(height).unwrap()).clamp(low[0], high[0]), height);
            // CSS 2's replaced-element constraint table. Opposing bounds may
            // distort the ratio; minimums take precedence over maximums.
            match (w < low[0], w > high[0], h < low[1], h > high[1]) {
                (true, _, _, true) => (low[0], high[1]),
                (_, true, true, _) => (high[0], low[1]),
                (_, true, _, true) => {
                    if ratio_height(high[0]).unwrap() <= f64::from(high[1]) { by_width(high[0]) }
                    else { by_height(high[1]) }
                }
                (true, _, true, _) => {
                    if ratio_height(low[0]).unwrap() > f64::from(low[1]) { by_width(low[0]) }
                    else { by_height(low[1]) }
                }
                (_, true, _, _) => by_width(high[0]),
                (true, _, _, _) => by_width(low[0]),
                (_, _, _, true) => by_height(high[1]),
                (_, _, true, _) => by_height(low[1]),
                _ => (w, h),
            }
        } else {
            // Constrain definite axes before they supply an automatic size.
            // A bound on an auto axis does not rewrite a definite other axis.
            let width = explicit_width.map(|n| n.clamp(low[0], high[0]));
            let height = explicit_height.map(|n| n.clamp(low[1], high[1]));
            let tentative_width = width.map(f64::from).unwrap_or_else(||
                height.and_then(ratio_width).unwrap_or(natural_width_px));
            let w = bounded(tentative_width).clamp(low[0], high[0]);
            let h = height.map(f64::from).unwrap_or_else(|| {
                if width.is_some() || w != bounded(tentative_width) {
                    ratio_height(w).unwrap_or(natural_height_px)
                } else { natural_height_px }
            });
            (w, bounded(h).clamp(low[1], high[1]))
        };
        (width.min(MAX_WIDTH), height.min(MAX_WIDTH))
    }

    pub(super) fn image(&mut self, node: usize, style: &Style, link: Option<usize>, depth: usize) {
        if self.drawn >= limits::budget().items {
            return;
        }
        if self.math(node) { self.measure_formula(node, depth); }
        let available = (self.flow.right - self.flow.left).max(1);
        let mut margin = self.edges(style.margin.clone(), available, style, true);
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let (width, height) = self.image_dimensions(node, style, available, self.flow.definite_height);
        if !self.canvas(node) && (width == 0 || height == 0) {
            if self.math(node) { self.formula_placed(node, [self.flow.x, self.here()], link, depth); }
            // Decoded images and videos retain their padding and border box
            // even when either content dimension reaches zero.
            let decoded_box = self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img" || tag == "video")
                && self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0)
                && width + padding[1] + padding[3] + border[1] + border[3] > 0
                && height + padding[0] + padding[2] + border[0] + border[2] > 0;
            if !decoded_box { return; }
        }
        let horizontal = padding[3] + border[3] + padding[1] + border[1];
        // Rows of a replaced box above the text baseline. Images stand on it
        // with the lower edge of their margin.
        let ascent = if self.math(node) {
            let formula = self.formula(node);
            let ascent = formula.ascent;
            if self.layout.formulas.try_reserve(1).is_err() { return; }
            self.layout.formulas.insert(node, formula);
            ascent
        } else { height + padding[2] + border[2] + margin[2] };
        if style.display.block_level() {
            let spare = (available - width - horizontal - margin[3] - margin[1]).max(0);
            match (
                style.margin[3] == Length::Auto,
                style.margin[1] == Length::Auto,
            ) {
                (true, true) => {
                    margin[3] = spare / 2;
                    margin[1] = spare - margin[3];
                }
                (true, false) => margin[3] = spare,
                (false, true) => margin[1] = spare,
                // A display formula fills the line and centers its content.
                _ if self.math(node) => margin[3] += spare / 2,
                _ => {}
            }
        }
        let depths = [ascent + padding[0] + border[0] + margin[0], height - ascent + padding[2] + border[2] + margin[2]];
        let stand = self.stand_of_box(node, style, depths);
        self.enter_line(margin[3] + width + horizontal + margin[1], self.reach(stand, depths));
        self.flow.x += margin[3] + border[3] + padding[3];
        let x = self.flow.x;
        let y = self.flow.y + margin[0];
        // The text of a formula is drawn below its picture, for selections.
        let words = if self.math(node) { self.formula_text_places(node) } else { 0..0 };
        let before = self.drawn;
        let html_image = self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img");
        let colors = style.border_color.map(|color| color.unwrap_or(style.color));
        let uniform_border = border == [0; 4] || (border == [border[0]; 4]
            && style.border_solid == [true; 4] && colors == [colors[0]; 4]
            && style.border_alpha == [style.border_alpha[0]; 4]);
        let rounded_decoration = html_image && padding == [padding[0]; 4]
            && uniform_border && style.background_image.is_none()
            && matches!(style.background_clip, None | Some(css::BackgroundClip::BorderBox));
        let outer_radius = if html_image { style.circular_radius().unwrap_or(0.0) * self.zoom } else { 0.0 };
        let radius = if padding == [0; 4] && border == [0; 4] { outer_radius }
            else if rounded_decoration {
                // For uniform E, min(max(R-E,0),content/2) equals
                // max(min(R,(content+2E)/2)-E,0). Keep the inner radius
                // unnormalized so the existing painter uses final dimensions.
                (outer_radius - border[0].saturating_add(padding[0]) as f32).max(0.0)
            } else { 0.0 };
        let image = self.image_leaf(ImageLeaf {
            node,
            x,
            y,
            width,
            height,
            padding,
            border,
            presentation: self.image_presentation(node, style),
            radius,
        });
        self.used_margins.insert(node,margin);
        let content = self.math(node).then(|| self.lay_out_formula_content(node, [x, y], words, style, link, depth));
        let order = self.box_order(node, [margin[3] + border[3] + padding[3], margin[1] + border[1] + padding[1]]);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Image { image, node, content },
            x,
            y,
            width,
            height,
            ascent,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
            order,
            stand,
            above: 0,
            overhang: [0; 2],
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents
            && (self.canvas(node) || self.video(node) || self.math(node)
                || matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img"))
        {
            self.retain_inline_strut();
        }
        self.flow.x =
            (x + width + padding[1] + border[1] + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.contribute(stand, depths[0], depths[1]);
        self.flow.space_pending = false;
        if self.decorations.len() < 8_192
            && (style.background.is_some() || border.iter().any(|width| *width > 0))
        {
            self.decorations.push(Decoration {
                node,
                radius: if rounded_decoration { outer_radius } else { 0.0 },
                before,
                depth,
                start: self.atoms.len() - 1,
                end: self.atoms.len(),
                background: style.background,
                border,
                padding,
                rtl: false,
                colors: style.border_color.map(|color| color.unwrap_or(style.color)),
                alpha: style.border_alpha,
                fragments: Vec::new(),
                own: None,
                count: 0,
                closed: false,
                context: self.inline_context,
                link: None,
                control: None,
            });
        }
        // These completed local replaced boxes own a newly admitted outer atom.
        // SVG and refused producers cannot export this witness.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && (matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img")
                || self.canvas(node) || self.video(node))
            && !self.finished()).then_some((node, false));
    }
}

#[cfg(test)]
#[path = "layout_image_source_size_tests.rs"]
mod image_source_size_tests;
