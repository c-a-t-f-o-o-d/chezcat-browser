//! Which elements render when SVG is used as an image. Such documents never
//! run scripts, handle events or fetch other resources.
//! https://www.w3.org/TR/SVG2/conform.html and
//! https://www.w3.org/TR/SVG2/struct.html#ConditionalProcessing
use super::*;

/// The primary language reported to pages.
const LANGUAGE: &str = "en";

/// Elements without graphics or style of their own.
pub(super) fn inert(name: &str) -> bool {
    matches!(
        name,
        "title" | "desc" | "metadata" | "script" | "style" | "view" | "animate" | "animateMotion"
            | "animateTransform" | "set" | "discard" | "mpath"
    )
}

/// How inline markup keeps an element: drawn with its content, or only as an
/// identifier. None are unknown and leave the image with all they contain.
pub(crate) fn content(name: &str) -> Option<bool> {
    let drawn = matches!(
        name,
        "svg" | "g" | "a" | "defs" | "switch" | "symbol" | "use" | "image" | "clipPath" | "mask" | "pattern" | "marker"
            | "linearGradient" | "radialGradient" | "stop" | "circle" | "ellipse" | "line" | "path" | "polygon"
            | "polyline" | "rect" | "text" | "tspan" | "textPath" | "foreignObject" | "filter" | "feBlend" | "feColorMatrix"
            | "feComponentTransfer" | "feComposite" | "feConvolveMatrix" | "feDiffuseLighting" | "feDisplacementMap"
            | "feDistantLight" | "feDropShadow" | "feFlood" | "feFuncA" | "feFuncB" | "feFuncG" | "feFuncR"
            | "feGaussianBlur" | "feImage" | "feMerge" | "feMergeNode" | "feMorphology" | "feOffset" | "fePointLight"
            | "feSpecularLighting" | "feSpotLight" | "feTile" | "feTurbulence"
    );
    (drawn || inert(name)).then_some(drawn)
}

/// Languages that foreign objects can show, by their namespace. MathML Core
/// 2.2.1 asks for its own.
const EXTENSIONS: [&str; 2] = ["http://www.w3.org/1999/xhtml", "http://www.w3.org/1998/Math/MathML"];

/// Conditional processing attributes. An element needs all of its extensions,
/// and an empty list never holds. SVG 2 ignores the older feature strings.
pub(super) fn admitted(node: &Node) -> bool {
    node.attr("requiredExtensions").is_none_or(|names| {
        let mut names = names.split_ascii_whitespace().peekable();
        names.peek().is_some() && names.all(|name| EXTENSIONS.contains(&name))
    })
        && node.attr("systemLanguage").is_none_or(|tags| {
            tags.split(',').any(|tag| tag.trim().split('-').next().is_some_and(|tag| tag.eq_ignore_ascii_case(LANGUAGE)))
        })
}

impl Renderer<'_> {
    /// The child that a switch renders.
    pub(super) fn selected(&self, index: usize) -> Option<usize> {
        self.nodes[index].children.iter().copied().find(|&child| {
            let node = &self.nodes[child];
            let drawn = matches!(
                node.name.as_str(),
                "a" | "g" | "svg" | "switch" | "use" | "image" | "text" | "rect" | "circle" | "ellipse" | "line"
                    | "polyline" | "polygon" | "path" | "foreignObject"
            );
            drawn && admitted(node)
        })
    }
}
