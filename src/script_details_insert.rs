//! Project connected named details insertion before the native tree commits.
use super::*;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Eq, PartialEq)]
struct GroupName<'a>(&'a DomString);

impl Hash for GroupName<'_> {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        for unit in self.0.code_units() {
            hasher.write_u16(unit);
        }
        // Delimit variable-length names independently of their representation.
        hasher.write_u8(0xff);
    }
}

pub(super) struct InsertionClosure {
    pub(super) node: usize,
    pub(super) root: usize,
}

struct InsertedDetails<'a> {
    root: usize,
    node: usize,
    name: GroupName<'a>,
}

fn named_open_details<'a>(
    doc: &'a Document, state: &mut State, node: usize,
) -> Result<Option<GroupName<'a>>, String> {
    if !doc.is_details(node) {
        return Ok(None);
    }
    let NodeKind::Element { attrs, .. } = &doc.nodes[node].kind else { unreachable!() };
    state.work(attrs.len().saturating_mul(2))?;
    if doc.dom_attr(node, "open").is_none() {
        return Ok(None);
    }
    Ok(doc.dom_attr(node, "name").filter(|name| !name.is_empty()).map(GroupName))
}

fn insertion_candidates<'a>(
    doc: &'a Document, state: &mut State, roots: &[usize], other: usize,
) -> Result<Vec<InsertedDetails<'a>>, String> {
    let mut branches: Vec<std::slice::Iter<'_, usize>> = Vec::new();
    let mut candidates = Vec::new();
    for (root, node) in roots.iter().enumerate() {
        let candidate_bytes = candidates.capacity() * size_of::<InsertedDetails<'_>>();
        state.push_dispatch_temporary(&mut branches, std::slice::from_ref(node).iter(), other + candidate_bytes)?;
        while let Some(children) = branches.last_mut() {
            let Some(&node) = children.next() else {
                branches.pop();
                continue;
            };
            state.work(1)?;
            if dom_tree::inert_dom_tag(tag(doc, node), doc.scripting_enabled) {
                continue;
            }
            if let Some(name) = named_open_details(doc, state, node)? {
                let stack_bytes = branches.capacity() * size_of::<std::slice::Iter<'_, usize>>();
                state.push_dispatch_temporary(&mut candidates, InsertedDetails { root, node, name }, other + stack_bytes)?;
            }
            if !doc.nodes[node].children.is_empty() {
                let candidate_bytes = candidates.capacity() * size_of::<InsertedDetails<'_>>();
                state.push_dispatch_temporary(&mut branches, doc.nodes[node].children.iter(), other + candidate_bytes)?;
            }
        }
    }
    Ok(candidates)
}

pub(super) fn first_detached_details_peer(
    doc: &Document, state: &mut State, root: usize, node: usize, group: &DomString,
) -> Result<Option<usize>, String> {
    if root == node && doc.nodes[root].children.is_empty() {
        return Ok(None);
    }
    for candidate in insertion_candidates(doc, state, &[root], 0)? {
        if doc.details_open_group_member(candidate.node, node, group, |work| state.work(work))? {
            script_text_content::deadline(state)?;
            return Ok(Some(candidate.node));
        }
    }
    script_text_content::deadline(state)?;
    Ok(None)
}

#[derive(Default)]
pub(super) struct PreparedInsertions {
    attrs: Vec<script_details_group::PreparedClosure>,
    tasks: Option<script_details_toggle::PreparedInsertionTasks>,
    old_bytes: usize,
    new_bytes: usize,
    copy_work: usize,
}

impl PreparedInsertions {
    pub(super) fn admit(&self, state: &mut State, old: usize, new: usize, copied: usize) -> Result<(), String> {
        state.replace_storage(
            old.checked_add(self.old_bytes).ok_or("Details insertion old storage overflow.")?,
            new.checked_add(self.new_bytes).ok_or("Details insertion new storage overflow.")?,
            copied.checked_add(self.copy_work).ok_or("Details insertion copy overflow.")?,
        )
    }
}

