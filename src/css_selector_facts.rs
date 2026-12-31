//! Pseudo-classes that the document alone decides: links, languages,
//! directions, and what a control is and allows.
//! https://www.w3.org/TR/selectors-4/#location
//! https://html.spec.whatwg.org/multipage/semantics-other.html#pseudo-classes
use super::*;
use crate::html::Namespace;

#[derive(Debug, PartialEq)]
pub(super) enum Fact {
    /// `:link` and `:any-link`. Every link counts as one that has not been
    /// visited, so a page learns nothing about the history.
    Link,
    Visited,
    /// The ranges of `:lang()`.
    Language(Vec<String>),
    /// `rtl` is true. Other words are valid and match nothing.
    Direction(Option<bool>),
    Enabled,
    Required(bool),
    Writable(bool),
    Default,
    Open,
    /// `:active`: the user presses the element, something in it or its label.
    Active,
    FocusVisible,
    /// What only the live control tells.
    State(control_states::State),
}

/// The pseudo-class with this name, `Ok(None)` for another name and `Err` for
/// wrong arguments. `position` stands behind the name.
pub(super) fn parse(name: &str, source: &str, position: &mut usize) -> Result<Option<Fact>, ()> {
    let is = |wanted: &str| name.eq_ignore_ascii_case(wanted);
    if source.as_bytes().get(*position) == Some(&b'(') {
        let lang = is("lang");
        if !lang && !is("dir") { return Ok(None); }
        *position += 1;
        let words = words(source, position, lang)?;
        return Ok(Some(if lang { Fact::Language(words) } else { Fact::Direction(direction(&words[0])) }));
    }
    Ok(Some(
        if is("link") || is("any-link") { Fact::Link }
        else if is("visited") { Fact::Visited }
        else if is("enabled") { Fact::Enabled }
        else if is("required") { Fact::Required(true) }
        else if is("optional") { Fact::Required(false) }
        else if is("read-write") { Fact::Writable(true) }
        else if is("read-only") { Fact::Writable(false) }
        else if is("default") { Fact::Default }
        else if is("open") { Fact::Open }
        else if is("active") { Fact::Active }
        else if is("focus-visible") { Fact::FocusVisible }
        else if is("indeterminate") { Fact::State(control_states::State::Indeterminate) }
        else if is("unchecked") { Fact::State(control_states::State::Unchecked) }
        else if is("placeholder-shown") { Fact::State(control_states::State::Placeholder) }
        else if is("valid") { Fact::State(control_states::State::Valid) }
        else if is("invalid") { Fact::State(control_states::State::Invalid) }
        else if is("user-valid") { Fact::State(control_states::State::UserValid) }
        else if is("user-invalid") { Fact::State(control_states::State::UserInvalid) }
        else if is("autofill") || is("-webkit-autofill") { Fact::State(control_states::State::Filled) }
        else { return Ok(None) }
    ))
}

/// Whether a compound has `:active` or `:hover` and nothing else. In quirks mode
/// such a one matches links alone.
/// https://quirks.spec.whatwg.org/#the-active-and-hover-quirk
pub(super) fn bare_action(part: &Compound) -> bool {
    (part.hover || !part.facts.is_empty()) && part.facts.iter().all(|fact| *fact == Fact::Active)
        && part.ids.is_empty() && part.classes.is_empty() && part.attributes.is_empty()
        && !(part.root || part.scope || part.checked || part.focus || part.focus_within || part.target || part.disabled)
        && part.negations.is_empty() && part.groups.is_empty() && part.relational.is_empty() && part.structural.is_empty()
}

/// What stands between the parentheses of `:lang()` and `:dir()`, and in
/// `:lang()` also strings and more than one word.
pub(crate) fn words(source: &str, position: &mut usize, lang: bool) -> Result<Vec<String>, ()> {
    let mut words = Vec::new();
    loop {
        skip_selector_space(source.as_bytes(), position);
        let (word, end) = match source.as_bytes().get(*position) {
            Some(b'"' | b'\'') if lang => syntax::string_at(source, *position).ok_or(())?,
            _ => syntax::name_at(source, *position).ok_or(())?,
        };
        words.push(word.into_owned());
        *position = end;
        skip_selector_space(source.as_bytes(), position);
        *position += 1;
        match source.as_bytes().get(*position - 1) {
            Some(b',') if lang => {}
            Some(b')') => return Ok(words),
            _ => return Err(()),
        }
    }
}

/// `rtl` is true, and other words are no direction.
pub(crate) fn direction(word: &str) -> Option<bool> {
    ["ltr", "rtl"].iter().position(|known| word.eq_ignore_ascii_case(known)).map(|at| at == 1)
}

