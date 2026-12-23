//! Finite original paint values shared by document cascade and SVG renderer.
use super::*;
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaintValues {
    pub(super) color: Option<u32>,
    pub(super) fill: Paint,
    pub(super) stroke: Paint,
    /// Color, fill and stroke set by this element rather than inherited.
    pub(super) specified: [bool; 3],
}
impl PaintValues {
    pub(crate) fn new(color: u32) -> Self {
        Self {
            color: Some(color),
            fill: Paint::Solid(0xff000000),
            stroke: Paint::None,
            specified: [false; 3],
        }
    }
    pub(crate) fn unavailable() -> Self {
        Self {
            color: None,
            fill: Paint::Unavailable,
            stroke: Paint::Unavailable,
            specified: [false; 3],
        }
    }
    /// Start an element's own cascade from its parent's values.
    pub(crate) fn inherit(&self) -> Self {
        Self { specified: [false; 3], ..self.clone() }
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
    pub(crate) fn apply(&mut self, parent: &Self, key: &str, text: &str, initial_color: u32) {
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        self.mark(key, !matches!(lower.as_str(), "inherit" | "unset") && (key != "color" || lower != "currentcolor"));
        if matches!(lower.as_str(), "inherit" | "unset") {
            match key {
                "color" => self.color = parent.color,
                "fill" => self.fill = parent.fill.clone(),
                "stroke" => self.stroke = parent.stroke.clone(),
                _ => {}
            };
            return;
        }
        if lower == "initial" {
            let initial = Self::new(initial_color);
            match key {
                "color" => self.color = initial.color,
                "fill" => self.fill = initial.fill,
                "stroke" => self.stroke = initial.stroke,
                _ => {}
            };
            return;
        }
        if key == "color" {
            self.color = if lower == "currentcolor" {
                parent.color
            } else {
                color(text).ok()
            };
            return;
        }
        let value = if lower == "none" {
            Paint::None
        } else if lower == "currentcolor" {
            Paint::Current
        } else if lower.starts_with("url(") {
            paint(&format!("url{}", &text[3..])).unwrap_or(Paint::Unavailable)
        } else {
            paint(text).unwrap_or(Paint::Unavailable)
        };
        match key {
            "fill" => self.fill = value,
            "stroke" => self.stroke = value,
            _ => {}
        }
    }
}