impl Bridge<'_> {
    pub(super) fn prepare_details_insertions(
        &mut self, closed: Vec<InsertionClosure>, old_links: usize, new_links: usize,
    ) -> Result<PreparedInsertions, String> {
        let mut plan = PreparedInsertions::default();
        if closed.is_empty() {
            return Ok(plan);
        }
        let list_bytes = closed.capacity() * size_of::<InsertionClosure>();
        self.state.reserve_dispatch_temporary(&mut plan.attrs, closed.len(), list_bytes)?;
        for closure in &closed {
            self.state.attribute_lookup_work()?;
            let attr = self.prepare_details_group_closure(closure.node)?;
            plan.old_bytes = plan.old_bytes.checked_add(attr.old_bytes).ok_or("Details insertion old payload overflow.")?;
            plan.new_bytes = plan.new_bytes.checked_add(attr.retained_bytes).ok_or("Details insertion payload overflow.")?;
            plan.copy_work = plan.copy_work.checked_add(attr.copy_work).ok_or("Details insertion copy work overflow.")?;
            plan.attrs.push(attr);
        }
        if self.state.enabled && self.doc.scripting_enabled && !self.state.retiring {
            let occupied = self.state.retained.saturating_sub(old_links).saturating_sub(plan.old_bytes)
                .checked_add(new_links).and_then(|bytes| bytes.checked_add(plan.new_bytes))
                .ok_or("Details insertion retained accounting overflow.")?;
            let available = self.state.retained_limit.checked_sub(occupied)
                .ok_or("Details insertion retained allowance exhausted.")?;
            let scratch = list_bytes + plan.attrs.capacity() * size_of::<script_details_group::PreparedClosure>();
            let tasks = self.state.prepare_details_insertion_tasks(&closed, available, scratch)?;
            plan.new_bytes = plan.new_bytes.checked_add(tasks.backing).ok_or("Details insertion history backing overflow.")?;
            plan.tasks = Some(tasks);
        }
        script_text_content::deadline(self.state)?;
        Ok(plan)
    }

    pub(super) fn commit_details_insertions(&mut self, plan: PreparedInsertions) {
        for attr in plan.attrs {
            self.commit_inserted_details_closure(attr);
        }
        if let Some(tasks) = plan.tasks {
            self.state.commit_details_insertion_tasks(tasks);
        }
    }


    pub(super) fn details_insertion_attributes(
        &mut self, destination: &crate::javascript::NativeChildListChange,
    ) -> Result<Vec<crate::javascript::NativeInsertionAttribute>, String> {
        use crate::javascript::NativeInsertionAttribute;

        let Some(parent) = node_index(destination.target).filter(|&node| self.dom_accessible(node)) else {
            return Ok(Vec::new());
        };
        if !self.details_insertion_destination(parent) {
            return Ok(Vec::new());
        }
        let mut roots = Vec::new();
        self.state.reserve_dispatch_temporary(&mut roots, destination.added.len(), 0)?;
        for &handle in &destination.added {
            let Some(root) = node_index(handle).filter(|&node| self.dom_accessible(node)) else {
                return Ok(Vec::new());
            };
            roots.push(root);
        }
        let root_bytes = roots.capacity() * size_of::<usize>();
        let candidates = insertion_candidates(self.doc, self.state, &roots, root_bytes)?;
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        // The native mutation checks hierarchy and its resource rules.
        // Guard the observation ancestry projection from an invalid cycle.
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            self.state.work(roots.len())?;
            if roots.contains(&node) {
                return Ok(Vec::new());
            }
            ancestor = self.state.tree.parents[node];
        }
        let live_bytes = root_bytes + candidates.capacity() * size_of::<InsertedDetails<'_>>();
        let mut removed_roots = Vec::new();
        self.state.reserve_dispatch_temporary(&mut removed_roots, destination.removed.len(), live_bytes)?;
        for &handle in &destination.removed {
            let Some(root) = node_index(handle).filter(|&node| self.dom_accessible(node)) else {
                return Ok(Vec::new());
            };
            removed_roots.push(root);
        }
        let leaving = insertion_candidates(self.doc, self.state, &removed_roots,
            live_bytes + removed_roots.capacity() * size_of::<usize>())?;
        drop(removed_roots);
        let other = root_bytes + leaving.capacity() * size_of::<InsertedDetails<'_>>();
        let detached = self.state.detached_details_tree(self.doc, parent)?;
        let closures = project_insertion_closures(self.doc, self.state, &roots, candidates,
            leaving.iter().map(|member| member.node), other, detached)?;
        drop((roots, leaving));
        let mut attributes = Vec::new();
        let closure_bytes = closures.capacity() * size_of::<InsertionClosure>();
        self.state.reserve_dispatch_temporary(&mut attributes, closures.len(), closure_bytes)?;
        let available = self.state.retained_limit.saturating_sub(self.state.retained)
            .saturating_sub(closure_bytes + attributes.capacity() * size_of::<NativeInsertionAttribute>());
        let open = crate::html::AttributeName::unqualified(script_clone_node::copy_text("open")?);
        let mut occupied = 0usize;
        for closure in closures {
            let value = self.doc.dom_attr(closure.node, "open").expect("Open insertion candidate");
            occupied = occupied.saturating_add(value.logical_bytes()).saturating_add(4);
            if occupied > available {
                return Err("Details insertion observation staging allowance exhausted.".into());
            }
            let target = node_handle(closure.node);
            let change = self.attribute_change_for_name(target, &open)?;
            attributes.push(NativeInsertionAttribute { target, root: node_handle(closure.root), change });
        }
        Ok(attributes)
    }

    fn details_insertion_destination(&self, parent: usize) -> bool {
        (self.state.tree.active.get(parent) == Some(&true)
            || self.state.detached_nodes.contains(&parent) && self.dom_accessible(parent))
            && !dom_tree::inert_dom_tag(tag(self.doc, parent), self.doc.scripting_enabled)
    }

    pub(super) fn details_insertion_closures(
        &mut self, parent: usize, roots: &[usize], incoming: &[usize], leaving: &[usize],
    ) -> Result<Vec<InsertionClosure>, String> {
        if roots.is_empty() || !self.details_insertion_destination(parent) {
            return Ok(Vec::new());
        }
        self.state.work(incoming.len())?;
        if !incoming.iter().any(|&node| self.doc.is_details(node)) {
            return Ok(Vec::new());
        }
        let detached = self.state.detached_details_tree(self.doc, parent)?;
        let candidates = insertion_candidates(self.doc, self.state, roots, 0)?;
        project_insertion_closures(self.doc, self.state, roots, candidates, leaving.iter().copied(), 0, detached)
    }
}

