//! Names and records of SVG and MathML elements in HTML markup.
//! https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inforeign
use super::*;

const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// The local name when HTML gives the element its behavior, otherwise empty.
pub(crate) fn html_name(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Element { tag, .. } if !matches!(node.namespace, Namespace::Svg | Namespace::Other) => tag,
        _ => "",
    }
}

/// Like `html_name`, with the two SVG elements that also carry page resources.
pub(crate) fn resource_name(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Element { tag, .. } if node.namespace == Namespace::Svg && matches!(tag.as_str(), "script" | "style") => tag,
        _ => html_name(node),
    }
}

/// Whether this is an element of the MathML namespace.
pub(crate) fn is_mathml(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Element { expanded_name, .. } if node.namespace == Namespace::Other
        && matches!(expanded_name.first().map(|name| &name.namespace), Some(element_names::ElementNamespaceValue::Other(uri)) if *uri == MATHML))
}

/// Whether an element of another namespace than HTML is plain data, so that a
/// script can insert it. Every such element is, also when its name is one of
/// HTML.
pub(crate) fn foreign_data(node: &Node) -> bool {
    matches!(node.namespace, Namespace::Svg | Namespace::Other) && matches!(node.kind, NodeKind::Element { .. })
}

/// The name that decides what an element does in a page. An element of another
/// namespace has none when its name belongs to an HTML element: it is no frame,
/// control or picture. https://dom.spec.whatwg.org/#concept-element-local-name
pub(crate) fn known_name(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Element { tag, .. } if node.namespace == Namespace::Svg && !html_only(tag) => tag,
        _ => resource_name(node),
    }
}

/// Names of HTML elements with behavior that no SVG element has.
fn html_only(tag: &str) -> bool {
    matches!(tag, "iframe" | "frame" | "frameset" | "object" | "embed" | "link" | "base" | "meta" | "source" | "track" | "audio" | "video" | "canvas"
        | "img" | "picture" | "map" | "area" | "param" | "input" | "select" | "option" | "optgroup" | "datalist" | "textarea" | "button" | "form"
        | "fieldset" | "legend" | "label" | "output" | "meter" | "progress" | "details" | "summary" | "dialog" | "template" | "slot" | "noscript"
        | "html" | "head" | "body")
}

pub(super) fn local(doc: &Document, node: usize) -> &str {
    match &doc.nodes[node].kind {
        NodeKind::Element { tag, .. } => tag,
        _ => "",
    }
}

