//! What selectors ask about controls that change without a change of the
//! markup: checked, undetermined, valid, filled in by the browser, and whether
//! a placeholder is shown.
//! https://html.spec.whatwg.org/multipage/semantics-other.html#pseudo-classes
use crate::forms::{self, Control, Forms, Kind};
use crate::html::{Document, Namespace, NodeKind};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State { Indeterminate, Unchecked, Placeholder, Selected, Valid, Invalid, UserValid, UserInvalid, Filled }

/// The controls of a page as selectors see them.
pub(crate) trait Controls {
    /// Whether a checkbox or a radio button is checked now.
    fn checked(&self, node: usize) -> Option<bool>;
    /// Whether an element has a state, or nothing where that is not known.
    fn state(&self, _node: usize, _state: State, _budget: &mut usize) -> Option<bool> { None }
    /// The print of the controls, if a selector has asked for a state.
    fn followed(&self) -> Option<u64> { None }
}

impl<F: Fn(usize) -> Option<bool>> Controls for F {
    fn checked(&self, node: usize) -> Option<bool> { self(node) }
    fn state(&self, node: usize, state: State, _budget: &mut usize) -> Option<bool> { if state == State::Selected { self(node) } else { None } }
}

/// The live state of all controls, for one pass over an unchanged page.
pub(crate) struct Live<'a, M> {
    doc: &'a Document,
    forms: &'a Forms,
    /// Finds the controls with a message of `setCustomValidity()`.
    find_messages: M,
    messages: OnceCell<HashSet<usize>>,
    asked: Cell<bool>,
    groups: OnceCell<HashMap<Group<'a>, Radios>>,
    options: OnceCell<HashMap<usize, bool>>,
    /// The controls that were asked: whether each is valid, or nothing for
    /// one that is not a candidate.
    valid: RefCell<HashMap<usize, Option<bool>>>,
    /// Forms and fieldsets with a control that is not valid.
    broken: OnceCell<HashSet<usize>>,
}

/// The radio buttons that exclude each other.
type Group<'a> = (Option<usize>, usize, &'a str);

#[derive(Default)]
struct Radios { checked: bool, required: bool }

/// For controls that no script has given a message.
pub(crate) fn no_messages() -> HashSet<usize> { HashSet::new() }

impl<'a, M: Fn() -> HashSet<usize>> Live<'a, M> {
    pub(crate) fn new(doc: &'a Document, forms: &'a Forms, find_messages: M) -> Self {
        Self { doc, forms, find_messages, messages: OnceCell::new(), asked: Cell::new(false), groups: OnceCell::new(), options: OnceCell::new(),
            valid: RefCell::default(), broken: OnceCell::new() }
    }

    fn messages(&self) -> &HashSet<usize> { self.messages.get_or_init(&self.find_messages) }

    /// Styles that are used again have asked before.
    pub(crate) fn asked_before(&self, before: Option<u64>) { if before.is_some() { self.asked.set(true); } }

