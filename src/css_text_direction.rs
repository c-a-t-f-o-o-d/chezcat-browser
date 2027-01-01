//! How elements take part in the order of their text: `unicode-bidi`, the
//! `dir` attribute and the elements `bdi` and `bdo`.
//! https://www.w3.org/TR/css-writing-modes-4/#unicode-bidi
use crate::html::{Document, NodeKind};

/// How the text of an element is kept apart from the text around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirectionScope { Normal, Embed, Isolate, Override, IsolateOverride, Plaintext }

impl DirectionScope {
    pub(super) fn named(value: &str) -> Option<Self> {
        Some(match value {
            "normal" => Self::Normal,
            "embed" => Self::Embed,
            "isolate" | "-webkit-isolate" => Self::Isolate,
            "bidi-override" => Self::Override,
            "isolate-override" => Self::IsolateOverride,
            "plaintext" | "-webkit-plaintext" => Self::Plaintext,
            _ => return None,
        })
    }

    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Embed => "embed",
            Self::Isolate => "isolate",
            Self::Override => "bidi-override",
            Self::IsolateOverride => "isolate-override",
            Self::Plaintext => "plaintext",
        }
    }
}

fn dir(doc: &Document, node: usize) -> Option<&'static str> {
    let value = doc.attr(node, "dir")?;
    ["ltr", "rtl", "auto"].into_iter().find(|known| value.eq_ignore_ascii_case(known))
}

/// The language of an element. The attribute of XML counts before the other.
pub(super) fn language(doc: &Document, node: usize, parent: Option<crate::text_language::Tag>) -> Option<crate::text_language::Tag> {
    let NodeKind::Element { attrs, .. } = &doc.nodes[node].kind else { return parent };
    if attrs.is_empty() { return parent; }
    let xml = attrs.iter().find(|attr| attr.name.matches(Some("http://www.w3.org/XML/1998/namespace"), "lang"));
    crate::text_language::inherited(xml.map(|attr| attr.value.render_projection()), doc.attr(node, "lang"), parent)
}

/// The direction that an HTML element gets from its markup.
pub(super) fn attribute(doc: &Document, node: usize, tag: &str) -> Option<bool> {
    match dir(doc, node) {
        Some("auto") if by_value(doc, node, tag) =>
            Some(doc.attr(node, "value").and_then(|value| value.chars().find_map(crate::bidi::strong_direction)).unwrap_or(false)),
        Some("auto") => Some(automatic(doc, node)),
        Some(name) => Some(name == "rtl"),
        None if tag == "input" && input_type(doc, node, &["tel"]) => Some(false),
        None => (tag == "bdi").then(|| automatic(doc, node)),
    }
}

/// What the style sheet of the browser says about the text of an element.
pub(super) fn scope(doc: &Document, node: usize, tag: &str) -> DirectionScope {
    let dir = dir(doc, node);
    match tag {
        "bdo" => DirectionScope::IsolateOverride,
        "textarea" | "pre" if dir == Some("auto") => DirectionScope::Plaintext,
        "input" if dir == Some("auto") && input_type(doc, node, &["search", "tel", "url", "email"]) => DirectionScope::Plaintext,
        "bdi" | "output" | "ruby" | "rb" | "rt" | "rbc" | "rtc" => DirectionScope::Isolate,
        _ if dir.is_some() => DirectionScope::Isolate,
        _ => DirectionScope::Normal,
    }
}

fn input_type(doc: &Document, node: usize, types: &[&str]) -> bool {
    doc.attr(node, "type").is_some_and(|own| types.iter().any(|name| own.eq_ignore_ascii_case(name)))
}

/// Whether `dir=auto` looks at the value of an input and not at its content.
fn by_value(doc: &Document, node: usize, tag: &str) -> bool {
    tag == "input" && !input_type(doc, node, &["date", "month", "week", "time", "datetime-local", "number", "range", "color",
        "checkbox", "radio", "file", "image"])
}

/// The direction of the text in a form control. Without a result, the text
/// decides, which the user can change.
pub(crate) fn field_direction(doc: &Document, node: usize, style: &super::Style) -> Option<bool> {
    let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return Some(style.spacing_rtl) };
    let decides = style.direction_scope == DirectionScope::Plaintext && matches!(tag.as_str(), "input" | "textarea" | "button")
        || dir(doc, node) == Some("auto") && by_value(doc, node, tag);
    (!decides).then_some(style.spacing_rtl)
}