/// Extended filtering of RFC 4647, 3.3.2. An empty range finds text without a
/// language.
pub(crate) fn in_range(range: &str, tag: &str) -> bool {
    if range.is_empty() || tag.is_empty() { return range.is_empty() && tag.is_empty(); }
    let (mut ranges, mut tags) = (range.split('-'), tag.split('-'));
    let same = |a: &str, b: &str| a == "*" || a.eq_ignore_ascii_case(b);
    if !same(ranges.next().unwrap(), tags.next().unwrap()) { return false; }
    ranges.all(|wanted| wanted == "*" || loop {
        match tags.next() {
            Some(part) if part.eq_ignore_ascii_case(wanted) => break true,
            // A single letter or digit starts an extension.
            Some(part) if part.len() > 1 => {}
            _ => break false,
        }
    })
}

/// What one pass over an unchanged document finds out once.
#[derive(Default)]
pub(super) struct Known {
    /// The language that a `meta` element gives to the document.
    language: std::cell::OnceCell<String>,
    /// The directions of elements that have one of their own. The text that
    /// decides for `dir=auto` is read once for each.
    directions: std::cell::RefCell<HashMap<usize, Option<bool>>>,
    /// The first button that sends each form.
    submitters: std::cell::OnceCell<std::collections::HashSet<usize>>,
    /// The controls whose label the user presses.
    pressed: std::cell::OnceCell<Vec<usize>>,
    /// The controls whose label is under the pointer.
    hovered: std::cell::OnceCell<Vec<usize>>,
}

/// The language of a document: that of its last `meta` element for it, or else
/// that of its response.
/// https://html.spec.whatwg.org/multipage/dom.html#language
pub(super) fn default_language(doc: &Document) -> &str {
    let connected = |mut node: usize| {
        while let Some(parent) = doc.nodes.parents().get(node).copied().flatten() {
            if doc.parked_template(parent) { return false; }
            node = parent;
        }
        node == 0
    };
    (0..doc.nodes.len()).rev().filter(|&node| {
        let entry = &doc.nodes[node];
        entry.namespace == Namespace::Html && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "meta")
            && doc.attr(node, "http-equiv").is_some_and(|name| name.eq_ignore_ascii_case("content-language"))
    }).filter_map(|node| {
        let content = doc.attr(node, "content").filter(|content| !content.contains(','))?;
        content.split_ascii_whitespace().next().filter(|_| connected(node))
    }).next().unwrap_or(&doc.response_language)
}

const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XLINK: &str = "http://www.w3.org/1999/xlink";

