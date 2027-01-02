//! A single inline icon shares its native button's paint and hit region.
use super::*;
use crate::html::Namespace;

pub(crate) struct ButtonIcon {
    pub(crate) node: usize,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) presentation: crate::paint::ImagePresentation,
}

impl Engine<'_> {
    // Resolve once, after flex sizing and source-order restoration. Store no
    // absolute position so scrolling and fixed controls cannot leave icons behind.
    pub(super) fn place_button_icons(
        &mut self,
        mut budget: Option<&mut css::CssBudget<'_>>,
    ) -> Result<(), String> {
        if self.image_sizes.is_empty() {
            return Ok(());
        }
        for rect in &self.layout.controls {
            let button = &self.doc.nodes[rect.node];
            if button.namespace != Namespace::Html
                || !matches!(&button.kind, NodeKind::Element { tag, .. } if tag == "button")
            {
                continue;
            }
            let Some(icon) = self.button_icon(rect, budget.as_deref_mut())? else {
                continue;
            };
            if let Some(meter) = budget.as_deref_mut() {
                meter.copies(std::mem::size_of::<(usize, ButtonIcon)>())?;
            }
            self.layout.button_icons.try_reserve(1)
                .map_err(|_| "Cannot allocate button icon geometry.")?;
            self.layout.button_icons.insert(rect.node, icon);
        }
        Ok(())
    }

    fn button_icon(
        &self,
        rect: &ControlBox,
        mut budget: Option<&mut css::CssBudget<'_>>,
    ) -> Result<Option<ButtonIcon>, String> {
        let mut width = rect.width - rect.padding[1] - rect.padding[3];
        let mut height = rect.height - rect.padding[0] - rect.padding[2];
        let mut parent = rect.node;
        // Admit one unambiguous chain. Mixed content retains the normal
        // native caption. Do not descend into another control or inert content.
        for _ in 0..self.doc.nodes.len() {
            if width <= 0 || height <= 0 {
                break;
            }
            let children = &self.doc.nodes[parent].children;
            if let Some(meter) = budget.as_deref_mut() {
                meter.work(children.len())?;
            }
            let mut element = None;
            for &child in children {
                match &self.doc.nodes[child].kind {
                    NodeKind::Comment(_) => {}
                    NodeKind::Text(value) if value.scalar().is_ok_and(|s|
                        s.bytes().all(|b| b.is_ascii_whitespace())) => {}
                    NodeKind::Element { .. } if element.is_none() => {
                        element = Some((child, self.html_tag(child)));
                    }
                    _ => return Ok(None),
                }
            }
            let Some((node, tag)) = element else { break };
            let style = &self.styles[node];
            if style.display == Display::None || style.skip_contents || !style.visible
                || style.opacity != 1.0 || !matches!(style.position, Position::Static | Position::Relative)
            {
                break;
            }
            if self.inline_svg(node) {
                if !self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0) {
                    break;
                }
                // The button does not grow with its icon, so an icon without a
                // size has that of its viewBox here.
                let own = self.image_sizes.get(&node).map_or(0, |size| (size.0.min(32_768) as f32 * self.zoom).round() as i32);
                let (w, h) = self.image_dimensions_in(node, style, width, own, Some(height));
                let h = if style.height.has_percentage() {
                    self.dimension(style.height.clone(), Some(height), style, 0).unwrap_or(h).min(MAX_WIDTH)
                } else {
                    h
                };
                if w <= 0 || h <= 0 {
                    break;
                }
                return Ok(Some(ButtonIcon {
                    node,
                    width: w,
                    height: h,
                    presentation: self.image_presentation(node, style),
                }));
            }
            if self.doc.nodes[node].namespace != Namespace::Html
                || !(matches!(tag, "span" | "div" | "i") || crate::html::valid_custom_element_name(tag))
            {
                break;
            }
            width = self.dimension(style.width.clone(), Some(width), style, 0).unwrap_or(width);
            height = self.dimension(style.height.clone(), Some(height), style, 0).unwrap_or(height);
            parent = node;
        }
        Ok(None)
    }
}
