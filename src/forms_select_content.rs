//! What a change of the tree means for lists, their options and text areas.
//! A list is worked out again from its new content. An option keeps its own
//! selectedness, also while it is in no list.
//! https://html.spec.whatwg.org/multipage/form-elements.html#the-option-element
use super::*;
use crate::dom_string::DomString;
use std::collections::HashSet;

/// A change of the tree, described before it is made.
#[derive(Default, Clone, Copy)]
pub(crate) struct ContentChange<'a> {
    /// The nodes that leave, then those that come in, each in tree order.
    pub(crate) nodes: &'a [usize],
    pub(crate) leaving: usize,
    /// The parent whose children change, and the one that loses the new ones.
    pub(crate) parent: Option<usize>,
    pub(crate) source: Option<usize>,
    /// New nodes that do not belong to the document yet.
    pub(crate) staged: Option<&'a Document>,
    /// A text that comes in, and the text node whose data it replaces.
    pub(crate) text: Option<&'a DomString>,
    pub(crate) edited: Option<usize>,
    /// The nodes move in one step and are never outside of the document.
    pub(crate) at_once: bool,
}

impl ContentChange<'_> {
    pub(crate) fn ends(&self) -> impl Iterator<Item = usize> {
        [self.parent, self.source.filter(|source| Some(*source) != self.parent)].into_iter().flatten()
    }
}

/// A list before the change.
struct ListContent {
    node: usize,
    /// Each option with its dirtiness and whether it is disabled.
    options: Vec<(usize, bool, bool)>,
    selected: Option<usize>,
    /// The options that move, each with the top of the part that it moves with.
    gone: Vec<(usize, usize)>,
}

pub(crate) struct ContentPlan {
    lists: Vec<ListContent>,
    areas: Vec<usize>,
    /// The selectedness and the dirtiness of the options that move.
    moved: BTreeMap<usize, (bool, bool)>,
    parent: Option<usize>,
}

/// What new nodes can add to a list.
#[derive(Default)]
struct Load { options: usize, groups: usize, bytes: usize, longest: usize, text: TextSize, plain: TextSize, unpaired: bool }

#[derive(Default, Clone, Copy)]
struct TextSize { units: usize, bytes: usize }

fn html(doc: &Document, node: usize, name: &str) -> bool {
    doc.nodes.get(node).is_some_and(|entry| entry.namespace == crate::html::Namespace::Html) && tag(doc, node) == name
}

/// The list that an option belongs to.
/// https://html.spec.whatwg.org/multipage/form-elements.html#option-element-nearest-ancestor-select
pub(crate) fn option_list(doc: &Document, option: usize) -> Option<usize> {
    let mut group = false;
    for node in doc.nodes.ancestors(option).skip(1) {
        if doc.nodes[node].namespace != crate::html::Namespace::Html { continue; }
        match tag(doc, node) {
            "select" => return Some(node),
            "datalist" | "hr" | "option" => return None,
            "optgroup" if group => return None,
            "optgroup" => group = true,
            _ => {}
        }
    }
    None
}

fn around(doc: &Document, node: usize, name: &str) -> Option<usize> {
    doc.nodes.ancestors(node).find(|&at| html(doc, at, name))
}

/// The part of a change that this node moves with.
fn moved_root(doc: &Document, node: usize, change: &ContentChange) -> usize {
    doc.nodes.ancestors(node).find(|&at| doc.nodes.parent(at).is_none_or(|parent| change.ends().any(|end| end == parent))).unwrap_or(node)
}

fn load(doc: &Document, nodes: impl Iterator<Item = usize>) -> Result<Load, String> {
    let mut load = Load::default();
    for node in nodes {
        match &doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                load.add_text(text);
            }
            NodeKind::Element { .. } if html(doc, node, "option") => {
                let (value, label, limited) = option_entry(doc, node);
                if limited { return Err("An option is limited to a value of 4096 UTF-16 units; no tree was changed.".into()); }
                load.options += 1;
                load.bytes += value.len() + label.len();
                load.longest = load.longest.max(value.len());
            }
            NodeKind::Element { .. } if html(doc, node, "optgroup") => {
                load.groups += 1;
                load.bytes += group_label(doc, node).len();
            }
            _ => {}
        }
    }
    Ok(load)
}