impl State {
    fn detached_details_tree(&mut self, doc: &Document, parent: usize) -> Result<Option<usize>, String> {
        if self.tree.active.get(parent) == Some(&true) {
            Ok(None)
        } else {
            self.native_dom_tree_root(doc, parent).map(Some)
        }
    }
}

fn project_insertion_closures<'a>(
    doc: &'a Document, state: &mut State, roots: &[usize], candidates: Vec<InsertedDetails<'a>>,
    leaving: impl ExactSizeIterator<Item = usize>, other: usize, detached: Option<usize>,
) -> Result<Vec<InsertionClosure>, String> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let candidate_bytes = other + candidates.capacity() * size_of::<InsertedDetails<'_>>();
    let mut excluded = Vec::new();
    let count = candidates.len().checked_add(leaving.len()).ok_or("Details insertion exclusion count overflow.")?;
    state.reserve_dispatch_temporary(&mut excluded, count, candidate_bytes)?;
    state.copies(count.saturating_mul(size_of::<usize>()))?;
    excluded.extend(candidates.iter().map(|candidate| candidate.node));
    excluded.extend(leaving);
    let search_work = (usize::BITS - count.leading_zeros()) as usize;
    state.work(count.saturating_mul(search_work))?;
    excluded.sort_unstable();

    let input_bytes = excluded.capacity() * size_of::<usize>() + candidate_bytes;
    // Bound transient hash backing together with the two projection lists.
    let group_slot = (size_of::<(GroupName<'_>, usize)>() + 1) * 2;
    let available = state.retained_limit.saturating_sub(state.retained).saturating_sub(input_bytes);
    if candidates.len() > available / group_slot {
        return Err("Details insertion group reservation exceeds the retained allowance.".into());
    }
    let mut groups = HashMap::new();
    groups.try_reserve(candidates.len()).map_err(|_| "Cannot reserve projected details groups.")?;
    let group_bytes = groups.capacity().saturating_mul(group_slot);
    if group_bytes > available {
        return Err("Details insertion group backing exceeds the retained allowance.".into());
    }
    for candidate in &candidates {
        state.work(candidate.name.0.logical_bytes().saturating_add(1))?;
        groups.insert(candidate.name, 0usize);
    }
    let mut seed = |state: &mut State, node, name: GroupName<'a>| -> Result<(), String> {
        state.work(name.0.logical_bytes().saturating_add(search_work))?;
        if excluded.binary_search(&node).is_err() {
            if let Some(count) = groups.get_mut(&name) {
                *count += 1;
            }
        }
        Ok(())
    };
    if let Some(root) = detached {
        for member in insertion_candidates(doc, state, &[root], group_bytes + input_bytes)? {
            seed(state, member.node, member.name)?;
        }
    } else {
        for index in 0..state.tree.order.len() {
            state.work(1)?;
            let node = state.tree.order[index];
            if let Some(name) = named_open_details(doc, state, node)? {
                seed(state, node, name)?;
            }
        }
    }
    drop(excluded);

    let mut closures = Vec::new();
    // DOM insertion links one root at a time. The whole root is present by
    // the time its descendants run insertion steps in preorder.
    let mut remaining = candidates.as_slice();
    while !remaining.is_empty() {
        let root = remaining[0].root;
        let limit = remaining.partition_point(|member| member.root == root);
        let (batch, rest) = remaining.split_at(limit);
        for member in batch {
            state.work(member.name.0.logical_bytes().saturating_add(1))?;
            *groups.get_mut(&member.name).unwrap() += 1;
        }
        for member in batch {
            state.work(member.name.0.logical_bytes().saturating_add(1))?;
            let count = groups.get_mut(&member.name).unwrap();
            if *count > 1 {
                let closure = InsertionClosure { node: member.node, root: roots[root] };
                state.push_dispatch_temporary(&mut closures, closure, group_bytes + candidate_bytes)?;
                *count -= 1;
            }
        }
        remaining = rest;
    }
    script_text_content::deadline(state)?;
    Ok(closures)
}
