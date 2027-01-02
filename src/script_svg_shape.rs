//! The interfaces of SVG elements that are drawn, with the methods that tell
//! where an element stands and how its path runs.
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGraphicsElement
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGeometryElement
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::image::{SvgBoxParts, SvgOutline, SvgPlace};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::{ScriptedOperation, BOX_OPTIONS, GIVEN_POINT};
use std::sync::Arc;

const fn scripted(operation: ScriptedOperation) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |bridge, object, _| bridge.native_node_access(object), act: Act::Scripted(operation) }
}

const FLOAT: Type = Type::Float { single: true, unrestricted: false };
const POINT: Type = Type::Interface("DOMPoint");
const PLACE: &[Signature] = &[Signature::new(&[], Type::Nullable(&Type::Interface("DOMMatrix")))];
const TOUCHES: &[Signature] = &[Signature::new(&[GIVEN_POINT], Type::Boolean)];

/// The interface of a shape, whose geometry is one path.
pub(super) fn shape(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "path" => "SVGPathElement",
        "rect" => "SVGRectElement",
        "circle" => "SVGCircleElement",
        "ellipse" => "SVGEllipseElement",
        "line" => "SVGLineElement",
        "polyline" => "SVGPolylineElement",
        "polygon" => "SVGPolygonElement",
        _ => return None,
    })
}

/// Whether an element can draw something itself or in its content.
fn graphics(tag: &str) -> bool {
    shape(tag).is_some() || matches!(script_svg_time::interface(tag), "SVGGraphicsElement" | "SVGSVGElement" | "SVGTextElement" | "SVGTSpanElement" | "SVGTextPathElement")
}

/// `transform` and the members of SVGTests have no description yet.
pub(super) static GRAPHICS: Interface<Handles> = Interface {
    name: "SVGGraphicsElement",
    parent: Parent::Described(&script_foreign_element::SVG),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| graphics(tag(bridge.doc, node))),
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("getBBox",
            &[Signature::new(&[Argument::or("options", Type::Dictionary(&BOX_OPTIONS), DefaultValue::EmptyDictionary).converts_itself()], Type::Interface("DOMRect"))],
            scripted(ScriptedOperation::ELEMENT_BOX)),
        Member::operation("getCTM", PLACE, scripted(ScriptedOperation::NEAR_MATRIX)),
        Member::operation("getScreenCTM", PLACE, scripted(ScriptedOperation::FAR_MATRIX)),
    ],
    live: LiveProperties::NONE,
};

/// `pathLength` has no description yet.
pub(super) static GEOMETRY: Interface<Handles> = Interface {
    name: "SVGGeometryElement",
    parent: Parent::Described(&GRAPHICS),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| shape(tag(bridge.doc, node)).is_some()),
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("isPointInFill", TOUCHES, scripted(ScriptedOperation::POINT_IN_FILL)),
        Member::operation("isPointInStroke", TOUCHES, scripted(ScriptedOperation::POINT_IN_STROKE)),
        Member::operation("getTotalLength", &[Signature::new(&[], FLOAT)], scripted(ScriptedOperation::PATH_LENGTH)),
        Member::operation("getPointAtLength", &[Signature::new(&[Argument::new("distance", FLOAT)], POINT)], scripted(ScriptedOperation::PATH_POINT)),
    ],
    live: LiveProperties::NONE,
};

static PATH_DATA_SETTINGS: Dictionary = Dictionary {
    name: "SVGPathDataSettings",
    parent: None,
    fields: &[Field::or("normalize", Type::Boolean, DefaultValue::Boolean(false))],
};

/// What scripts get is a plain object with these two properties.
static PATH_SEGMENT: Dictionary = Dictionary {
    name: "SVGPathSegment",
    parent: None,
    fields: &[Field::required("type", Type::DomString), Field::required("values", Type::Sequence(&FLOAT))],
};
const SEGMENT: Type = Type::Dictionary(&PATH_SEGMENT);
const SEGMENTS: Type = Type::Sequence(&SEGMENT);

/// https://svgwg.org/specs/paths/#InterfaceSVGPathElement
pub(super) static PATH: Interface<Handles> = Interface {
    name: "SVGPathElement",
    parent: Parent::Described(&GEOMETRY),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| tag(bridge.doc, node) == "path"),
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("getPathSegmentAtLength", &[Signature::new(&[Argument::new("distance", FLOAT)], Type::Nullable(&Type::Object))], scripted(ScriptedOperation::PATH_SEGMENT_AT)),
        Member::operation("getPathData",
            &[Signature::new(&[Argument::or("settings", Type::Dictionary(&PATH_DATA_SETTINGS), DefaultValue::EmptyDictionary).converts_itself()], SEGMENTS)],
            scripted(ScriptedOperation::PATH_DATA)),
        Member::operation("setPathData", &[Signature::new(&[Argument::new("pathData", SEGMENTS).converts_itself()], Type::Undefined)], scripted(ScriptedOperation::SET_PATH_DATA)),
    ],
    live: LiveProperties::NONE,
};

/// Members of SVGSVGElement that make a new object.
pub(super) const NEW_POINT: Member<Handles> = Member::operation("createSVGPoint", &[Signature::new(&[], POINT)], scripted(ScriptedOperation::NEW_POINT));
pub(super) const NEW_MATRIX: Member<Handles> = Member::operation("createSVGMatrix", &[Signature::new(&[], Type::Interface("DOMMatrix"))], scripted(ScriptedOperation::NEW_MATRIX));
pub(super) const NEW_RECT: Member<Handles> = Member::operation("createSVGRect", &[Signature::new(&[], Type::Interface("DOMRect"))], scripted(ScriptedOperation::NEW_RECT));

const NO_LAYOUT: &str = "SVG geometry requires the actual document renderer.";

impl Bridge<'_> {
    pub(super) fn drawn_place(&mut self, object: u32) -> Result<Option<SvgPlace>, String> {
        let node = self.node(object)?;
        let geometry = self.state.geometry.as_mut().ok_or(NO_LAYOUT)?;
        geometry.svg_place(self.doc, self.forms, node, &mut self.state.host_work, &mut self.state.copy_work)
    }

    pub(super) fn drawn_box(&mut self, object: u32, parts: SvgBoxParts) -> Result<Option<[f64; 4]>, String> {
        let node = self.node(object)?;
        let geometry = self.state.geometry.as_mut().ok_or(NO_LAYOUT)?;
        geometry.svg_box(self.doc, self.forms, node, parts, &mut self.state.host_work, &mut self.state.copy_work)
    }

    pub(super) fn drawn_outline(&mut self, object: u32, stroke: bool) -> Result<Option<Arc<SvgOutline>>, String> {
        let node = self.node(object)?;
        let geometry = self.state.geometry.as_mut().ok_or(NO_LAYOUT)?;
        geometry.svg_outline(self.doc, self.forms, node, stroke, &mut self.state.host_work, &mut self.state.copy_work)
    }
}

#[cfg(test)]
#[path = "script_svg_shape_tests.rs"]
mod tests;