impl Load {
    fn add_text(&mut self, text: &DomString) {
        self.text.units += text.utf16_len();
        self.text.bytes += text.len();
        self.unpaired |= text.raw_units().is_some();
        let plain = plain_size(text);
        self.plain.units += plain.units;
        self.plain.bytes += plain.bytes;
    }
}

/// The size of a text in an option, where white space counts once at most.
fn plain_size(text: &str) -> TextSize {
    text.split(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}')).filter(|word| !word.is_empty())
        .fold(TextSize::default(), |size, word| {
            let gap = usize::from(size.units != 0);
            TextSize { units: size.units + gap + word.encode_utf16().count(), bytes: size.bytes + gap + word.len() }
        })
}

impl Forms {
    pub(crate) fn note_choice(&mut self, list: usize, at_once: bool) { *self.choices.entry(list).or_default() |= at_once; }

    pub(crate) fn choices_noted(&self) -> bool { !self.choices.is_empty() }

    pub(crate) fn take_choices(&mut self, all: bool) -> Vec<usize> { self.choices.extract_if(.., |_, at_once| all || *at_once).map(|(list, _)| list).collect() }

    /// Whether this change concerns a list or a text area.
    pub(crate) fn concerns_content(&self, doc: &Document, change: &ContentChange) -> bool {
        !self.controls.is_empty() && change.ends().any(|end| html(doc, end, "textarea") || around(doc, end, "select").is_some())
    }

    /// The storage of the lists and text areas around a change.
    pub(crate) fn content_bytes(&self, doc: &Document, change: &ContentChange) -> usize {
        change.ends().filter_map(|end| self.controls.get(&around(doc, end, "select").unwrap_or(end))).map(|control| {
            let options = control.select.as_ref().map_or(0, |list| list.options.iter()
                .map(|option| std::mem::size_of::<SelectOption>() + option.value.len() + option.label.len()).sum());
            std::mem::size_of::<Control>() + control.initial.len() + options
        }).sum()
    }

    /// The selectedness and the dirtiness of an option, wherever it is.
    pub(crate) fn option_state(&self, doc: &Document, option: usize) -> (bool, bool) {
        if let Some(list) = option_list(doc, option).and_then(|list| self.controls.get(&list)).and_then(|control| control.select.as_ref()) {
            if let Some(at) = list.options.iter().position(|entry| entry.node == option) {
                return (list.selected == Some(at), list.options[at].dirty_selected);
            }
        }
        self.loose_options.get(&option).copied().unwrap_or_else(|| (doc.attr(option, "selected").is_some(), false))
    }

    /// Whether the option is one of those that a list offers.
    pub(crate) fn offered_option(&self, doc: &Document, option: usize) -> bool {
        option_list(doc, option).and_then(|list| self.controls.get(&list)).and_then(|control| control.select.as_ref())
            .is_some_and(|list| list.options.iter().any(|entry| entry.node == option))
    }

    /// Script chooses an option that no list offers.
    pub(crate) fn choose_loose_option(&mut self, option: usize, selected: bool) { self.loose_options.insert(option, (selected, true)); }

    /// The `selected` attribute decides again, unless script has chosen.
    pub(crate) fn settle_loose_option(&mut self, option: usize) {
        if self.loose_options.get(&option).is_some_and(|state| !state.1) { self.loose_options.remove(&option); }
    }