pub(super) fn math_text_name(name: &str) -> bool { matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext") }

/// A MathML element whose character content is ordinary HTML content.
pub(super) fn math_text_point(doc: &Document, node: usize) -> bool {
    doc.nodes[node].namespace == Namespace::Other && math_text_name(local(doc, node))
}

pub(super) fn html_point_name(namespace: Namespace, name: &str, encoding: Option<&str>) -> bool {
    match namespace {
        Namespace::Svg => matches!(name, "foreignObject" | "desc" | "title"),
        Namespace::Other => name == "annotation-xml" && encoding.is_some_and(|value|
            value.eq_ignore_ascii_case("text/html") || value.eq_ignore_ascii_case("application/xhtml+xml")),
        _ => false,
    }
}

/// A foreign element that holds HTML content.
pub(super) fn html_point(doc: &Document, node: usize) -> bool {
    let namespace = doc.nodes[node].namespace;
    matches!(namespace, Namespace::Svg | Namespace::Other)
        && html_point_name(namespace, local(doc, node), doc.attr(node, "encoding"))
}

/// Foreign elements in the special category, which also end every element scope.
/// Other foreign ancestors do not hide an open HTML element.
pub(super) fn special(doc: &Document, node: usize) -> bool {
    match doc.nodes[node].namespace {
        Namespace::Svg => matches!(local(doc, node), "foreignObject" | "desc" | "title"),
        Namespace::Other => math_text_name(local(doc, node)) || local(doc, node) == "annotation-xml",
        Namespace::Html => false,
        // An element of unknown origin never lets a search continue.
        Namespace::None | Namespace::UnknownForeign => true,
    }
}

/// HTML start tags that end foreign content.
pub(super) fn breakout(tag: &Tag) -> bool {
    matches!(tag.name.as_str(), "b" | "big" | "blockquote" | "body" | "br" | "center" | "code" | "dd" | "div" | "dl" | "dt"
        | "em" | "embed" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "hr" | "i" | "img" | "li" | "listing" | "menu"
        | "meta" | "nobr" | "ol" | "p" | "pre" | "ruby" | "s" | "small" | "span" | "strong" | "strike" | "sub" | "sup"
        | "table" | "tt" | "u" | "ul" | "var")
        || tag.name == "font" && tag.attrs.iter().any(|(name, _)| matches!(name.as_str(), "color" | "face" | "size"))
}

/// Build the native record with adjusted names. The token's name stays in place.
pub(super) fn element(tag: &mut Tag, namespace: Namespace) -> Result<NodeKind, String> {
    let svg = namespace == Namespace::Svg;
    let mut attrs = Vec::new();
    attrs.try_reserve_exact(tag.attrs.len()).map_err(|_| "Cannot reserve foreign attributes.")?;
    for (name, value) in tag.attrs.drain(..) {
        let adjusted = if svg { svg_attribute(&name) } else { (name == "definitionurl").then_some("definitionURL") };
        let name = match adjusted { Some(name) => copied(name)?, None => name };
        let mut attribute = Attribute::unqualified(name, value);
        if let Some((uri, prefix, local)) = foreign_attribute(attribute.name.qualified.as_str()) {
            attribute.name.namespace = AttributeName::namespace_storage(Some(AttributeNamespace {
                uri: copied(uri)?.into(), prefix: prefix.map(copied).transpose()?.map(Into::into), local: copied(local)?.into(),
            }))?;
        }
        attrs.push(attribute);
    }
    let (name, expanded_name) = if svg {
        (copied(svg_tag(&tag.name).unwrap_or(&tag.name))?, Vec::new())
    } else {
        let mut names = Vec::new();
        names.try_reserve_exact(1).map_err(|_| "Cannot reserve MathML element name.")?;
        names.push(element_names::ExpandedElementName {
            namespace: element_names::ElementNamespaceValue::Other(copied(MATHML)?.into()), prefix: None, local: None,
        });
        (copied(&tag.name)?, names)
    };
    Ok(NodeKind::Element { tag: name, expanded_name, id: tag.id.take(), href: tag.href.take(), attrs })
}

fn copied(text: &str) -> Result<String, String> {
    let mut copy = String::new();
    copy.try_reserve_exact(text.len()).map_err(|_| "Cannot reserve foreign name.")?;
    copy.push_str(text);
    Ok(copy)
}

fn foreign_attribute(name: &str) -> Option<(&'static str, Option<&'static str>, &'static str)> {
    Some(match name {
        "xlink:actuate" => (XLINK, Some("xlink"), "actuate"),
        "xlink:arcrole" => (XLINK, Some("xlink"), "arcrole"),
        "xlink:href" => (XLINK, Some("xlink"), "href"),
        "xlink:role" => (XLINK, Some("xlink"), "role"),
        "xlink:show" => (XLINK, Some("xlink"), "show"),
        "xlink:title" => (XLINK, Some("xlink"), "title"),
        "xlink:type" => (XLINK, Some("xlink"), "type"),
        "xml:lang" => (XML, Some("xml"), "lang"),
        "xml:space" => (XML, Some("xml"), "space"),
        "xmlns" => (XMLNS, None, "xmlns"),
        "xmlns:xlink" => (XMLNS, Some("xmlns"), "xlink"),
        _ => return None,
    })
}

// Lowercase token names cannot match an adjusted name, so an exact ASCII
// comparison against the short specification lists is unambiguous.
fn restore(name: &str, names: &'static [&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|adjusted| adjusted.len() == name.len() && adjusted.eq_ignore_ascii_case(name))
}

fn svg_tag(name: &str) -> Option<&'static str> {
    restore(name, &["altGlyph", "altGlyphDef", "altGlyphItem", "animateColor", "animateMotion", "animateTransform", "clipPath",
        "feBlend", "feColorMatrix", "feComponentTransfer", "feComposite", "feConvolveMatrix", "feDiffuseLighting",
        "feDisplacementMap", "feDistantLight", "feDropShadow", "feFlood", "feFuncA", "feFuncB", "feFuncG", "feFuncR",
        "feGaussianBlur", "feImage", "feMerge", "feMergeNode", "feMorphology", "feOffset", "fePointLight", "feSpecularLighting",
        "feSpotLight", "feTile", "feTurbulence", "foreignObject", "glyphRef", "linearGradient", "radialGradient", "textPath"])
}

fn svg_attribute(name: &str) -> Option<&'static str> {
    restore(name, &["attributeName", "attributeType", "baseFrequency", "baseProfile", "calcMode", "clipPathUnits",
        "diffuseConstant", "edgeMode", "filterUnits", "glyphRef", "gradientTransform", "gradientUnits", "kernelMatrix",
        "kernelUnitLength", "keyPoints", "keySplines", "keyTimes", "lengthAdjust", "limitingConeAngle", "markerHeight",
        "markerUnits", "markerWidth", "maskContentUnits", "maskUnits", "numOctaves", "pathLength", "patternContentUnits",
        "patternTransform", "patternUnits", "pointsAtX", "pointsAtY", "pointsAtZ", "preserveAlpha", "preserveAspectRatio",
        "primitiveUnits", "refX", "refY", "repeatCount", "repeatDur", "requiredExtensions", "requiredFeatures",
        "specularConstant", "specularExponent", "spreadMethod", "startOffset", "stdDeviation", "stitchTiles", "surfaceScale",
        "systemLanguage", "tableValues", "targetX", "targetY", "textLength", "viewBox", "viewTarget", "xChannelSelector",
        "yChannelSelector", "zoomAndPan"])
}
