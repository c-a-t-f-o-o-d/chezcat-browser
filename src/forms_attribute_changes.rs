//! A control keeps its state apart from the attributes of its element. These
//! steps bring the state in line after a script changed an attribute.
use super::*;

/// What `value` means for a type: HTML, "input type=... value mode".
#[derive(Clone, Copy, PartialEq)]
enum ValueMode { Value, Default, DefaultOn, Filename }

fn value_mode(kind: Option<&str>) -> ValueMode {
    let kind = kind.unwrap_or("");
    if kind.eq_ignore_ascii_case("file") { return ValueMode::Filename; }
    match input_kind(kind) {
        Kind::Checkbox | Kind::Radio => ValueMode::DefaultOn,
        Kind::Hidden | Kind::Submit | Kind::Image | Kind::Reset | Kind::Button => ValueMode::Default,
        _ => ValueMode::Value,
    }
}

impl Forms {
    /// The text that a change of the type moves into the `value` attribute.
    pub(crate) fn value_for_new_type(&self, doc: &Document, node: usize, new: Option<&str>) -> Option<String> {
        let control = self.controls.get(&node)?;
        let moves = value_mode(doc.attr(node, "type")) == ValueMode::Value
            && matches!(value_mode(new), ValueMode::Default | ValueMode::DefaultOn);
        (moves && !control.value.chars.is_empty()).then(|| control.value.text())
    }

    /// HTML, "when an input element's type attribute changes state". `before`
    /// is the type that the element had, and the attributes are the new ones.
    pub(crate) fn input_type_changed(&mut self, doc: &Document, node: usize, before: Option<&str>) {
        let Some(kind) = kind(doc, node) else { return };
        let mut totals = (0, 0);
        let Some(old) = self.controls.remove(&node) else {
            // An input that is not in the page yet can have no state so far.
            let owner = doc.nodes.ancestors(node).skip(1).find(|&at| kind_of_form(doc, at));
            self.add_control(doc, node, kind, owner, doc.nodes.parents(), &mut totals);
            let root = doc.nodes.ancestors(node).last();
            if let (Some(control), Some(root)) = (self.controls.get_mut(&node), root) { control.group_root = root; }
            return;
        };
        self.add_control(doc, node, kind, old.owner, doc.nodes.parents(), &mut totals);
        let Some(control) = self.controls.get_mut(&node) else { return };
        control.group_root = old.group_root;
        (control.checked, control.initially_checked, control.dirty_checked, control.indeterminate) = (old.checked, old.initially_checked, old.dirty_checked, old.indeterminate);
        control.user.validity = old.user.validity;
        if value_mode(before) == ValueMode::Value && value_mode(doc.attr(node, "type")) == ValueMode::Value {
            (control.value, control.dirty_value, control.last_value_change_user) = (old.value, old.dirty_value, old.last_value_change_user);
            control.user.filled = old.user.filled;
            if control.kind == Kind::Text { control.text_state.sanitize(&mut control.value); }
        }
        if control.kind == Kind::Radio && control.checked { self.check_radio(node); }
    }

    /// Follow a change of an attribute that has no plan of its own for this
    /// kind of control. The state is the same as for a parsed element.
    pub(crate) fn attribute_changed(&mut self, doc: &Document, node: usize, name: &str) {
        let Some(control) = self.controls.get_mut(&node) else { return };
        match name {
            "name" => {
                let name = doc.attr(node, "name").unwrap_or("");
                if control.name == name { return; }
                control.name = name.chars().take(MAX_QUERY).collect();
                if control.kind == Kind::Radio && control.checked { self.check_radio(node); }
            }
            "value" | "alt" if tag(doc, node) == "input" => {
                let mode = value_mode(doc.attr(node, "type"));
                if name == "value" && (mode == ValueMode::Default || control.kind == Kind::Unsupported && mode == ValueMode::Value && !control.dirty_value) {
                    let mut units = 0;
                    let text: String = doc.attr(node, "value").unwrap_or("").chars()
                        .take_while(|ch| { units += ch.len_utf16(); units <= MAX_VALUE_UNITS }).collect();
                    set_form_value(&mut control.value, &text, control.kind);
                    control.initial = text;
                }
                if matches!(control.kind, Kind::Submit | Kind::Image | Kind::Reset | Kind::Button | Kind::Unsupported) {
                    control.caption = caption(doc, node, control.kind);
                }
            }
            "readonly" => control.readonly = doc.attr(node, "readonly").is_some(),
            "required" => control.required = doc.attr(node, "required").is_some(),
            "multiple" | "size" if tag(doc, node) == "select" => {
                let Some(kind) = kind(doc, node).filter(|&kind| kind != control.kind) else { return };
                self.release_options(doc, node);
                let Some(old) = self.controls.remove(&node) else { return };
                let mut totals = (0, 0);
                self.add_control(doc, node, kind, old.owner, doc.nodes.parents(), &mut totals);
                self.collect_options(node);
                if name == "multiple" { self.note_choice(node, true); }
                if let Some(control) = self.controls.get_mut(&node) { (control.group_root, control.user) = (old.group_root, old.user); }
            }
            _ => {}
        }
    }

    /// HTML, "reset the form owner", for controls whose `form` attribute or
    /// the element that it names has changed. `form` finds an element by id.
    pub(crate) fn reset_owners<E>(&mut self, doc: &Document, nodes: &[usize], mut form: impl FnMut(&crate::dom_string::DomString) -> Result<Option<usize>, E>) -> Result<(), E> {
        for &node in nodes {
            let owner = match doc.dom_attr(node, "form").filter(|_| doc.nodes.connected(node)) {
                Some(id) if id.is_empty() => None,
                Some(id) => form(id)?.filter(|&id| kind_of_form(doc, id)),
                None => doc.nodes.ancestors(node).skip(1).find(|&at| kind_of_form(doc, at)),
            };
            let Some(control) = self.controls.get_mut(&node) else { continue };
            if std::mem::replace(&mut control.owner, owner) != owner && control.kind == Kind::Radio && control.checked { self.check_radio(node); }
        }
        Ok(())
    }
}

fn kind_of_form(doc: &Document, node: usize) -> bool { doc.nodes[node].namespace == crate::html::Namespace::Html && tag(doc, node) == "form" }