    fn is(&self, node: usize, name: &str) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry| entry.namespace == Namespace::Html
            && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == name))
    }

    /// The group of a radio button. One without a name stands alone.
    fn group(&self, control: &Control, budget: &mut usize) -> Option<Radios> {
        if control.name.is_empty() { return Some(Radios { checked: control.checked, required: control.required }); }
        if self.groups.get().is_none() && !pay(budget, self.forms.controls.len()) { return None; }
        let groups = self.groups.get_or_init(|| {
            let mut groups: HashMap<Group<'a>, Radios> = HashMap::new();
            for control in self.forms.controls.values().filter(|control| control.kind == Kind::Radio && !control.name.is_empty()) {
                let group = groups.entry((control.owner, control.group_root, control.name.as_str())).or_default();
                group.checked |= control.checked;
                group.required |= control.required;
            }
            groups
        });
        let group = groups.get(&(control.owner, control.group_root, control.name.as_str()))?;
        Some(Radios { checked: group.checked, required: group.required })
    }

    /// Whether a placeholder with letters stands in an empty field.
    fn placeholder(&self, node: usize) -> bool {
        self.forms.controls.get(&node).is_some_and(|control| matches!(control.kind, Kind::Text | Kind::TextArea) && control.value.chars.is_empty())
            && self.doc.attr(node, "placeholder").is_some_and(|text| text.chars().any(|letter| !matches!(letter, '\n' | '\r')))
    }

    /// Whether a control is valid, or `Some(None)` where nobody checks it.
    /// https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#constraints
    fn valid(&self, node: usize, budget: &mut usize) -> Option<Option<bool>> {
        let Some(control) = self.forms.controls.get(&node) else { return Some(None) };
        if let Some(known) = self.valid.borrow().get(&node) { return Some(*known); }
        let message = self.messages().contains(&node);
        if !pay(budget, forms::validation_attribute_work(self.doc, node).ok()?.saturating_add(self.forms.length_validation_work(self.doc, node))) { return None; }
        let parents = self.doc.nodes.parents();
        let disabled = forms::disabled_with_work(self.doc, node, parents, &mut |cost| pay(budget, cost))?;
        let (mut around, mut datalist) = (parents.get(node).copied().flatten(), false);
        let select = around.is_some_and(|parent| self.is(parent, "select"));
        while let Some(at) = around {
            if !pay(budget, 1) { return None; }
            datalist |= self.is(at, "datalist");
            around = parents.get(at).copied().flatten();
        }
        let valid = if !forms::validation_candidate(self.doc, node, disabled, datalist, select) { None }
            else if message { Some(false) }
            // The value of these kinds is not known, so nothing is said about it.
            else if control.kind == Kind::Unsupported { None }
            else { Some(self.satisfied(node, control, budget)?) };
        self.valid.borrow_mut().insert(node, valid);
        Some(valid)
    }

    /// Goes through all controls once.
    fn find_broken(&self, budget: &mut usize) -> Option<HashSet<usize>> {
        let (mut broken, parents) = (HashSet::new(), self.doc.nodes.parents());
        for (&node, control) in &self.forms.controls {
            if self.valid(node, budget)? != Some(false) { continue; }
            broken.extend(control.owner);
            let mut around = parents.get(node).copied().flatten();
            while let Some(at) = around {
                if !pay(budget, 1) { return None; }
                if self.is(at, "fieldset") { broken.insert(at); }
                around = parents.get(at).copied().flatten();
            }
        }
        Some(broken)
    }

    fn satisfied(&self, node: usize, control: &Control, budget: &mut usize) -> Option<bool> {
        let missing = if control.kind == Kind::Radio {
            let group = self.group(control, budget)?;
            group.required && !group.checked
        } else {
            self.forms.constraint_value_missing(control)
        };
        let (long, short) = self.forms.length_validation_flags(self.doc, node);
        if missing || long || short { return Some(false); }
        // A pattern that takes too long says nothing about the value. A query
        // ends with its own allowance.
        let given = (*budget).min(crate::javascript::limits::BROWSER.regexp_work);
        let (mut work, mut copies) = (given, usize::MAX);
        let wrong = self.forms.type_mismatch(node, &mut work)
            .and_then(|wrong| Ok(wrong || self.forms.pattern_mismatch(self.doc, node, &mut work, &mut copies, usize::MAX)?));
        *budget -= given - work;
        if *budget == 0 { return None; }
        Some(!wrong.unwrap_or(false))
    }
}