    /// Runs before the change. Every limit is checked here.
    pub(crate) fn prepare_content(&self, doc: &Document, change: &ContentChange) -> Result<ContentPlan, String> {
        let mut plan = ContentPlan { lists: Vec::new(), areas: Vec::new(), moved: BTreeMap::new(), parent: change.parent };
        let mut places: HashMap<usize, (usize, usize)> = HashMap::new();
        for end in change.ends() {
            if html(doc, end, "textarea") && self.controls.get(&end).is_some_and(|control| control.kind == Kind::TextArea) { plan.areas.push(end); }
            let Some(node) = around(doc, end, "select").filter(|node| plan.lists.iter().all(|list| list.node != *node)) else { continue };
            let state = self.controls.get(&node).and_then(|control| control.select.as_ref());
            let options: Vec<_> = state.map_or_else(Vec::new, |state| state.options.iter().map(|option| (option.node, option.dirty_selected, option.disabled)).collect());
            for (at, option) in options.iter().enumerate() { places.insert(option.0, (plan.lists.len(), at)); }
            plan.lists.push(ListContent { node, options, selected: state.and_then(|state| state.selected), gone: Vec::new() });
        }
        let within = change.at_once && plan.lists.len() == 1 && change.ends().all(|end| around(doc, end, "select").is_some());
        let mut freed = 0;
        for &node in change.nodes.iter().filter(|&&node| html(doc, node, "option")) {
            let root = moved_root(doc, node, change);
            // An option that moves together with its list stays as it is.
            if around(doc, node, "select").is_some_and(|list| doc.nodes.ancestors(list).any(|at| at == root)) { continue; }
            let state = match places.get(&node) {
                Some(&(list, at)) => {
                    let content = &mut plan.lists[list];
                    // Within its list, an option that moves in one step does not leave.
                    if !within { content.gone.push((root, at)); }
                    let entry = &self.controls[&content.node].select.as_ref().expect("list with options").options[at];
                    freed += entry.value.len() + entry.label.len();
                    (content.selected == Some(at), content.options[at].1)
                }
                None => self.option_state(doc, node),
            };
            plan.moved.insert(node, state);
        }
        self.check_content(doc, change, &plan, freed)?;
        Ok(plan)
    }

    fn check_content(&self, doc: &Document, change: &ContentChange, plan: &ContentPlan, freed: usize) -> Result<(), String> {
        let Some(parent) = change.parent else { return Ok(()) };
        let area = plan.areas.contains(&parent);
        let list = around(doc, parent, "select").filter(|&list| kind(doc, list) == Some(Kind::Select));
        if !area && list.is_none() { return Ok(()); }
        let mut new = match change.staged {
            Some(staged) => load(staged, 1..staged.nodes.len())?,
            None => load(doc, change.nodes[change.leaving..].iter().copied())?,
        };
        if let Some(text) = change.text {
            new.add_text(text);
        }
        let leaving = &change.nodes[..change.leaving];
        let stays = |node: usize| Some(node) != change.edited && !leaving.contains(&node);
        let holder = if area { Some(parent) } else { around(doc, parent, "option") };
        let limits = limits();
        let mut growth = Growth { freed, ..Growth::default() };
        // The value of the selected option is held twice.
        let mut bytes = new.bytes + new.longest;
        if area && new.unpaired { return Err("Native textarea defaults cannot represent unpaired UTF-16 units; no content was changed.".into()); }
        let size = if area { new.text } else { new.plain };
        if let Some(holder) = holder.filter(|_| size.units != 0) {
            // Only a text that is the value has a limit.
            let is_value = area || doc.attr(holder, "value").is_none();
            let mut units = size.units;
            let mut stack = if is_value { vec![holder] } else { Vec::new() };
            while let Some(node) = stack.pop() {
                if let NodeKind::Text(text) | NodeKind::Cdata(text) = &doc.nodes[node].kind { units += if area { text.utf16_len() } else { plain_size(text).units }; }
                if units > MAX_VALUE_UNITS { break; }
                stack.extend(doc.nodes[node].children.iter().copied().filter(|&child| stays(child)));
            }
            if is_value && units > MAX_VALUE_UNITS {
                return Err(format!("The text of {} is limited to 4096 UTF-16 units; no content was changed.", if area { "a textarea" } else { "an option" }));
            }
            // An option can have its text as the value and as the label.
            if is_value { bytes += size.bytes; }
            if !area {
                bytes += size.bytes.min(4 * 256);
                if is_value && self.option_state(doc, holder).0 { bytes += size.bytes; }
            }
        }
        if let Some(at) = plan.lists.iter().find(|content| Some(content.node) == list) {
            let count = at.options.len() - at.gone.len() + new.options;
            if new.options != 0 && count > limits.list_options { return Err(format!("A list is limited to {} options; no tree was changed.", limits.list_options)); }
            let rows = self.controls.get(&at.node).and_then(|control| control.select.as_ref()).map_or(0, |state| state.rows.len());
            let groups = change.nodes.iter().filter(|&&node| html(doc, node, "optgroup") && around(doc, node, "select") == list).count();
            if new.options + new.groups != 0 && (rows + new.options + new.groups).saturating_sub(at.gone.len() + groups) > limits.list_rows {
                return Err(format!("A list is limited to {} options and groups; no tree was changed.", limits.list_rows));
            }
            growth.options = new.options;
            growth.freed_options = plan.lists.iter().map(|list| list.gone.len()).sum();
        }
        growth.bytes = bytes;
        if bytes != 0 || growth.options != 0 { self.admit(growth, "no content was changed")?; }
        Ok(())
    }

