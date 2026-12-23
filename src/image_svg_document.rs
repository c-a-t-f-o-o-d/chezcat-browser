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

/// Conditional processing attributes. No extension is supported, and SVG 2
/// ignores the older feature strings.
pub(super) fn admitted(node: &Node) -> bool {
    node.attr("requiredExtensions").is_none()
        && node.attr("systemLanguage").is_none_or(|tags| {
            tags.split(',').any(|tag| tag.trim().split('-').next().is_some_and(|tag| tag.eq_ignore_ascii_case(LANGUAGE)))
        })
}

impl Renderer<'_> {
    /// The child that a switch renders. Unsupported foreign content gives way
    /// to the alternatives that follow it.
    pub(super) fn selected(&self, index: usize) -> Option<usize> {
        self.nodes[index].children.iter().copied().find(|&child| {
            let node = &self.nodes[child];
            matches!(
                node.name.as_str(),
                "a" | "g" | "svg" | "switch" | "use" | "image" | "text" | "rect" | "circle" | "ellipse" | "line"
                    | "polyline" | "polygon" | "path"
            ) && admitted(node)
        })
    }
}
