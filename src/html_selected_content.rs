//! What `selectedcontent` elements of the markup show.
//!
//! Such an element holds a copy of the option that its list has chosen. The
//! parser writes the copy before a script can see it, and when the list ends.
//! It does not copy again for each option in between. For a document that
//! scripts already work on, the form controls decide, not the markup.
//! https://html.spec.whatwg.org/multipage/form-elements.html#the-selectedcontent-element
use super::*;

/// An open list that has `selectedcontent` elements.
#[derive(Clone, Debug)]
pub(super) struct Mirror {
    list: usize,
    /// The place of the list among the open elements.
    at: usize,
    /// Whether the list belongs to the document and not to a template.
    connected: bool,
    contents: Vec<Content>,
    chosen: Option<Chosen>,
}

#[derive(Clone, Copy, Debug)]
struct Chosen {
    option: usize,
    /// The place among the open elements, until its content is complete.
    open: Option<usize>,
}

#[derive(Clone, Debug)]
struct Content {
    node: usize,
    /// The option to show, and the one that is shown.
    wanted: Option<usize>,
    shown: Option<usize>,
    /// Content of the markup has to go.
    stale: bool,
}

impl Mirror {
    /// Show the chosen option as far as it is complete.
    fn want(&mut self) {
        let wanted = self.chosen.filter(|chosen| chosen.open.is_none()).map(|chosen| chosen.option);
        for content in &mut self.contents {
            content.wanted = wanted;
            content.stale |= wanted.is_none();
        }
    }
}

/// The elements around a node, up to the template that it is in.
fn around(doc: &Document, node: usize) -> impl Iterator<Item = (usize, &str)> {
    doc.nodes.ancestors(node).skip(1).map(|node| (node, html_name(doc, node))).take_while(|&(_, name)| name != "template")
}

/// https://html.spec.whatwg.org/multipage/form-elements.html#option-element-nearest-ancestor-select
fn option_list(doc: &Document, option: usize) -> Option<usize> {
    let mut group = false;
    for (node, name) in around(doc, option) {
        match name {
            "select" => return Some(node),
            "datalist" | "hr" | "option" => return None,
            "optgroup" if group => return None,
            "optgroup" => group = true,
            _ => {}
        }
    }
    None
}

/// The list whose choice a `selectedcontent` element shows. One inside of an
/// option, of another such element or of a list in a list shows none.
/// https://html.spec.whatwg.org/multipage/form-elements.html#recalculate-a-selectedcontent-element's-disabledness
pub(crate) fn content_list(doc: &Document, content: usize) -> Option<usize> {
    let mut list = None;
    for (node, name) in around(doc, content) {
        match name {
            "option" | "selectedcontent" => return None,
            "select" if list.is_some() => return None,
            "select" => list = Some(node),
            _ => {}
        }
    }
    list
}

/// https://html.spec.whatwg.org/multipage/form-elements.html#concept-option-disabled
fn option_disabled(doc: &Document, option: usize) -> bool {
    doc.dom_attr(option, "disabled").is_some() || around(doc, option)
        .find(|(_, name)| matches!(*name, "select" | "hr" | "datalist" | "option" | "optgroup"))
        .is_some_and(|(node, name)| name == "optgroup" && doc.dom_attr(node, "disabled").is_some())
}

/// Whether a list always has a choice, as long as it has an option for it.
fn always_chooses(doc: &Document, list: usize) -> bool {
    doc.attr(list, "size").and_then(|size| crate::decimal_number::html_nonnegative_bounded(size, 2)).is_none_or(|size| size == 1)
}

/// The option that the markup chooses: the last with `selected`, or the first
/// that is not disabled.
fn markup_choice(doc: &Document, list: usize, mut charge: impl FnMut(usize) -> Result<(), String>) -> Result<Option<usize>, String> {
    let (mut first, mut last) = (None, None);
    let mut pending: Vec<(usize, bool)> = doc.nodes[list].children.iter().rev().map(|&node| (node, false)).collect();
    while let Some((node, group)) = pending.pop() {
        charge(1)?;
        let name = html_name(doc, node);
        match name {
            "option" => {
                if doc.dom_attr(node, "selected").is_some() { last = Some(node); }
                if first.is_none() && !option_disabled(doc, node) { first = Some(node); }
            }
            "select" | "hr" | "datalist" | "template" => {}
            "optgroup" if group => {}
            _ => pending.extend(doc.nodes[node].children.iter().rev().map(|&node| (node, group || name == "optgroup"))),
        }
    }
    Ok(last.or(first.filter(|_| always_chooses(doc, list))))
}