/// The first letter with a direction decides, outside of parts that have a
/// direction of their own.
/// https://html.spec.whatwg.org/multipage/dom.html#the-directionality
fn automatic(doc: &Document, node: usize) -> bool {
    let mut open: Vec<usize> = doc.nodes[node].children.iter().rev().copied().collect();
    while let Some(at) = open.pop() {
        match &doc.nodes[at].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                if let Some(rtl) = text.chars().find_map(crate::bidi::strong_direction) { return rtl; }
            }
            NodeKind::Element { tag, .. } if !matches!(tag.as_str(), "bdi" | "script" | "style" | "textarea") && dir(doc, at).is_none() =>
                open.extend(doc.nodes[at].children.iter().rev()),
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::{compute, Align};
    use std::collections::HashMap;

    fn of(sheet: &str, body: &str) -> (DirectionScope, bool, Align) {
        let doc = crate::html::parse(&format!("<style>{sheet}</style><body>{body}</body>"));
        let styles = compute(&doc, &HashMap::new());
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
        (styles[node].direction_scope, styles[node].spacing_rtl, styles[node].align)
    }

    #[test]
    fn markup_gives_direction_and_isolation() {
        use DirectionScope::*;
        for (body, scope, rtl) in [
            ("<b id=t>x</b>", Normal, false),
            ("<b id=t dir=RTL>x</b>", Isolate, true),
            ("<b id=t dir=sideways>x</b>", Normal, false),
            ("<div dir=rtl><b id=t>x</b></div>", Normal, true),
            ("<div dir=rtl><b id=t dir=ltr>x</b></div>", Isolate, false),
            ("<b id=t dir=auto>1 \u{5d0} a</b>", Isolate, true),
            ("<b id=t dir=auto>1</b>", Isolate, false),
            ("<div dir=rtl><b id=t dir=auto>1</b></div>", Isolate, false),
            // Parts with a direction of their own do not count.
            ("<b id=t dir=auto><i dir=ltr>a</i><bdi>a</bdi><i>\u{627}</i></b>", Isolate, true),
            ("<bdi id=t>\u{5d0}</bdi>", Isolate, true),
            ("<bdi>a</bdi><bdi id=t>\u{5d0}</bdi>", Isolate, true),
            ("<div dir=rtl><bdi id=t>a</bdi></div>", Isolate, false),
            ("<bdo id=t dir=rtl>a</bdo>", IsolateOverride, true),
            ("<pre id=t dir=auto>a</pre>", Plaintext, false),
        ] {
            let found = of("", body);
            assert_eq!((found.0, found.1), (scope, rtl), "{body}");
        }
    }

    #[test]
    fn the_cascade_sets_isolation_and_does_not_inherit_it() {
        use DirectionScope::*;
        let body = "<div class=p><b id=t dir=rtl>x</b></div>";
        for (sheet, scope) in [
            ("b{unicode-bidi:embed}", Embed), ("b{UNICODE-BIDI:Bidi-Override}", Override), ("b{unicode-bidi:isolate-override}", IsolateOverride),
            ("b{unicode-bidi:plaintext}", Plaintext), ("b{unicode-bidi:normal}", Normal), ("b{unicode-bidi:initial}", Normal), ("b{unicode-bidi:unset}", Normal),
            (".p{unicode-bidi:embed}", Isolate), (".p{unicode-bidi:embed}b{unicode-bidi:inherit}", Embed),
            ("b{unicode-bidi:embed;unicode-bidi:none}", Embed), ("b{--v:embed;unicode-bidi:var(--v)}", Embed), ("b{unicode-bidi:var(--none)}", Normal),
        ] {
            assert_eq!(of(sheet, body).0, scope, "{sheet}");
        }
    }

    #[test]
    fn alignment_to_the_start_is_kept_for_children_with_another_direction() {
        let at = |sheet: &str, body: &str| of(sheet, body).2;
        assert_eq!(at("", "<p id=t dir=rtl>x</p>"), Align::Right);
        assert_eq!(at("", "<div dir=rtl><p id=t dir=ltr>x</p></div>"), Align::Left);
        assert_eq!(at("div{text-align:end}", "<div><p id=t dir=rtl>x</p></div>"), Align::Left);
        assert_eq!(at("div{text-align:left}", "<div><p id=t dir=rtl>x</p></div>"), Align::Left);
        assert_eq!(at("p{direction:rtl;text-align:right}", "<p id=t>x</p>"), Align::Right);
        assert_eq!(at("", "<div dir=rtl><table><tr><th id=t>x</th></tr></table></div>"), Align::Center);
        assert_eq!(at("p{text-align:right;text-align:initial}", "<p id=t dir=rtl>x</p>"), Align::Right);
    }
}