    /// Runs after the change. Returns whether every list kept its limits.
    pub(crate) fn commit_content(&mut self, doc: &Document, plan: ContentPlan) -> bool {
        let ContentPlan { mut lists, areas, mut moved, parent } = plan;
        let before: Vec<_> = lists.iter().map(|list| list.selected.map(|at| list.options[at].0)).collect();
        for list in &mut lists { list.remove_gone(&mut moved); }
        let mut offered = HashSet::new();
        let mut complete = true;
        for (list, before) in lists.iter().zip(before) {
            if self.controls.get(&list.node).is_none() || kind(doc, list.node) != Some(Kind::Select) { continue; }
            let (mut state, limited, _) = select_state(doc, list.node);
            if limited {
                complete = false;
                self.limited = true;
                let control = self.controls.get_mut(&list.node).expect("list control");
                control.set_selection(None);
                control.select = None;
                control.kind = Kind::Unsupported;
                control.caption = "select exceeds limits".into();
                continue;
            }
            let kept: HashMap<usize, bool> = list.options.iter().enumerate()
                .filter(|(at, _)| !list.gone.iter().any(|(_, gone)| gone == at)).map(|(_, option)| (option.0, option.1)).collect();
            let mut selected = list.selected.and_then(|at| state.options.iter().position(|option| option.node == list.options[at].0));
            let mut first = state.options.iter().position(|option| !option.disabled && kept.contains_key(&option.node));
            let mut stayed = 0;
            let mut part = None;
            // The parts come in one after the other. An option that comes in
            // selected deselects the others, also one after it. A list without
            // a selected option takes the first that is not disabled.
            for (at, option) in state.options.iter_mut().enumerate() {
                offered.insert(option.node);
                if let Some(&dirty) = kept.get(&option.node) { option.dirty_selected = dirty; stayed += 1; continue; }
                let root = doc.nodes.ancestors(option.node).find(|&node| doc.nodes.parent(node).is_none_or(|up| Some(up) == parent));
                if part.is_some_and(|part| part != root) { selected = selected.or(first); }
                part = Some(root);
                let (chosen, dirty) = moved.get(&option.node).or_else(|| self.loose_options.get(&option.node)).copied().unwrap_or((option.default_selected, false));
                option.dirty_selected = dirty;
                if chosen { selected = Some(at); }
                if !option.disabled && first.is_none_or(|first| at < first) { first = Some(at); }
            }
            if part.is_some() || stayed != kept.len() { selected = selected.or(first); }
            let control = self.controls.get_mut(&list.node).expect("list control");
            control.kind = Kind::Select;
            let chosen = selected.map(|at| state.options[at].node);
            control.select = Some(state);
            control.set_selection(selected);
            let entered = chosen.is_some_and(|chosen| !kept.contains_key(&chosen));
            if entered && doc.nodes.connected(list.node) || !entered && chosen != before { self.note_choice(list.node, entered); }
        }
        for &option in &offered { self.loose_options.remove(&option); }
        for (option, (selected, dirty)) in moved {
            if offered.contains(&option) { continue; }
            if dirty || selected != doc.attr(option, "selected").is_some() { self.loose_options.insert(option, (selected, dirty)); }
            else { self.loose_options.remove(&option); }
        }
        for area in areas {
            let text = textarea_initial(doc, area).0;
            let Some(control) = self.controls.get_mut(&area) else { continue };
            if !control.dirty_value && !control.value.chars.iter().copied().eq(text.chars()) { set_form_value(&mut control.value, &text, Kind::TextArea); }
            control.initial = text;
        }
        complete
    }

