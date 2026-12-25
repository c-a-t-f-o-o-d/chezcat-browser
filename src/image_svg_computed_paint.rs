//! Finite original paint values shared by document cascade and SVG renderer.
use super::*;
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaintValues {
    pub(super) color: Option<u32>,
    pub(super) fill: Paint,
    pub(super) stroke: Paint,
    /// Color, fill and stroke set by this element rather than inherited.
    pub(super) specified: [bool; 3],
    /// Other presentation values, as property index and checked text. No text
    /// means that the winning declaration could not be computed.
    declared: Declared,
    /// The same values inherited from ancestors, for the root of an image.
    ancestors: Declared,
}
type Declared = Vec<(usize, Option<Arc<str>>)>;

fn set(list: &mut Declared, index: usize, value: Option<Arc<str>>) {
    // Keep cascade order. A later shorthand must follow its longhands.
    list.retain(|(old, _)| *old != index);
    list.push((index, value));
}
fn read(list: &Declared) -> impl Iterator<Item = (&'static str, Option<&str>)> {
    list.iter().map(|(index, value)| (presentation::name(*index), value.as_deref()))
}

impl PaintValues {
    pub(crate) fn new(color: u32) -> Self {
        Self {
            color: Some(color),
            fill: Paint::Solid(0xff000000),
            stroke: Paint::None,
            specified: [false; 3],
            declared: Vec::new(),
            ancestors: Vec::new(),
        }
    }
    pub(crate) fn unavailable() -> Self {
        Self {
            color: None,
            fill: Paint::Unavailable,
            stroke: Paint::Unavailable,
            specified: [false; 3],
            declared: Vec::new(),
            ancestors: Vec::new(),
        }
    }
    /// Start an element's own cascade from its parent's values.
    pub(crate) fn inherit(&self) -> Self {
        let mut ancestors = self.ancestors.clone();
        for (index, value) in &self.declared {
            let key = presentation::name(*index);
            let keeps = value.as_deref().is_some_and(|value| {
                ["inherit", "unset", "revert"].iter().any(|word| value.eq_ignore_ascii_case(word))
            });
            if presentation::inherited(key) && !keeps {
                set(&mut ancestors, *index, value.clone());
            }
        }
        Self { color: self.color, fill: self.fill.clone(), stroke: self.stroke.clone(), specified: [false; 3], declared: Vec::new(), ancestors }
    }
    /// Whether page rules can supply this property. HTML elements only pass
    /// on the inherited ones.
    pub(crate) fn presentation(name: &str, svg: bool) -> bool {
        presentation::index(name).is_some() && (svg || presentation::inherited(name) && !presentation::page_text(name))
    }
    pub(super) fn declared(&self) -> impl Iterator<Item = (&'static str, Option<&str>)> {
        read(&self.declared)
    }
    pub(super) fn inherited(&self) -> impl Iterator<Item = (&'static str, Option<&str>)> {
        read(&self.ancestors)
    }
    pub(super) fn inherits(&self) -> bool {
        !self.ancestors.is_empty()
    }
    pub(crate) fn has_declared(&self) -> bool {
        !self.declared.is_empty() || self.inherits()
    }
    /// Storage behind the presentation lists.
    pub(crate) fn declared_bytes(&self) -> usize {
        let entry = std::mem::size_of::<(usize, Option<Arc<str>>)>();
        [&self.declared, &self.ancestors].into_iter().map(|list| {
            list.capacity() * entry + list.iter().map(|(_, value)| value.as_ref().map_or(0, |value| value.len() + 3 * std::mem::size_of::<usize>())).sum::<usize>()
        }).sum()
    }
    /// Local targets named by the presentation values, own or inherited.
    pub(super) fn targets(&self) -> impl Iterator<Item = &str> {
        self.declared().chain(self.inherited()).filter_map(|(_, value)| value).flat_map(crate::svg_reference::local_urls)
    }
    fn mark(&mut self, key: &str, own: bool) {
        if let Some(index) = ["color", "fill", "stroke"].iter().position(|name| *name == key) {
            self.specified[index] = own;
        }
    }
    pub(crate) fn property(name: &str) -> bool {
        matches!(name, "color" | "fill" | "stroke")
    }
    pub(crate) fn unresolved(&mut self, parent: &Self, key: &str) {
        if let Some(index) = presentation::index(key) {
            set(&mut self.declared, index, None);
            return;
        }
        self.mark(key, key != "color");
        match key {
            // Match the document's inherited text-color fallback. Do not
            // revive a lower-priority declaration or expand an unbounded var.
            "color" => self.color = parent.color,
            "fill" => self.fill = Paint::Unavailable,
            "stroke" => self.stroke = Paint::Unavailable,
            _ => {}
        }
    }
    /// Apply one declaration. False reports an invalid value, which leaves
    /// the previous winner in place.
    pub(crate) fn apply(&mut self, parent: &Self, key: &str, text: &str, initial_color: u32) -> bool {
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        if let Some(index) = presentation::index(key) {
            let text = if lower.contains("url(") || key.starts_with("font") || key == "d" { text } else { lower.as_str() };
            let valid = match presentation::validity(key, text) {
                presentation::Validity::Valid => true,
                presentation::Validity::Invalid => false,
                // An effect this renderer lacks leaves the content painted.
                presentation::Validity::Unsupported => return true,
            };
            if valid {
                set(&mut self.declared, index, Some(text.into()));
            }
            return valid;
        }
        if matches!(lower.as_str(), "inherit" | "unset" | "revert") {
            match key {
                "color" => self.color = parent.color,
                "fill" => self.fill = parent.fill.clone(),
                "stroke" => self.stroke = parent.stroke.clone(),
                _ => {}
            }
            self.mark(key, false);
            return true;
        }
        if lower == "initial" {
            let initial = Self::new(initial_color);
            match key {
                "color" => self.color = initial.color,
                "fill" => self.fill = initial.fill,
                "stroke" => self.stroke = initial.stroke,
                _ => {}
            }
            self.mark(key, true);
            return true;
        }
        if key == "color" {
            if lower == "currentcolor" {
                self.color = parent.color;
                self.mark(key, false);
                return true;
            }
            self.color = match presentation::color(text) {
                Ok(None) => return false,
                Ok(color) => color,
                Err(_) => None,
            };
            self.mark(key, true);
            return true;
        }
        let value = match presentation::paint(text) {
            Ok(None) => return false,
            Ok(Some(value)) => value,
            Err(_) => Paint::Unavailable,
        };
        match key {
            "fill" => self.fill = value,
            "stroke" => self.stroke = value,
            _ => {}
        }
        self.mark(key, true);
        true
    }
}
