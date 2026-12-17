//! Canonical HTMLInputElement attributes over the existing finite native modes.
//! https://html.spec.whatwg.org/multipage/input.html#htmlinputelement
use super::*;

pub(super) fn accessor(operation: &str) -> Option<(&'static str, bool)> {
    match operation {
        "\0HTMLInputElement.get.value" => Some(("value", false)),
        "\0HTMLInputElement.set.value" => Some(("value", true)),
        "\0HTMLInputElement.get.selectionDirection" => Some(("selectionDirection", false)),
        "\0HTMLInputElement.set.selectionDirection" => Some(("selectionDirection", true)),
        "\0HTMLInputElement.get.selectionStart" => Some(("selectionStart", false)),
        "\0HTMLInputElement.set.selectionStart" => Some(("selectionStart", true)),
        "\0HTMLInputElement.get.selectionEnd" => Some(("selectionEnd", false)),
        "\0HTMLInputElement.set.selectionEnd" => Some(("selectionEnd", true)),
        "\0HTMLInputElement.get.checked" => Some(("checked", false)),
        "\0HTMLInputElement.set.checked" => Some(("checked", true)),
        "\0HTMLInputElement.get.defaultChecked" => Some(("defaultChecked", false)),
        "\0HTMLInputElement.set.defaultChecked" => Some(("defaultChecked", true)),
        "\0HTMLInputElement.get.indeterminate" => Some(("indeterminate", false)),
        "\0HTMLInputElement.set.indeterminate" => Some(("indeterminate", true)),
        _ => None,
    }
}

impl Bridge<'_> {
    pub(super) fn input_selection_read(&mut self, object: u32, property: &str) -> Result<Value, String> {
        self.validate_input_accessor(object).map_err(|(_, reason)| reason)?;
        let node = self.node(object)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        // The shared type mapping includes text/search/tel/password and URL.
        // Email and non-text states have no applicable selection endpoints.
        let kind = forms::input_kind(self.doc.attr(node, "type").unwrap_or(""));
        if kind != Kind::Text || self.doc.attr(node,"type").is_some_and(|v|v.eq_ignore_ascii_case("email")) {
            return Ok(Value::Null);
        }
        // Reading a newly selectable detached input must not create an editor.
        if self.fresh_text_input(node) { return Ok(Value::Number(0.0)); }
        let control = self.forms.controls.get(&node)
            .filter(|control|control.kind == Kind::Text)
            .ok_or("Input selection reads require an existing native text editor.")?;
        self.state.work(control.value.chars.len())?;
        script_text_content::deadline(self.state)?;
        let range = control.value.range();
        let boundary = if property == "selectionStart" { range.start } else { range.end };
        // Editor positions count Rust scalars. DOM selection offsets count
        // UTF-16 code units, including two units for each non-BMP scalar.
        let offset: usize = control.value.chars[..boundary].iter().map(|ch|ch.len_utf16()).sum();
        Ok(Value::Number(offset as f64))
    }

    pub(super) fn input_accessor_member(&self, object: u32, name: &str) -> bool {
        matches!(name, "value" | "checked" | "defaultChecked" | "indeterminate" | "selectionStart" | "selectionEnd" | "selectionDirection") && self.input_receiver(object)
    }

    pub(super) fn validate_input_accessor(
        &self,
        object: u32,
    ) -> Result<(), (&'static str, String)> {
        // Supported child blank documents have no native INPUT representation.
        // Never infer that brand from an author prototype or spelling alone.
        if !self.input_receiver(object) {
            return Err((
                "TypeError",
                "Input attributes require a genuine supported HTMLInputElement.".into(),
            ));
        }
        Ok(())
    }
}