/// Whether a copy of an option leaves this element out.
pub(crate) fn left_out(node: &Node) -> bool {
    foreign_content::resource_name(node) == "script" || node.namespace == Namespace::Html
        && matches!(&node.kind, NodeKind::Element { tag, .. } if matches!(tag.as_str(), "frame" | "iframe" | "embed" | "object"))
}

impl Builder<'_> {
    /// An option or a `selectedcontent` element came into the tree. The place
    /// of an option in its list is not the last one if it is `misplaced`.
    pub(super) fn note_selected(&mut self, node: usize, misplaced: bool) -> Result<(), String> {
        if self.doc.reports() { return Ok(()); }
        if self.html(node) == "option" { self.note_option(node, misplaced) } else { self.note_content(node) }
    }

    fn note_content(&mut self, node: usize) -> Result<(), String> {
        let Some(list) = content_list(&self.doc, node).filter(|&list| self.doc.dom_attr(list, "multiple").is_none()) else { return Ok(()) };
        let known = self.mirrors.iter().position(|mirror| mirror.list == list);
        let index = match known {
            Some(index) => index,
            None => {
                let Some(at) = self.stack.iter().rposition(|&open| open == list) else { return Ok(()) };
                let connected = !self.doc.nodes.ancestors(list).any(|node| self.html(node) == "template");
                let chosen = self.markup_choice(list)?;
                self.mirrors.try_reserve(1).map_err(|_| "Cannot reserve HTML list state.")?;
                self.mirrors.push(Mirror { list, at, connected, contents: Vec::new(), chosen });
                self.mirrors.len() - 1
            }
        };
        let mirror = &mut self.mirrors[index];
        mirror.contents.try_reserve(1).map_err(|_| "Cannot reserve HTML list state.")?;
        mirror.contents.push(Content { node, wanted: None, shown: None, stale: false });
        // Text that follows in the element stays behind the copy.
        if mirror.connected { mirror.want(); self.show(index)?; }
        Ok(())
    }

    fn note_option(&mut self, option: usize, misplaced: bool) -> Result<(), String> {
        let Some(list) = option_list(&self.doc, option) else { return Ok(()) };
        let Some(index) = self.mirrors.iter().position(|mirror| mirror.list == list) else { return Ok(()) };
        if misplaced {
            let mut chosen = self.markup_choice(list)?;
            // The element is the next one to open.
            if let Some(chosen) = chosen.as_mut().filter(|chosen| chosen.option == option) { chosen.open = Some(self.stack.len()); }
            self.mirrors[index].chosen = chosen;
        } else if self.doc.dom_attr(option, "selected").is_some()
            || self.mirrors[index].chosen.is_none() && always_chooses(&self.doc, list) && !option_disabled(&self.doc, option) {
            self.mirrors[index].chosen = Some(Chosen { option, open: Some(self.stack.len()) });
        }
        if !self.mirrors[index].connected { return Ok(()); }
        self.mirrors[index].want();
        // An option inside of the copy goes with what the copy replaces.
        let replaced = around(&self.doc, option).take_while(|&(node, _)| node != list).any(|(_, name)| name == "selectedcontent");
        if !replaced { return Ok(()); }
        for content in &mut self.mirrors[index].contents { content.stale = true; }
        self.show(index)?;
        self.mirrors[index].chosen = self.markup_choice(list)?;
        self.mirrors[index].want();
        self.show(index)
    }

    fn markup_choice(&mut self, list: usize) -> Result<Option<Chosen>, String> {
        let mut work = 0;
        let limit = crate::javascript::limits::BROWSER.host_work;
        let option = markup_choice(&self.doc, list, |units| { work += units; if work > limit { return Err("HTML tree construction work limit reached.".into()); } Ok(()) })?;
        self.doc.charge(work)?;
        Ok(option.map(|option| Chosen { option, open: self.stack.iter().rposition(|&open| open == option) }))
    }

    /// Learn after a token which options and lists it has closed.
    pub(super) fn follow_selected(&mut self) -> Result<(), String> {
        for index in (0..self.mirrors.len()).rev() {
            let stack = &self.stack;
            // Only few rules close an element below others that stay open.
            let find = |node: usize, at: usize| if stack.get(at) == Some(&node) { Some(at) } else { stack.iter().rposition(|&open| open == node) };
            let mirror = &mut self.mirrors[index];
            if let Some(Chosen { option, open: open @ Some(_) }) = &mut mirror.chosen {
                *open = open.and_then(|at| find(*option, at));
                if open.is_none() { mirror.want(); }
            }
            match find(mirror.list, mirror.at) {
                Some(at) => mirror.at = at,
                None => { self.show(index)?; self.mirrors.remove(index); }
            }
        }
        Ok(())
    }

    /// Bring the copies up to date before a script sees them.
    pub(super) fn show_selected(&mut self) -> Result<(), String> {
        self.follow_selected()?;
        for index in 0..self.mirrors.len() { self.show(index)?; }
        Ok(())
    }

    /// The end of the input closes all elements.
    pub(super) fn finish_selected(&mut self) -> Result<(), String> {
        for index in 0..self.mirrors.len() {
            let mirror = &mut self.mirrors[index];
            if let Some(chosen) = mirror.chosen.as_mut().filter(|chosen| chosen.open.is_some()) {
                chosen.open = None;
                mirror.want();
            }
            self.show(index)?;
        }
        self.mirrors.clear();
        Ok(())
    }

    /// Replace the content of the elements that do not show the wanted option.
    fn show(&mut self, index: usize) -> Result<(), String> {
        for at in 0..self.mirrors[index].contents.len() {
            let content = &mut self.mirrors[index].contents[at];
            let (node, wanted) = (content.node, content.wanted);
            if content.shown == wanted && !content.stale { continue; }
            (content.shown, content.stale) = (wanted, false);
            let copies = match wanted {
                Some(option) => self.copy_content(option)?,
                None => Vec::new(),
            };
            while let Some(&old) = self.doc.nodes[node].children.last() {
                self.doc.remove(old)?;
                // A log of the changes needs the nodes that they are about.
                if self.doc.nodes.log.is_none() { self.dropped = true; }
            }
            for copy in copies { self.doc.insert(copy, (node, None))?; }
        }
        Ok(())
    }

    /// Copies of the children of an option, which are in no place yet.
    fn copy_content(&mut self, option: usize) -> Result<Vec<usize>, String> {
        self.moved = true;
        let mut copies = Vec::new();
        let mut pending = Vec::new();
        self.queue_children(option, None, &mut pending)?;
        while let Some((source, parent)) = pending.pop() {
            (self.options.check)()?;
            if left_out(&self.doc.nodes[source]) { continue; }
            let record = &self.doc.nodes[source];
            let size = match &record.kind {
                NodeKind::Element { attrs, .. } => attrs.iter().map(Attribute::bytes).sum(),
                kind => kind.character_data().map_or(0, str::len),
            };
            self.doc.charge(1 + size)?;
            let record = &self.doc.nodes[source];
            let (kind, namespace) = (crate::scripting::copy_node_kind(&record.kind)?, record.namespace);
            let copy = self.allocate(kind, namespace)?;
            if self.doc.nonce_unsafe_nodes.contains(&source) { self.doc.mark_unsafe_nonce(copy)?; }
            match parent {
                Some(parent) => self.doc.insert(copy, (parent, None))?,
                None => {
                    copies.try_reserve(1).map_err(|_| "Cannot reserve HTML child edge.")?;
                    copies.push(copy);
                }
            }
            self.queue_children(source, Some(copy), &mut pending)?;
        }
        Ok(copies)
    }

    fn queue_children(&self, source: usize, copy: Option<usize>, pending: &mut Vec<(usize, Option<usize>)>) -> Result<(), String> {
        let children = &self.doc.nodes[source].children;
        pending.try_reserve(children.len()).map_err(|_| "Cannot reserve HTML child edge.")?;
        pending.extend(children.iter().rev().map(|&child| (child, copy)));
        Ok(())
    }
}

#[cfg(test)]
#[path = "html_selected_content_tests.rs"]
mod tests;
