//! Stage form ownership for supported select, input, button and textarea subtrees.
//! Moving a whole control preserves its existing editor and selectedness.
use super::*;

struct SelectView<'a> { document: &'a Document, fragment: Option<(&'a Document, usize)> }
impl SelectView<'_> {
    fn source(&self, node: usize) -> (&Document, usize) {
        match self.fragment { Some((fragment, base)) if node >= base => (fragment, node - base + 1), _ => (self.document, node) }
    }
    fn tag(&self, node: usize) -> &str { let (doc, node) = self.source(node); tag(doc, node) }
    fn attr(&self, node: usize, name: &str) -> Option<&str> { let (doc, node) = self.source(node); doc.attr(node, name) }
}
impl Bridge<'_> {
    pub(super) fn owned_native_textarea(&self, node: usize) -> bool {
        tag(self.doc, node) == "textarea" && self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && self.forms.controls.get(&node).is_some_and(|control| control.kind == Kind::TextArea)
    }
    pub(super) fn owned_native_checkbox(&self,node:usize)->bool {
        forms::fragment_checkbox_input(self.doc, node)
            && self.forms.controls.get(&node).is_some_and(|control|control.kind==Kind::Checkbox)
    }
    pub(super) fn owned_native_radio(&self,node:usize)->bool {
        forms::native_radio_input(self.doc,node)
            && self.forms.controls.get(&node).is_some_and(|control|control.kind==Kind::Radio)
    }
    pub(super) fn owned_fragment_text_input(&self, node: usize) -> bool {
        forms::fragment_text_input(self.doc, node)
            && self.forms.controls.get(&node).is_some_and(|control| control.kind == Kind::Text)
    }
    pub(super) fn prepare_select_form_change(&mut self, fragment: Option<(&Document, usize)>,
        overrides: &[(usize, Option<usize>)]) -> Result<forms::SelectFormPlan, String> {
        // An empty, non-control subtree cannot contain an existing control or
        // a newly inserted input/button. Its parent change needs no form plan.
        if fragment.is_none() {
            self.state.work(overrides.len())?;
            if overrides.iter().all(|&(node, _)| self.doc.nodes.get(node).is_some_and(|n| n.children.is_empty())
                && tag(self.doc, node) != "legend" && !self.forms.controls.contains_key(&node) && !self.fresh_text_input(node) && !self.detached_file_input(node) && !self.fresh_button(node)) {
                return Ok(forms::SelectFormPlan::default());
            }
        }
        // Only controls in the subtrees that get a new parent can change their
        // form owner. The plan expects them in ascending order.
        let mut moved = Vec::new();
        let mut stack: Vec<_> = overrides.iter().map(|&(root, _)| (root, 1usize)).collect();
        // The next legend becomes the first of its fieldset when one leaves.
        for &(root, _) in overrides {
            if tag(self.doc, root) != "legend" { continue; }
            let Some(parent) = self.doc.nodes.parent(root) else { continue };
            self.state.work(self.doc.nodes[parent].children.len())?;
            stack.extend(self.doc.nodes[parent].children.iter().filter(|&&child| child != root && tag(self.doc, child) == "legend").map(|&child| (child, 1)));
        }
        while let Some((node, level)) = stack.pop() {
            let Some(record) = self.doc.nodes.get(node) else { continue };
            self.state.work(1)?;
            let created = self.fresh_text_input(node) || self.detached_file_input(node) || self.fresh_button(node);
            if created || self.forms.controls.contains_key(&node) { moved.push(node); }
            // The same bound as every other walk between a control and its form.
            if level < 128 { stack.extend(record.children.iter().map(|&child| (child, level + 1))); }
        }
        moved.sort_unstable();
        moved.dedup();
        let (mut created_inputs, mut created_buttons, mut affected) = (Vec::new(), Vec::new(), Vec::new());
        // Every kind of control loses its form when it leaves the tree.
        let mut leaving = HashSet::new();
        for &node in &moved {
            let mut top = node;
            for _ in 0..128 {
                self.state.work(overrides.len().saturating_add(1))?;
                let parent = match overrides.iter().rev().find(|&&(root, _)| root == top) {
                    Some(&(_, parent)) => parent,
                    None => self.doc.nodes.parent(top),
                };
                match parent { Some(parent) if parent < self.doc.nodes.len() => top = parent, _ => break }
            }
            if overrides.iter().rev().find(|&&(root, _)| root == top).is_some_and(|&(_, parent)| parent.is_none()) {
                leaving.try_reserve(1).map_err(|_| "Leaving control reservation failed.")?;
                leaving.insert(node);
            }
        }
        for node in moved {
            let button = self.fresh_button(node);
            if button || self.fresh_text_input(node) || self.detached_file_input(node) {
                if created_inputs.len().saturating_add(created_buttons.len()) >= forms::limits::limits().controls { return Err("Native form control limit reached before created control insertion.".into()); }
                if button { created_buttons.push(node); } else { created_inputs.push(node); }
            }
            if self.forms.controls.contains_key(&node) { affected.push(node); }
        }
        let new_control = fragment.is_some_and(|(doc, _)| (1..doc.nodes.len()).any(|node|
            matches!(tag(doc, node), "select" | "textarea" | "button") || forms::fragment_text_input(doc, node) || forms::fragment_checkbox_input(doc, node)));
        if affected.is_empty() && !new_control && created_inputs.is_empty() && created_buttons.is_empty() {
            return Ok(forms::SelectFormPlan::default());
        }
        let extra = fragment.map_or(0, |(doc, _)| doc.nodes.len().saturating_sub(1));
        if fragment.is_some_and(|(_, base)| base != self.doc.nodes.len()) { return Err("Select fragment identity base changed.".into()); }
        self.state.work(extra.saturating_add(affected.len()))?;
        if !created_inputs.is_empty() {
            self.state.work(self.forms.default_scan_work())?;
            let mut copy = 0usize;
            for &node in &created_inputs {
                let name = self.doc.attr(node,"name").map_or(0,str::len);
                let initial = if self.detached_file_input(node) {
                    // The unsupported-control caption contains the type, not the default value.
                    "file unavailable".len()
                } else { self.doc.attr(node,"value").map_or(0,str::len) };
                self.state.work(name.saturating_add(initial))?;
                copy = copy.saturating_add(name).saturating_add(initial.saturating_mul(6));
            }
            self.state.copies(copy)?;
        }
        if affected.iter().any(|node| self.forms.controls[node].kind == Kind::TextArea)
            || fragment.is_some_and(|(doc, _)| (1..doc.nodes.len()).any(|node| tag(doc, node) == "textarea")) {
            self.state.work(self.forms.default_scan_work())?;
        }
        if let Some((doc,_))=fragment{
            for local in 1..doc.nodes.len(){if tag(doc,local)=="button"{
                self.state.work(self.forms.default_scan_work().saturating_add(doc.nodes.len()))?;
                let (work,copies)=forms::button_caption_work(doc,local)?;self.state.work(work)?;
                let text=doc.attr(local,"name").map_or(0,str::len).saturating_add(doc.attr(local,"value").map_or(0,str::len).saturating_mul(6));self.state.copies(copies.saturating_add(text))?;
            }}
        }
        let mut plan = self.forms.prepare_selects(fragment)?;
        if !created_inputs.is_empty() { self.forms.add_created_inputs(self.doc,&created_inputs,&mut plan)?; }
        if !created_buttons.is_empty() {
            self.state.work(self.forms.default_scan_work())?;
            for &node in &created_buttons {
                self.state.work(self.doc.nodes.len())?;
                let (work,copy) = forms::button_caption_work(self.doc,node)?;
                self.state.work(work)?;self.state.copies(copy)?;
            }
            self.forms.add_created_buttons(self.doc,&created_buttons,&mut plan)?;
        }
        // Parents as they will be once the change is made.
        let mut fragment_parents = vec![None; extra];
        if let Some((doc, base)) = fragment {
            for local in 1..doc.nodes.len() {
                for &child in &doc.nodes[local].children { fragment_parents[child - 1] = Some(base + local - 1); }
            }
        }
        let count = self.doc.nodes.len() + extra;
        if overrides.iter().any(|&(node, parent)| node >= count || parent.is_some_and(|parent| parent >= count)) {
            return Err("Select parent projection is invalid.".into());
        }
        let first_new = self.doc.nodes.len();
        let store = &self.doc.nodes;
        let parent_of = |node: usize| match overrides.iter().rev().find(|&&(moved, _)| moved == node) {
            Some(&(_, parent)) => parent,
            None if node >= first_new => fragment_parents[node - first_new],
            None => store.parent(node),
        };
        let mut selects = Vec::new();
        let count_of_selects = affected.len().saturating_add(plan.additions.len());
        selects.try_reserve(count_of_selects).map_err(|_| "Select owner plan reservation failed.")?;
        plan.metadata.try_reserve(count_of_selects).map_err(|_| "Select owner plan reservation failed.")?;
        selects.extend(affected);
        selects.extend(plan.additions.keys().copied());
        let view = SelectView { document: self.doc, fragment };
        for node in selects {
            let kind = self.forms.controls.get(&node).or_else(|| plan.additions.get(&node)).map(|control| control.kind);
            let button = view.tag(node) == "button" && matches!(kind,Some(Kind::Button|Kind::Submit|Kind::Reset));
            let checkbox = view.tag(node)=="input" && kind==Some(Kind::Checkbox);
            let radio = view.tag(node)=="input" && kind==Some(Kind::Radio);
            let file = kind == Some(Kind::Unsupported) && self.created_file_input(node);
            let textarea = kind == Some(Kind::TextArea);
            let input = matches!(kind, Some(Kind::Hidden | Kind::Text | Kind::TextArea)) || button || checkbox || radio || file;
            let mut ancestor = Some(node);
            let mut connected = false;
            let mut nearest_form = None;
            let mut disabled = view.attr(node, "disabled").is_some();
            let mut depth = 0;
            let mut root = node;
            while let Some(index) = ancestor {
                root = index;
                self.state.work(1)?;
                depth += 1;
                if depth > 128 || index >= count { return Err("Select projected ancestry limit reached.".into()); }
                if input && index != 0 {
                    let (doc, local) = view.source(index);
                    if doc.nodes[local].namespace != crate::html::Namespace::Html
                        && !(doc.nodes[local].namespace == crate::html::Namespace::None && matches!(doc.nodes[local].kind,NodeKind::DocumentFragment)) {
                        return Err(if kind == Some(Kind::Hidden) {
                            "Hidden input connection requires known HTML ancestry; no tree was changed."
                        } else {
                            "Native control connection requires known HTML ancestry; no tree was changed."
                        }.into());
                    }
                }
                let name = view.tag(index);
                if index != node && !leaving.contains(&node) && (matches!(name, "head" | "script" | "style" | "template" | "iframe" | "object" | "datalist")
                    || (button || textarea || file) && matches!(name,"select"|"option"|"optgroup")
                    || (textarea || file) && name=="button"
                    || name == "noscript" && self.doc.scripting_enabled) {
                    return Err("Native select connection in an inert context is not implemented.".into());
                }
                if name == "form" && nearest_form.is_none() { nearest_form = Some(index); }
                if name == "fieldset" && view.attr(index, "disabled").is_some() {
                    let legend = self.doc.nodes.get(index).and_then(|item| item.children.iter().copied().find(|&child| tag(self.doc, child) == "legend" && parent_of(child) == Some(index)));
                    let mut current = Some(node);
                    let mut inside_legend = false;
                    for _ in 0..128 {
                        if current == legend && legend.is_some() { inside_legend = true; break; }
                        if current == Some(index) || current.is_none() { break; }
                        self.state.work(1)?;
                        current = parent_of(current.unwrap());
                    }
                    disabled |= !inside_legend;
                }
                if index == 0 { connected = true; break; }
                ancestor = parent_of(index);
            }
            let owner = if let Some(id) = view.attr(node, "form") {
                if connected { self.state.document_id(self.doc, crate::dom_string::DomStringRef::Scalar(id))?.filter(|&owner| tag(self.doc, owner) == "form") } else { nearest_form }
            } else { nearest_form };
            plan.metadata.push((node, owner, disabled, root));
        }
        self.prepare_radio_move_groups(&mut plan)?;
        Ok(plan)
    }

    fn prepare_radio_move_groups(&mut self, plan: &mut forms::SelectFormPlan) -> Result<(),String> {
        // Moving a whole radio preserves checkedness; joining a new group can
        // uncheck its existing member. Resolve that privately, using projected
        // roots/owners for every affected peer, before either tree or state is
        // published. Native admission does not add radio HTML fragments here.
        let mut changing = 0usize;
        for &(node,owner,_,root) in &plan.metadata {
            self.state.work(1)?;
            if self.forms.controls.get(&node).is_some_and(|c|c.kind==Kind::Radio && c.checked
                && !c.name.is_empty() && (c.owner != owner || c.group_root != root)) {
                changing += 1;
            }
        }
        if changing==0 {return Ok(());}
        let mut projected = HashMap::new();
        projected.try_reserve(plan.metadata.len()).map_err(|_|"Radio projected group reservation failed.")?;
        let mut selected = HashMap::new();
        selected.try_reserve(changing).map_err(|_|"Radio selected group reservation failed.")?;
        plan.radio_checked.try_reserve(self.forms.controls.len()).map_err(|_|"Radio move checkedness reservation failed.")?;
        for &(node,owner,_,root) in &plan.metadata {
            self.state.work(1)?;
            projected.insert(node,(owner,root));
            if let Some(c)=self.forms.controls.get(&node).filter(|c|c.kind==Kind::Radio && c.checked
                && !c.name.is_empty() && (c.owner!=owner || c.group_root!=root)) {
                // The borrowed name is hashed, never copied or author-coerced.
                self.state.work(c.name.len())?;
                selected.insert((root,owner,c.name.as_str()),node);
            }
        }
        for (&node,c) in &self.forms.controls {
            self.state.work(1)?;
            if c.kind==Kind::Radio && !c.name.is_empty() {
                let (owner,root)=projected.get(&node).copied().unwrap_or((c.owner,c.group_root));
                self.state.work(c.name.len())?;
                if let Some(&winner)=selected.get(&(root,owner,c.name.as_str())) {
                    let checked=node==winner;
                    if checked!=c.checked {plan.radio_checked.push((node,checked));}
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_select_fragment_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "script_text_fragment_tests.rs"]
mod text_fragment_tests;

#[cfg(test)]
#[path="script_checkbox_move_tests.rs"]
mod checkbox_move_tests;

#[cfg(test)]
#[path="script_checkbox_fragment_tests.rs"]
mod checkbox_fragment_tests;

#[cfg(test)]
#[path = "script_select_first_option_tests.rs"]
mod first_option_tests;

#[cfg(test)]
#[path = "script_select_option_construction_tests.rs"]
mod option_construction_tests;

#[cfg(test)]
#[path = "script_select_option_move_tests.rs"]
mod option_move_tests;

#[cfg(test)]
#[path = "script_select_group_update_tests.rs"]
mod group_update_tests;

#[cfg(test)]
#[path = "script_select_group_structure_tests.rs"]
mod group_structure_tests;

#[cfg(test)]
#[path = "script_select_reclassification_tests.rs"]
mod reclassification_tests;

#[cfg(test)]
#[path = "script_select_transfer_admission_tests.rs"]
mod transfer_admission_tests;

#[cfg(test)]
#[path = "script_select_group_transfer_tests.rs"]
mod group_transfer_tests;