    /// The options keep their selectedness when a list becomes a list box or a
    /// list again. Each step runs before and after the new control exists.
    pub(super) fn release_options(&mut self, doc: &Document, list: usize) {
        let Some(state) = self.controls.get(&list).and_then(|control| control.select.as_ref()) else { return };
        let states: Vec<_> = state.options.iter().enumerate().map(|(at, option)| (option.node, (state.selected == Some(at), option.dirty_selected))).collect();
        for (option, state) in states {
            if state.1 || state.0 != doc.attr(option, "selected").is_some() { self.loose_options.insert(option, state); }
        }
    }

    pub(super) fn collect_options(&mut self, list: usize) {
        let Forms { controls, loose_options, .. } = self;
        let Some(control) = controls.get_mut(&list) else { return };
        let Some(state) = control.select.as_mut() else { return };
        let mut selected = None;
        for (at, option) in state.options.iter_mut().enumerate() {
            let (chosen, dirty) = loose_options.remove(&option.node).unwrap_or((option.default_selected, false));
            option.dirty_selected = dirty;
            if chosen { selected = Some(at); }
        }
        let selected = selected.or_else(|| state.options.iter().position(|option| !option.disabled));
        control.set_selection(selected);
    }

    /// Whether the attributes of an input say all that a copy of it needs.
    pub(crate) fn copies_from_attributes(&self, node: usize) -> bool {
        self.controls.get(&node).is_none_or(|control| !control.dirty_value
            && matches!(control.kind, Kind::Hidden | Kind::Submit | Kind::Image | Kind::Reset | Kind::Button | Kind::Unsupported))
    }

    /// Checks the limits for new lists and inputs with this content.
    pub(crate) fn admit_lists(&self, doc: &Document, lists: usize, controls: usize, nodes: &[usize]) -> Result<(), String> {
        if self.controls.len().saturating_add(controls).saturating_add(lists) > limits().controls {
            return Err("Native form control limit reached before a list was created.".into());
        }
        let new = load(doc, nodes.iter().copied())?;
        let names: usize = nodes.iter().filter(|&&node| html(doc, node, "select") || html(doc, node, "input"))
            .flat_map(|&node| [doc.attr(node, "name"), doc.attr(node, "value")]).map(|text| text.map_or(0, str::len)).sum();
        self.admit(Growth { bytes: new.bytes.saturating_add(names), options: new.options, ..Growth::default() }, "no node was created")
    }

    /// Gives a new list or input outside of a page its control.
    pub(crate) fn add_list(&mut self, doc: &Document, node: usize) {
        if self.controls.contains_key(&node) { return; }
        let Some(kind) = kind(doc, node) else { return };
        let owner = doc.nodes.ancestors(node).skip(1).find(|&at| html(doc, at, "form"));
        self.add_control(doc, node, kind, owner, doc.nodes.parents(), &mut (0, 0));
        let root = doc.nodes.ancestors(node).last().unwrap_or(node);
        if let Some(control) = self.controls.get_mut(&node) { control.group_root = root; }
    }
}

impl ListContent {
    /// The parts leave one after the other. When the selected option leaves,
    /// the first one that is left and not disabled is selected.
    fn remove_gone(&mut self, moved: &mut BTreeMap<usize, (bool, bool)>) {
        let mut left = vec![true; self.options.len()];
        let mut first = 0;
        let mut at = 0;
        while at < self.gone.len() {
            let root = self.gone[at].0;
            let start = at;
            while at < self.gone.len() && self.gone[at].0 == root { left[self.gone[at].1] = false; at += 1; }
            for &(_, option) in &self.gone[start..at] {
                moved.insert(self.options[option].0, (self.selected == Some(option), self.options[option].1));
            }
            if self.selected.is_none_or(|selected| !left[selected]) {
                while first < left.len() && (!left[first] || self.options[first].2) { first += 1; }
                self.selected = (first < left.len()).then_some(first);
            }
        }
    }
}