impl MatchContext<'_> {
    pub(super) fn fact(&self, fact: &Fact, node: usize, budget: &mut usize) -> bool {
        let Some(NodeKind::Element { tag, attrs, .. }) = self.doc.nodes.get(node).map(|node| &node.kind) else { return false };
        let html = self.doc.nodes[node].namespace == Namespace::Html;
        let (authored, tag) = (tag.as_str(), if html { tag.as_str() } else { "" });
        match fact {
            Fact::Visited => false,
            Fact::Link => match self.doc.nodes[node].namespace {
                Namespace::Html => matches!(tag, "a" | "area") && self.attribute(node, "href", budget).is_some(),
                Namespace::Svg => authored == "a" && (self.attribute(node, "href", budget).is_some()
                    || attrs.iter().any(|attr| attr.name.matches(Some(XLINK), "href"))),
                _ => false,
            },
            Fact::Language(ranges) => {
                let Some(language) = self.language(node, budget) else { return false };
                ranges.iter().any(|range| self.text_work(range.len() + language.len(), budget) && in_range(range, &language))
            }
            Fact::Direction(wanted) => wanted.is_some() && self.right_to_left(node, budget) == *wanted,
            Fact::Enabled => matches!(tag, "button" | "input" | "select" | "textarea" | "optgroup" | "option" | "fieldset")
                && !self.actually_disabled(node, budget) && *budget != 0,
            Fact::Required(wanted) => (matches!(tag, "select" | "textarea")
                || tag == "input" && !self.input_is(node, &["hidden", "range", "color", "submit", "image", "reset", "button"], budget))
                && *wanted == self.attribute(node, "required", budget).is_some() && *budget != 0,
            Fact::Writable(wanted) => html && *wanted == self.writable(node, tag, budget) && *budget != 0,
            Fact::Default => match tag {
                "option" => self.attribute(node, "selected", budget).is_some(),
                "input" if self.input_is(node, &["checkbox", "radio"], budget) => self.attribute(node, "checked", budget).is_some(),
                _ => self.submits(node, budget) && self.sends_first(node, budget),
            },
            Fact::State(state) => {
                use control_states::State::*;
                let live = |state, budget: &mut usize| self.checked.and_then(|controls| controls.state(node, state, budget));
                match (state, tag) {
                    (Indeterminate, "progress") => self.attribute(node, "value", budget).is_none(),
                    (Unchecked, "option") => !live(Selected, budget).unwrap_or_else(|| self.attribute(node, "selected", budget).is_some()),
                    (Indeterminate | Unchecked | Placeholder | Filled, "input") | (Placeholder, "textarea")
                    | (UserValid | UserInvalid, "input" | "textarea" | "select")
                    | (Valid | Invalid, "input" | "textarea" | "select" | "button" | "form" | "fieldset") => live(*state, budget).unwrap_or(false),
                    _ => false,
                }
            }
            Fact::Active => {
                let pressed = self.doc.user_action.ask_pressed();
                self.holds_or_is_labeled(pressed, node, |known| &known.pressed, budget)
            }
            Fact::FocusVisible => self.focus_matches(node, false, budget) && self.doc.user_action.ask_shown(),
            Fact::Open => matches!(tag, "details" | "dialog") && self.attribute(node, "open", budget).is_some(),
        }
    }

    /// `:hover`: the pointer is over the element, something in it or its label.
    pub(super) fn hovered(&self, node: usize, budget: &mut usize) -> bool {
        self.holds_or_is_labeled(self.doc.native_hover.get(), node, |known| &known.hovered, budget)
    }

    /// Whether an element holds the one that the user means, or is the control
    /// of a label that does.
    fn holds_or_is_labeled(&self, meant: Option<usize>, node: usize, place: impl Fn(&Known) -> &std::cell::OnceCell<Vec<usize>>, budget: &mut usize) -> bool {
        meant.is_some() && (self.interaction_matches(meant, node, true, budget)
            || self.doc.nodes[node].namespace == Namespace::Html
                && matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if matches!(tag.as_str(), "button" | "input" | "meter" | "output" | "progress" | "select" | "textarea"))
                && self.meant_by_label(meant, node, place, budget))
    }

    fn meant_by_label(&self, meant: Option<usize>, node: usize, place: impl Fn(&Known) -> &std::cell::OnceCell<Vec<usize>>, budget: &mut usize) -> bool {
        let labels = |budget: &mut usize| -> Option<Vec<usize>> {
            let (mut found, mut next) = (Vec::new(), meant);
            while let Some(at) = next {
                if !pay(budget, 1) { return None; }
                if self.doc.nodes[at].namespace == Namespace::Html
                    && matches!(&self.doc.nodes[at].kind, NodeKind::Element { tag, .. } if tag == "label") { found.push(at); }
                next = self.parents.get(at).copied().flatten();
            }
            if found.is_empty() { return Some(found); }
            if !pay(budget, self.doc.nodes.len()) { return None; }
            let controls = crate::forms::labeled_elements(self.doc);
            Some(found.iter().filter_map(|label| controls.get(label).copied()).collect())
        };
        let Some(known) = self.positions.map(|known| place(&known.facts)) else {
            return labels(budget).is_some_and(|controls| controls.contains(&node));
        };
        if known.get().is_none() {
            let Some(found) = labels(budget) else { return false };
            let _ = known.set(found);
        }
        known.get().is_some_and(|controls| controls.contains(&node))
    }

    /// The parent, where the content of a template has none.
    fn above(&self, node: usize) -> Option<usize> {
        self.parents.get(node).copied().flatten().filter(|&parent| !self.doc.parked_template(parent))
    }

    fn input_is(&self, node: usize, types: &[&str], budget: &mut usize) -> bool {
        self.attribute(node, "type", budget).is_some_and(|own| types.iter().any(|name| self.equal(own, name, true, budget)))
    }

    /// The language of an element: its own, that of an ancestor, or that of the
    /// document. Text without one gives the empty text, and nothing without work.
    fn language(&self, node: usize, budget: &mut usize) -> Option<std::borrow::Cow<'_, str>> {
        let mut next = Some(node);
        while let Some(at) = next {
            if *budget == 0 { return None; }
            *budget -= 1;
            if let NodeKind::Element { attrs, .. } = &self.doc.nodes[at].kind {
                let xml = attrs.iter().find(|attr| attr.name.matches(Some(XML), "lang")).map(|attr| attr.value.render_projection());
                let own = xml.or_else(|| matches!(self.doc.nodes[at].namespace, Namespace::Html | Namespace::Svg).then(|| self.attribute(at, "lang", budget)).flatten());
                if let Some(own) = own { return Some(own.into()); }
            }
            next = self.above(at);
        }
        let Some(positions) = self.positions else { return Some(default_language(self.doc).into()) };
        if positions.facts.language.get().is_none() && !pay(budget, self.doc.nodes.len()) { return None; }
        Some(positions.facts.language.get_or_init(|| default_language(self.doc).to_owned()).as_str().into())
    }

    fn right_to_left(&self, node: usize, budget: &mut usize) -> Option<bool> {
        let mut next = Some(node);
        while let Some(at) = next {
            if *budget == 0 { return None; }
            *budget -= 1;
            if self.doc.nodes[at].namespace == Namespace::Html {
                if let NodeKind::Element { tag, .. } = &self.doc.nodes[at].kind {
                    if tag == "bdi" || tag == "input" || self.attribute(at, "dir", budget).is_some() {
                        let found = || text_direction::attribute(self.doc, at, tag);
                        let own = self.positions.map_or_else(found, |known| *known.facts.directions.borrow_mut().entry(at).or_insert_with(found));
                        if own.is_some() { return own; }
                    }
                }
            }
            next = self.above(at);
        }
        Some(false)
    }

    /// Whether the user can change an element: a control that takes text, or
    /// content with `contenteditable`.
    fn writable(&self, node: usize, tag: &str, budget: &mut usize) -> bool {
        if matches!(tag, "input" | "textarea") {
            return !(tag == "input" && self.input_is(node, &["hidden", "range", "color", "checkbox", "radio", "file", "submit", "image", "reset", "button"], budget))
                && self.attribute(node, "readonly", budget).is_none() && !self.actually_disabled(node, budget) && *budget != 0;
        }
        let mut next = Some(node);
        while let Some(at) = next {
            if *budget == 0 { return false; }
            *budget -= 1;
            if self.doc.nodes[at].namespace == Namespace::Html {
                if let Some(value) = self.attribute(at, "contenteditable", budget) {
                    if ["", "true", "plaintext-only"].iter().any(|known| value.eq_ignore_ascii_case(known)) { return true; }
                    if value.eq_ignore_ascii_case("false") { return false; }
                }
            }
            next = self.above(at);
        }
        false
    }

    fn submits(&self, node: usize, budget: &mut usize) -> bool {
        let entry = &self.doc.nodes[node];
        let NodeKind::Element { tag, .. } = &entry.kind else { return false };
        if entry.namespace != Namespace::Html { return false; }
        match tag.as_str() {
            "button" => !self.input_is(node, &["button", "reset"], budget),
            "input" => self.input_is(node, &["submit", "image"], budget),
            _ => false,
        }
    }

    /// Whether no earlier button sends the form of this one.
    fn sends_first(&self, node: usize, budget: &mut usize) -> bool {
        let own = Known::default();
        let known = self.positions.map_or(&own, |positions| &positions.facts);
        if known.submitters.get().is_none() {
            let Some(found) = self.submitters(budget) else { return false };
            let _ = known.submitters.set(found.into_values().collect());
        }
        known.submitters.get().is_some_and(|found| found.contains(&node))
    }

    /// Goes through every tree in its order. A `form` attribute names a form of
    /// the document, and without one the nearest form around a button counts.
    /// https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#reset-the-form-owner
    fn submitters(&self, budget: &mut usize) -> Option<HashMap<usize, usize>> {
        let is_form = |at: usize| self.doc.nodes[at].namespace == Namespace::Html
            && matches!(&self.doc.nodes[at].kind, NodeKind::Element { tag, .. } if tag == "form");
        let (mut found, mut named) = (HashMap::new(), None);
        for root in 0..self.doc.nodes.len() {
            if self.parents.get(root).copied().flatten().is_some() { continue; }
            let mut open = vec![(root, None, root == 0)];
            while let Some((at, around, inside)) = open.pop() {
                if !pay(budget, 1) { return None; }
                if self.submits(at, budget) {
                    let form = match self.dom_attribute(at, "form", budget).filter(|_| inside) {
                        None => around,
                        Some(id) => {
                            if named.is_none() && !pay(budget, self.doc.nodes.len()) { return None; }
                            named.get_or_insert_with(|| self.names()).get(id).copied().filter(|&at| is_form(at))
                        }
                    };
                    if let Some(form) = form { found.entry(form).or_insert(at); }
                }
                // The content of a template is a tree of its own.
                let (around, inside) = if self.doc.parked_template(at) { (None, false) } else { (if is_form(at) { Some(at) } else { around }, inside) };
                open.extend(self.doc.nodes[at].children.iter().rev().map(|&child| (child, around, inside)));
            }
        }
        Some(found)
    }

    /// The first element of the document with each id.
    fn names(&self) -> std::collections::BTreeMap<&crate::dom_string::DomString, usize> {
        let (mut names, mut open) = (std::collections::BTreeMap::new(), vec![0]);
        while let Some(at) = open.pop() {
            if let Some(id) = self.doc.dom_attr(at, "id") { names.entry(id).or_insert(at); }
            open.extend(self.doc.dom_children(at).iter().rev());
        }
        names
    }
}

fn pay(budget: &mut usize, cost: usize) -> bool {
    let enough = cost <= *budget;
    *budget = if enough { *budget - cost } else { 0 };
    enough
}
