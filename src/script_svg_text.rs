//! The interfaces of SVG text elements, with the methods that measure text.
//! https://www.w3.org/TR/SVG2/text.html#DOMInterfaces
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::image::PlacedText;
use crate::interface_description::{Argument, DefaultValue, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::{ScriptedOperation, POINT_INIT};
use std::ops::Range;
use std::sync::Arc;

const fn scripted(operation: ScriptedOperation) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |bridge, object, _| bridge.native_node_access(object), act: Act::Scripted(operation) }
}

const FLOAT: Type = Type::Float { single: true, unrestricted: false };
const INDEX: Argument = Argument::new("charnum", Type::UNSIGNED_LONG);
const POINT_OF: &[Signature] = &[Signature::new(&[INDEX], Type::Interface("DOMPoint"))];

/// `textLength`, `lengthAdjust` and `selectSubString` have no description yet.
pub(super) static CONTENT: Interface<Handles> = Interface {
    name: "SVGTextContentElement",
    parent: Parent::Named("SVGGraphicsElement"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| matches!(tag(bridge.doc, node), "text" | "tspan" | "textPath")),
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("getNumberOfChars", &[Signature::new(&[], Type::LONG)], scripted(ScriptedOperation::TEXT_CHARACTERS)),
        Member::operation("getComputedTextLength", &[Signature::new(&[], FLOAT)], scripted(ScriptedOperation::TEXT_LENGTH)),
        Member::operation("getSubStringLength", &[Signature::new(&[INDEX, Argument::new("nchars", Type::UNSIGNED_LONG)], FLOAT)],
            scripted(ScriptedOperation::TEXT_PART_LENGTH)),
        Member::operation("getStartPositionOfChar", POINT_OF, scripted(ScriptedOperation::TEXT_START)),
        Member::operation("getEndPositionOfChar", POINT_OF, scripted(ScriptedOperation::TEXT_END)),
        Member::operation("getExtentOfChar", &[Signature::new(&[INDEX], Type::Interface("DOMRect"))], scripted(ScriptedOperation::TEXT_EXTENT)),
        Member::operation("getRotationOfChar", &[Signature::new(&[INDEX], FLOAT)], scripted(ScriptedOperation::TEXT_ANGLE)),
        Member::operation("getCharNumAtPosition",
            &[Signature::new(&[Argument::or("point", Type::Dictionary(&POINT_INIT), DefaultValue::EmptyDictionary).converts_itself()], Type::LONG)],
            scripted(ScriptedOperation::TEXT_AT)),
    ],
    live: LiveProperties::NONE,
};

impl Bridge<'_> {
    /// The placed characters around an element of a text, and its own part.
    pub(super) fn placed_text(&mut self, object: u32) -> Result<Option<(Arc<PlacedText>, Range<usize>)>, String> {
        let node = self.node(object)?;
        let mut at = Some(node);
        let text = loop {
            let Some(node) = at.filter(|&node| self.doc.nodes[node].namespace == crate::html::Namespace::Svg) else { return Ok(None) };
            if tag(self.doc, node) == "text" { break node; }
            self.state.work(1)?;
            at = self.doc.nodes.parent(node);
        };
        let geometry = self.state.geometry.as_mut().ok_or("SVG text requires the actual document renderer.")?;
        let placed = geometry.svg_text(self.doc, self.forms, text, &mut self.state.host_work, &mut self.state.copy_work)?;
        Ok(placed.map(|placed| { let range = placed.range(node); (placed, range) }))
    }
}

#[cfg(test)]
#[path = "script_svg_text_tests.rs"]
mod tests;
