//! Native name-group decisions for live details in the active document tree.
use super::*;

pub(super) struct PreparedClosure {
    pub(super) node: usize,
    slot: usize,
    detached: Option<(usize, usize)>,
    pub(super) old_bytes: usize,
    pub(super) retained_bytes: usize,
    pub(super) copy_work: usize,
}

impl Bridge<'_> {
    pub(super) fn native_details_target(&self, node: usize) -> bool {
        self.doc.is_details(node) && self.dom_accessible(node)
            && (self.state.tree.active.get(node) == Some(&true) || self.state.detached_nodes.contains(&node))
    }

    pub(super) fn details_group_followup_observation(
        &mut self, target: u32, change: &crate::javascript::NativeAttributeChange,
        input: crate::javascript::NativeAttributeInput<'_>,
    ) -> Result<Option<(u32, crate::javascript::NativeAttributeChange)>, String> {
        use crate::javascript::NativeAttributeInput;
        let Some(node) = node_index(target).filter(|&node| self.doc.is_details(node)) else {
            return Ok(None);
        };
        if change.namespace.is_some() {
            return Ok(None);
        }
        let key = if change.local_name.view().equals("open") {
            "open"
        } else if change.local_name.view().equals("name") {
            "name"
        } else {
            return Ok(None);
        };
        self.state.copies(key.len())?;
        let name = crate::html::AttributeName::unqualified(script_clone_node::copy_text(key)?);
        let value = if key == "open" {
            DomString::new()
        } else {
            match input {
                NativeAttributeInput::Content(value) => self.dom_text(value)?,
                NativeAttributeInput::Attribute(handle) => {
                    let Some(id) = script_attr::index(handle).filter(|&id| self.state.attributes.get(id).is_some())
                        else { return Ok(None) };
                    let attr = &self.state.attributes[id];
                    if attr.owner.is_some() { return Ok(None); }
                    self.state.copies(attr.value.used_bytes())?;
                    self.state.attributes[id].value.try_clone()?
                }
                NativeAttributeInput::Presence => return Ok(None),
            }
        };
        let Some(member) = self.details_group_closure(node, &name, Some(&value))? else {
            return Ok(None);
        };
        self.state.copies(4)?;
        let open = crate::html::AttributeName::unqualified(script_clone_node::copy_text("open")?);
        let member = node_handle(member);
        self.attribute_change_for_name(member, &open).map(|change| Some((member, change)))
    }

    pub(super) fn details_group_closure(
        &mut self, node: usize, name: &crate::html::AttributeName, value: Option<&DomString>,
    ) -> Result<Option<usize>, String> {
        if !self.doc.is_details(node) || !(name.html_is("open") || name.html_is("name")) {
            return Ok(None);
        }
        self.state.rebuild(self.doc)?;
        if value.is_none() || !self.native_details_target(node) {
            return Ok(None);
        }
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { unreachable!() };
        self.state.work(attrs.len().saturating_mul(2))?;
        let adding_open = name.html_is("open");
        let currently_open = self.doc.dom_attr(node, "open").is_some();
        if currently_open == adding_open {
            return Ok(None);
        }
        let group = if adding_open { self.doc.dom_attr(node, "name") } else { value };
        let Some(group) = group.filter(|name| !name.is_empty()) else { return Ok(None) };
        if self.state.tree.active.get(node) != Some(&true) {
            let root = self.state.native_dom_tree_root(self.doc, node)?;
            let member = script_details_insert::first_detached_details_peer(self.doc, self.state, root, node, group)?;
            return Ok(member.map(|peer| if adding_open { peer } else { node }));
        }
        for index in 0..self.state.tree.order.len() {
            self.state.work(1)?;
            let candidate = self.state.tree.order[index];
            if self.doc.details_open_group_member(candidate, node, group, |work| self.state.work(work))? {
                script_text_content::deadline(self.state)?;
                return Ok(Some(if adding_open { candidate } else { node }));
            }
        }
        script_text_content::deadline(self.state)?;
        Ok(None)
    }

    pub(super) fn prepare_details_group_closure(
        &mut self, node: usize,
    ) -> Result<PreparedClosure, String> {
        const OPEN: &str = "open";
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { unreachable!() };
        self.state.work(attrs.len())?;
        let slot = attrs.iter().position(|attr| attr.name.html_is(OPEN))
            .ok_or("Open group member has no open attribute.")?;
        let name = &attrs[slot].name;
        self.state.attribute_lookup_work()?;
        let detached = self.state.attribute_position(node, name).ok()
            .map(|position| (position, self.state.attached_attributes[position]));
        let retained_bytes = detached.map_or(0, |_| attrs[slot].value.capacity());
        let copy_work = detached.map_or(0, |_| attrs[slot].value.used_bytes());
        let old_bytes = attrs[slot].owned_bytes();
        if let Some((position, _)) = detached {
            self.state.copies((self.state.attached_attributes.len() - position - 1) * size_of::<usize>())?;
        }
        Ok(PreparedClosure { node, slot, detached, old_bytes, retained_bytes, copy_work })
    }

    pub(super) fn commit_inserted_details_closure(&mut self, mut plan: PreparedClosure) {
        if let Some((_, attr)) = plan.detached {
            let NodeKind::Element { attrs, .. } = &self.doc.nodes[plan.node].kind else { unreachable!() };
            // Earlier closures can shift an index while preserving the record.
            let position = self.state.attribute_position(plan.node, &attrs[plan.slot].name)
                .expect("The staged open Attr remains attached until its own closure");
            plan.detached = Some((position, attr));
        }
        self.commit_details_group_closure(plan);
    }

    pub(super) fn commit_details_group_closure(&mut self, plan: PreparedClosure) {
        let NodeKind::Element { attrs, .. } = &mut self.doc.nodes[plan.node].kind else { unreachable!() };
        let removed = attrs.remove(plan.slot).value;
        if let Some((position, attr)) = plan.detached {
            self.state.attached_attributes.remove(position);
            self.state.attributes[attr].owner = None;
            self.state.attributes[attr].value = removed;
        }
    }
}
