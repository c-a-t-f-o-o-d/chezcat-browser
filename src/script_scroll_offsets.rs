//! CSSOM View scroll offsets on genuine Elements of the owning document.
//! https://drafts.csswg.org/cssom-view/#dom-element-scrollleft
use super::*;
use crate::script_geometry::{Axis, ScrollIntoViewBlock};

pub(super) fn axis(name: &str) -> Option<Axis> {
    match name {
        "scrollLeft" => Some(Axis::X),
        "scrollTop" => Some(Axis::Y),
        _ => None,
    }
}

pub(super) fn accessor(operation: &str) -> Option<(&'static str, bool)> {
    match operation {
        "\0Element.get.scrollLeft" => Some(("scrollLeft", false)),
        "\0Element.get.scrollTop" => Some(("scrollTop", false)),
        "\0Element.set.scrollLeft" => Some(("scrollLeft", true)),
        "\0Element.set.scrollTop" => Some(("scrollTop", true)),
        _ => None,
    }
}

impl Bridge<'_> {
    pub(super) fn scroll_offset_member(&self, object: u32, name: &str) -> bool {
        axis(name).is_some()
            && self.element_selector_receiver(object)
            && !self.form_named_control(object, name)
    }

    pub(super) fn validate_scroll_element(
        &self,
        object: u32,
    ) -> Result<(), (&'static str, String)> {
        if !self.element_selector_receiver(object) {
            return Err((
                "TypeError",
                "Scroll offsets require a genuine Element.".into(),
            ));
        }
        if self.is_frame_handle(object) {
            self.frame_light_dom_element(object)
                .map_err(|reason| ("SecurityError", reason))?;
            return Err((
                "NotSupportedError",
                "Child document scrolling geometry is unavailable.".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn element_scroll_offset(
        &mut self,
        object: u32,
        axis: Axis,
        request: Option<f64>,
    ) -> Result<Value, String> {
        self.validate_scroll_element(object)
            .map_err(|(_, reason)| reason)?;
        let node = self.dom_node(object)?;
        if !self.doc.nodes.connected(node) {
            self.state.work(1)?;
            return Ok(Value::Number(0.0));
        }
        let is_root = self.doc.root_element() == Some(node);
        let geometry = self
            .state
            .geometry
            .as_mut()
            .ok_or("Scroll offsets require the document renderer.")?;
        geometry
            .scroll_offset(
                self.doc,
                self.forms,
                node,
                is_root,
                axis,
                request,
                &mut self.state.host_work,
                &mut self.state.copy_work,
            )
            .map(Value::Number)
    }

    pub(super) fn element_scroll_into_view(
        &mut self,
        object: u32,
        args: &[Value],
    ) -> Result<Value, String> {
        self.validate_scroll_element(object)
            .map_err(|(_, reason)| reason)?;
        let block = match args.first() {
            None | Some(Value::Undefined | Value::Null) => ScrollIntoViewBlock::Start,
            Some(Value::Object(_) | Value::Host(_) | Value::Function(_)) =>
                return Err("scrollIntoView requires runtime ScrollIntoViewOptions conversion.".into()),
            Some(value) if !value.truthy() => ScrollIntoViewBlock::End,
            Some(_) => ScrollIntoViewBlock::Start,
        };
        self.scroll_element_into_view_block(object, block, ScrollIntoViewBlock::Nearest, false)
    }

    pub(super) fn element_scroll_into_view_options(
        &mut self,
        object: u32,
        args: &[Value],
        fields: Option<&[(&str, Value)]>,
    ) -> Result<Value, String> {
        self.validate_scroll_element(object).map_err(|(_, reason)| reason)?;
        if !matches!(args.first(), Some(Value::Object(_) | Value::Host(_) | Value::Function(_))) {
            return self.element_scroll_into_view(object, args);
        }
        let Some([("behavior", behavior), ("block", block), ("inline", inline), ("container", container)]) = fields else {
            return Err("scrollIntoView requires runtime ScrollIntoViewOptions conversion.".into());
        };
        let smooth = matches!(behavior, Value::String(value) if value == "smooth");
        if !(smooth || matches!(behavior, Value::Undefined) || matches!(behavior, Value::String(value) if value == "auto" || value == "instant")) {
            return Err("Smooth or invalid scrollIntoView behavior is not supported.".into());
        }
        let inline = match inline {
            Value::Undefined => ScrollIntoViewBlock::Nearest,
            Value::String(value) if value == "start" => ScrollIntoViewBlock::Start,
            Value::String(value) if value == "center" => ScrollIntoViewBlock::Center,
            Value::String(value) if value == "end" => ScrollIntoViewBlock::End,
            Value::String(value) if value == "nearest" => ScrollIntoViewBlock::Nearest,
            _ => return Err("Invalid scrollIntoView inline option.".into()),
        };
        if !(matches!(container, Value::Undefined) || matches!(container, Value::String(value) if value == "all" || value == "nearest")) {
            return Err("Invalid scrollIntoView container option.".into());
        }
        let block = match block {
            Value::Undefined => ScrollIntoViewBlock::Start,
            Value::String(value) if value == "start" => ScrollIntoViewBlock::Start,
            Value::String(value) if value == "center" => ScrollIntoViewBlock::Center,
            Value::String(value) if value == "end" => ScrollIntoViewBlock::End,
            Value::String(value) if value == "nearest" => ScrollIntoViewBlock::Nearest,
            _ => return Err("Invalid scrollIntoView block option.".into()),
        };
        let nearest_container = matches!(container, Value::String(value) if value == "nearest");
        self.scroll_element_into_view_block_with_behavior(object, block, inline, nearest_container, smooth)
    }

    /// Show an element that got the focus, unless it is seen already.
    pub(super) fn scroll_to_focus(&mut self, object: u32) -> Result<Value, String> {
        self.scroll_element_into_view_block(object, ScrollIntoViewBlock::Focused, ScrollIntoViewBlock::Focused, false)
    }

    /// https://drafts.csswg.org/cssom-view/#scroll-to-the-beginning-of-the-document
    pub(super) fn scroll_to_beginning(&mut self, root: u32) -> Result<(), String> {
        self.element_scroll_offset(root, Axis::X, Some(0.0))?;
        self.element_scroll_offset(root, Axis::Y, Some(0.0)).map(|_| ())
    }

    fn scroll_element_into_view_block(
        &mut self,
        object: u32,
        block: ScrollIntoViewBlock,
        inline: ScrollIntoViewBlock,
        nearest_container: bool,
    ) -> Result<Value, String> {
        self.scroll_element_into_view_block_with_behavior(object, block, inline, nearest_container, false)
    }

    fn scroll_element_into_view_block_with_behavior(
        &mut self, object: u32, block: ScrollIntoViewBlock,
        inline: ScrollIntoViewBlock, nearest_container: bool, smooth: bool,
    ) -> Result<Value, String> {
        let node = self.dom_node(object)?;
        self.state.rebuild(self.doc)?;
        if !self.doc.nodes.connected(node) {
            self.state.work(1)?;
            return Ok(Value::Undefined);
        }
        let root = self.doc.root_element()
            .ok_or("scrollIntoView requires a document element.")?;
        let geometry = self.state.geometry.as_mut()
            .ok_or("scrollIntoView requires the document renderer.")?;
        if smooth {
            geometry.smooth_scroll_into_view(self.doc, self.forms, node, root,
                self.doc.nodes.parents(), block, inline, nearest_container,
                &mut self.state.host_work, &mut self.state.copy_work)?;
        } else {
            geometry.scroll_into_view(self.doc, self.forms, node, root,
                self.doc.nodes.parents(), block, inline, nearest_container,
                &mut self.state.host_work, &mut self.state.copy_work)?;
        }
        Ok(Value::Undefined)
    }

}

impl Bridge<'_> {
    pub(super) fn element_scroll_method(
        &mut self,
        object: u32,
        method: &str,
        args: &[Value],
        fields: Option<&[(&str, Value)]>,
    ) -> Result<Value, String> {
        self.validate_scroll_element(object).map_err(|(_, reason)| reason)?;
        let (left, top, smooth) = if let Some([("behavior", behavior), ("left", left), ("top", top)]) = fields {
            let smooth = matches!(behavior, Value::String(value) if value == "smooth");
            if !(smooth || matches!(behavior, Value::Undefined) || matches!(behavior, Value::String(value) if value == "auto" || value == "instant")) {
                return Err("Smooth or invalid scroll method behavior is not supported.".into());
            }
            let number = |value: &Value| -> Result<Option<f64>, String> { match value {
                Value::Undefined => Ok(None),
                Value::Number(value) => Ok(Some(*value)),
                _ => Err("Scroll method coordinates require numeric conversion.".into()),
            }};
            (number(left)?, number(top)?, smooth)
        } else {
            let [Value::Number(left), Value::Number(top), ..] = args else {
                return Err("Scroll method requires a ScrollToOptions dictionary or two numbers.".into());
            };
            (Some(*left), Some(*top), false)
        };
        let relative = method == "scrollBy";
        if smooth {
            self.state.rebuild(self.doc)?;
            let node = self.dom_node(object)?;
            if self.doc.root_element() != Some(node) {
                return Err("Smooth nested scroll methods are not supported.".into());
            }
            let geometry = self.state.geometry.as_mut()
                .ok_or("Scroll offsets require the document renderer.")?;
            geometry.smooth_root_scroll_offsets(self.doc, self.forms, node, left, top, relative,
                &mut self.state.host_work, &mut self.state.copy_work)?;
            return Ok(Value::Undefined);
        }
        if let Some(left) = left {
            let current = if relative {
                match self.element_scroll_offset(object, Axis::X, None)? {
                    Value::Number(value) => value,
                    _ => unreachable!(),
                }
            } else { 0.0 };
            self.element_scroll_offset(object, Axis::X, Some(current + left))?;
        }
        if let Some(top) = top {
            let current = if relative {
                match self.element_scroll_offset(object, Axis::Y, None)? {
                    Value::Number(value) => value,
                    _ => unreachable!(),
                }
            } else { 0.0 };
            self.element_scroll_offset(object, Axis::Y, Some(current + top))?;
        }
        Ok(Value::Undefined)
    }
}

impl Bridge<'_> {
    pub(super) fn window_scroll_method(
        &mut self,
        method: &str,
        args: &[Value],
        fields: Option<&[(&str, Value)]>,
    ) -> Result<Value, String> {
        self.state.rebuild(self.doc)?;
        let root = self.doc.root_element()
            .ok_or("Window scrolling requires a document element.")?;
        self.element_scroll_method(node_handle(root), method, args, fields)
    }
}

impl Bridge<'_> {
    pub(super) fn window_viewport_property(&mut self, property: &str) -> Result<Value, String> {
        self.state.rebuild(self.doc)?;
        let root = self.doc.root_element()
            .ok_or("Window viewport geometry requires a document element.")?;
        let value = match property {
            "scrollX" | "pageXOffset" => self.element_scroll_offset(node_handle(root), Axis::X, None)?,
            "scrollY" | "pageYOffset" => self.element_scroll_offset(node_handle(root), Axis::Y, None)?,
            "innerWidth" | "innerHeight" => if let Some(size) = self.window_size(property) { Value::Number(size) } else {
                let geometry = self.state.geometry.as_mut()
                    .ok_or("Window viewport dimensions require the document renderer.")?;
                let dimension = if property == "innerWidth" { "clientWidth" } else { "clientHeight" };
                Value::Number(geometry.read(self.doc, self.forms, root, true, dimension,
                    &mut self.state.host_work, &mut self.state.copy_work)?)
            }
            _ => return Err("Unknown Window viewport property.".into()),
        };
        Ok(value)
    }
}