impl<M: Fn() -> HashSet<usize>> Controls for Live<'_, M> {
    fn checked(&self, node: usize) -> Option<bool> {
        self.forms.controls.get(&node).filter(|control| matches!(control.kind, Kind::Checkbox | Kind::Radio)).map(|control| control.checked)
    }

    fn state(&self, node: usize, state: State, budget: &mut usize) -> Option<bool> {
        self.asked.set(true);
        let control = self.forms.controls.get(&node);
        Some(match state {
            State::Placeholder => self.placeholder(node),
            State::Selected => {
                let size = || self.forms.controls.values().map(|control| 1 + control.select.as_ref().map_or(0, |select| select.options.len())).sum();
                if self.options.get().is_none() && !pay(budget, size()) { return None; }
                *self.options.get_or_init(|| self.forms.controls.values().filter_map(|control| control.select.as_ref())
                    .flat_map(|select| select.options.iter().enumerate().map(|(at, option)| (option.node, select.selected == Some(at)))).collect()).get(&node)?
            }
            State::Indeterminate | State::Unchecked => {
                let control = control?;
                let undetermined = match control.kind {
                    Kind::Checkbox => control.indeterminate,
                    Kind::Radio => !self.group(control, budget)?.checked,
                    _ => return None,
                };
                if state == State::Indeterminate { undetermined } else { !undetermined && !control.checked }
            }
            State::Filled => control?.user.filled,
            // Only the user makes a control tell whether it is right.
            State::UserValid | State::UserInvalid if !control?.user.validity => false,
            State::UserValid | State::UserInvalid => {
                let Some(valid) = self.valid(node, budget) else { *budget = 0; return None };
                valid? == (state == State::UserValid)
            }
            State::Valid | State::Invalid => {
                let valid = if self.is(node, "form") || self.is(node, "fieldset") {
                    if self.broken.get().is_none() {
                        let Some(found) = self.find_broken(budget) else { *budget = 0; return None };
                        let _ = self.broken.set(found);
                    }
                    !self.broken.get()?.contains(&node)
                } else {
                    let Some(valid) = self.valid(node, budget) else { *budget = 0; return None };
                    valid?
                };
                valid == (state == State::Valid)
            }
        })
    }

    fn followed(&self) -> Option<u64> { self.asked.get().then(|| print(self.forms, self.messages())) }
}

/// The checked controls for a pass that runs beside the page. It cannot see
/// other states, so styles that ask for one belong to no state of the page.
pub(crate) struct Copied { pub(crate) checked: HashMap<usize, bool>, asked: Cell<bool> }

impl Copied {
    pub(crate) fn new(checked: HashMap<usize, bool>) -> Self { Self { checked, asked: Cell::new(false) } }
}

impl Controls for Copied {
    fn checked(&self, node: usize) -> Option<bool> { self.checked.get(&node).copied() }
    fn state(&self, _node: usize, _state: State, _budget: &mut usize) -> Option<bool> { self.asked.set(true); None }
    fn followed(&self) -> Option<u64> { self.asked.get().then_some(0) }
}

/// A number that changes with every state that `Live` tells and the markup
/// does not. The order of the controls does not count.
pub(crate) fn print(forms: &Forms, messages: &HashSet<usize>) -> u64 {
    let of = |parts: &dyn Fn(&mut std::hash::DefaultHasher)| { let mut hasher = std::hash::DefaultHasher::new(); parts(&mut hasher); hasher.finish() };
    let controls = forms.controls.iter().map(|(node, control)| of(&|hasher| {
        (node, control.checked, control.indeterminate, control.dirty_value, control.last_value_change_user, control.user).hash(hasher);
        control.select.as_ref().and_then(|select| select.selected).hash(hasher);
        control.value.chars.hash(hasher);
    }));
    controls.chain(messages.iter().map(|node| of(&|hasher| (node, "message").hash(hasher)))).fold(1, u64::wrapping_add).max(1)
}

fn pay(budget: &mut usize, cost: usize) -> bool {
    let enough = cost < *budget;
    *budget = if enough { *budget - cost } else { 0 };
    enough
}

#[cfg(test)]
#[path = "css_control_states_tests.rs"]
mod tests;
