//! SVG and MathML insertion for full HTML documents.
//! https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inforeign
//! Checked fragments keep their separate passive SVG admission.
use super::*;

const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

type Cancel<'a> = Option<&'a dyn Fn() -> Result<(), String>>;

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

/// Where the parser continues after the foreign rules have seen a tag token.
pub(super) enum Action {
    /// The current HTML insertion rules process the token.
    Html,
    Consumed,
    /// The document has no room for the element.
    Full,
}

fn local(doc: &Document, node: usize) -> &str {
    match &doc.nodes[node].kind {
        NodeKind::Element { tag, .. } => tag,
        _ => "",
    }
}

/// Parsed SVG and MathML elements. Fragment recovery uses its own unknown class.
fn foreign(doc: &Document, node: usize) -> bool {
    matches!(doc.nodes[node].namespace, Namespace::Svg | Namespace::Other)
}

fn math_text_point(doc: &Document, node: usize) -> bool {
    doc.nodes[node].namespace == Namespace::Other
        && matches!(local(doc, node), "mi" | "mo" | "mn" | "ms" | "mtext")
}

fn html_point(doc: &Document, node: usize) -> bool {
    match doc.nodes[node].namespace {
        Namespace::Svg => matches!(local(doc, node), "foreignObject" | "desc" | "title"),
        Namespace::Other => local(doc, node) == "annotation-xml"
            && doc.attr(node, "encoding").is_some_and(|value| value.eq_ignore_ascii_case("text/html")
                || value.eq_ignore_ascii_case("application/xhtml+xml")),
        _ => false,
    }
}

/// Foreign elements in the special category, which also end every element scope.
/// Other foreign ancestors do not hide an open HTML element.
pub(super) fn boundary(doc: &Document, node: usize) -> bool {
    match doc.nodes[node].namespace {
        Namespace::Html => false,
        Namespace::Svg => matches!(local(doc, node), "foreignObject" | "desc" | "title"),
        Namespace::Other => matches!(local(doc, node), "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"),
        Namespace::None | Namespace::UnknownForeign => true,
    }
}

/// Comments, instructions and CDATA sections see the actual current node.
pub(super) fn current(doc: &Document, stack: &[usize]) -> bool {
    foreign(doc, *stack.last().unwrap())
}

/// Characters at an integration point follow the HTML insertion rules.
pub(super) fn owns_text(doc: &Document, stack: &[usize]) -> bool {
    let node = *stack.last().unwrap();
    foreign(doc, node) && !math_text_point(doc, node) && !html_point(doc, node)
}

pub(super) fn text(doc: &mut Document, parent: usize, text: String, limit: usize, check: Cancel<'_>) -> Result<bool, String> {
    let text = if text.contains('\0') { html_raw_text(&text, check)? } else { text };
    append_text_value(doc, parent, text, limit)
}

/// Read a CDATA section up to its end or the end of input. Nothing in it is markup.
pub(super) fn cdata(rest: &str, check: Cancel<'_>) -> Result<(String, usize), String> {
    const OPEN: usize = "<![CDATA[".len();
    let bytes = rest.as_bytes();
    let (mut position, mut end, mut next) = (OPEN, None, OPEN);
    while position < bytes.len() {
        if position >= next {
            if let Some(check) = check { check()?; }
            next = position.saturating_add(RAW_TEXT_CHECK_BYTES);
        }
        let limit = next.min(bytes.len());
        let Some(offset) = bytes[position..limit].iter().position(|&byte| byte == b']') else { position = limit; continue; };
        position += offset;
        if bytes[position..].starts_with(b"]]>") { end = Some(position); break; }
        position += 1;
    }
    let content = &rest[OPEN..end.unwrap_or(rest.len())];
    let mut data = String::new();
    data.try_reserve_exact(content.len()).map_err(|_| "Cannot reserve CDATA section text.")?;
    data.push_str(content);
    Ok((data, end.map_or(rest.len(), |end| end + 3)))
}

fn breakout(tag: &Tag) -> bool {
    matches!(tag.name.as_str(), "b" | "big" | "blockquote" | "body" | "br" | "center" | "code" | "dd" | "div" | "dl" | "dt"
        | "em" | "embed" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "hr" | "i" | "img" | "li" | "listing" | "menu"
        | "meta" | "nobr" | "ol" | "p" | "pre" | "ruby" | "s" | "small" | "span" | "strong" | "strike" | "sub" | "sup"
        | "table" | "tt" | "u" | "ul" | "var")
        || tag.name == "font" && tag.attrs.iter().any(|(name, _)| matches!(name.as_str(), "color" | "face" | "size"))
}

fn leave(doc: &Document, stack: &mut Vec<usize>) {
    while stack.len() > 1 {
        let node = *stack.last().unwrap();
        if !foreign(doc, node) || math_text_point(doc, node) || html_point(doc, node) { break; }
        stack.pop();
    }
}

/// Dispatch one tag token. HTML tokens leave the stack ready for the HTML rules.
pub(super) fn tag(doc: &mut Document, stack: &mut Vec<usize>, tag: &mut Tag, limit: usize, strict: bool) -> Result<Action, String> {
    let node = *stack.last().unwrap();
    if !foreign(doc, node) { return Ok(Action::Html); }
    let name = tag.name.as_str();
    if tag.closing {
        if matches!(name, "br" | "p") {
            leave(doc, stack);
            return Ok(Action::Html);
        }
        for position in (1..stack.len()).rev() {
            let open = stack[position];
            if !foreign(doc, open) { return Ok(Action::Html); }
            // Adjusted SVG names differ from the lowercase token only in case.
            if local(doc, open).eq_ignore_ascii_case(name) {
                stack.truncate(position);
                return Ok(Action::Consumed);
            }
        }
        return Ok(Action::Consumed);
    }
    if html_point(doc, node)
        || math_text_point(doc, node) && !matches!(name, "mglyph" | "malignmark")
        || name == "svg" && doc.nodes[node].namespace == Namespace::Other && local(doc, node) == "annotation-xml" {
        return Ok(Action::Html);
    }
    if breakout(tag) {
        leave(doc, stack);
        return Ok(Action::Html);
    }
    let deep = !tag.self_closing && stack.len() == MAX_DEPTH;
    if doc.nodes.len() >= limit || deep {
        if !strict { return Ok(Action::Full); }
        return Err(if deep { format!("HTML document nesting limit reached ({MAX_DEPTH} open nodes).") }
            else { format!("HTML document node limit reached ({limit} nodes).") });
    }
    let namespace = doc.nodes[node].namespace;
    let (kind, closed) = (element(tag, namespace)?, tag.self_closing);
    doc.nodes.try_reserve(1).map_err(|_| "Cannot reserve foreign element.")?;
    doc.nodes[node].children.try_reserve(1).map_err(|_| "Cannot reserve foreign element edge.")?;
    stack.try_reserve(1).map_err(|_| "Cannot reserve foreign element stack.")?;
    let made = doc.nodes.len();
    if tag.duplicate_attributes && matches!(tag.name.as_str(), "script" | "style" | "link") {
        doc.nonce_unsafe_nodes.insert(made);
    }
    doc.nodes.push(Node { kind, namespace, children: Vec::new() });
    doc.nodes[node].children.push(made);
    if !closed { stack.push(made); }
    Ok(Action::Consumed)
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
