//! Genuine detached DocumentFragment Nodes and one atomic donor-child splice.
//! https://dom.spec.whatwg.org/#interface-documentfragment
//! Fragment insertion never inserts the container or creates a rendering box.
use super::*;

impl Bridge<'_> {
    pub(super) fn fragment_receiver(&self, object:u32)->bool {
        node_index(object).is_some_and(|node|self.doc.nodes.get(node)
            .is_some_and(|item|matches!(item.kind,NodeKind::DocumentFragment)) && self.dom_accessible(node))
    }

    pub(super) fn splice_document_fragment(&mut self,parent:usize,method:&str,args:&[Value])->Result<Value,String> {
        self.state.rebuild(self.doc)?;
        let Some(Value::Host(handle))=args.first() else{return Err("A genuine DocumentFragment is required.".into());};
        let all=method==parent_node_interface::REPLACE_ALL;
        let fragment=self.fragment_receiver(*handle);
        if !fragment&&!all {return Err("A genuine DocumentFragment is required.".into());}
        let donor=self.dom_node(*handle)?;
        if !matches!(self.doc.nodes[parent].kind,NodeKind::Element {..}|NodeKind::DocumentFragment) {
            return Err("HierarchyRequestError: This Node cannot contain children.".into());
        }
        if donor==parent || fragment&&(self.doc.nodes.parent(donor).is_some() || self.doc.nodes.connected(donor)) {
            return Err("HierarchyRequestError: A fragment container must remain a detached root.".into());
        }
        let old=if method=="replaceChild" {
            let Some(Value::Host(old))=args.get(1) else{return Err("replaceChild requires two Nodes.".into());};
            Some(self.dom_node(*old)?)
        } else {None};
        let reference=if method=="insertBefore" {
            match args.get(1) {Some(Value::Host(reference))=>Some(self.dom_node(*reference)?),Some(Value::Null|Value::Undefined)=>None,
                _=>return Err("insertBefore requires a Node or null reference.".into())}
        } else {old};
        if let Some(reference)=reference {
            self.state.work(self.doc.nodes[parent].children.len())?;
            if self.doc.nodes.parent(reference)!=Some(parent)
                || self.doc.nodes[parent].children.iter().filter(|&&node|node==reference).count()!=1 {
                return Err("NotFoundError: Reference is not a child of the destination.".into());
            }
        }
        // Actual leaf Text roots may use passive noscript ancestry, including
        // replace-all and empty donors. Other child kinds keep ordinary guards.
        let mut passive_text_roots = fragment;
        if passive_text_roots {
            for &child in &self.doc.nodes[donor].children {
                self.state.work(1)?;
                let node = self.doc.nodes.get(child).ok_or("Fragment child identity is unavailable.")?;
                if node.namespace != crate::html::Namespace::None
                    || !matches!(node.kind, NodeKind::Text(_)) || !node.children.is_empty() {
                    passive_text_roots = false;
                    break;
                }
            }
        }
        if all && !fragment {
            self.state.work(1)?;
            let node = &self.doc.nodes[donor];
            passive_text_roots = node.namespace == crate::html::Namespace::None
                && matches!(node.kind, NodeKind::Text(_)) && node.children.is_empty();
        }
        // Every genuine fragment mutation projects the existing native caption.
        // Passive subtree validation and storage admission still precede commit.
        let caption_owner = if fragment {
            self.caption_owner_at(Some(parent))?
        } else { None };
        self.checked_replacement_ancestors(parent, passive_text_roots, caption_owner)?;
        if !matches!(self.doc.nodes[parent].namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg) && !crate::html::is_mathml(&self.doc.nodes[parent]) && !self.fragment_receiver(node_handle(parent)) {
            return Err("Fragment insertion requires a known HTML, SVG or fragment container; no tree was changed.".into());
        }
        if matches!(tag(self.doc,parent),"link"|"iframe") {
            return Err("Fragment insertion into resource or native-control interiors is not implemented; no tree was changed.".into());
        }
        let source_parent=if fragment{Some(donor)}else{self.doc.nodes.parent(donor)};
        // A single-node replace-all also removes that Node from its source.
        // Validate that ancestry before staging or publishing either tree.
        if all && !fragment {
            if let Some(source) = source_parent {
                self.text_child_mutation_ancestors(source, donor)?;
            }
        }
        let source_at=source_parent.and_then(|source|self.doc.nodes[source].children.iter().position(|&node|node==donor));
        let root_count=if fragment{self.doc.nodes[donor].children.len()}else{1};
        self.state.work(root_count)?;
        self.state.copies(root_count.checked_mul(std::mem::size_of::<usize>()).ok_or("Fragment child copy overflow.")?)?;
        let mut roots=Vec::new();roots.try_reserve(root_count).map_err(|_|"Fragment root reservation failed.")?;
        if fragment{roots.extend(self.doc.nodes[donor].children.iter().copied());}else{roots.push(donor);}
        let mut incoming=Vec::new();let mut seen=HashSet::new();let mut maximum_depth=0;
        self.state.work(self.doc.nodes.len())?;
        self.state.copies(self.doc.nodes.len().checked_mul(8*std::mem::size_of::<usize>()).ok_or("Fragment staging copy overflow.")?)?;
        seen.try_reserve(self.doc.nodes.len()).map_err(|_|"Fragment topology reservation failed.")?;
        let mut referrer_policy = None;
        let mut links = Vec::new();
        for &root in &roots {
            if root>=self.doc.nodes.len() || fragment&&self.doc.nodes.parent(root)!=Some(donor) {return Err("Fragment donor child identity mismatch.".into());}
            let (nodes, depth, policy) = self.mutation_subtree_with_styles(root)?;
            referrer_policy = policy.or(referrer_policy);
            maximum_depth=maximum_depth.max(depth);
            incoming.try_reserve(nodes.len()).map_err(|_|"Fragment descendant reservation failed.")?;
            for node in nodes {
                if !seen.insert(node) {return Err("Fragment donor repeats a Node identity.".into());}
                if node==parent {return Err("HierarchyRequestError: Fragment insertion would create a cycle.".into());}
                if tag(self.doc,node) == "link" {
                    // Only direct, detached stylesheet roots enter the batch.
                    // Parsed links and previously connected resources retain
                    // their separate ownership and retirement rules.
                    if !fragment || all || node != root || !self.dom_stylesheet(node)
                        || !self.state.dom.created.contains(&node) || self.doc.nodes.connected(node)
                        || !self.doc.nodes.connected(parent) || !self.doc.active(parent)
                        || self.doc.nodes[parent].namespace != crate::html::Namespace::Html
                        || !self.doc.attr(node,"rel").is_some_and(|rel| rel.split_ascii_whitespace()
                            .any(|word| word.eq_ignore_ascii_case("stylesheet"))) {
                        return Err("Fragment link requires a fresh stylesheet and an active HTML destination.".into());
                    }
                    links.try_reserve(1).map_err(|_| "Cannot stage fragment link roots.")?;
                    links.push(node);
                }
                if matches!(self.doc.nodes[node].kind,NodeKind::DocumentFragment)
                    || self.doc.nodes[node].namespace==crate::html::Namespace::UnknownForeign
                    || self.created_frame(node) {
                    return Err("Fragment batch resource, nested-container or foreign insertion is not implemented; no tree was changed.".into());
                }
                incoming.push(node);
            }
        }
        self.validate_source_parent(parent, &roots)?;
        if tag(self.doc,parent)=="picture" && roots.iter().any(|&node|tag(self.doc,node)=="img") {
            return Err("Dynamic picture image selection is not implemented; no tree was changed.".into());
        }
        let mut ancestor=Some(parent);let mut parent_depth:usize=0;
        while let Some(node)=ancestor {
            self.state.work(1)?;parent_depth+=1;
            if node==donor || parent_depth>128 {return Err("HierarchyRequestError: Fragment ancestry is cyclic or too deep.".into());}
            ancestor=self.doc.nodes.parent(node);
        }
        if parent_depth.saturating_add(maximum_depth)>128 {return Err("Fragment insertion depth limit reached; no tree was changed.".into());}
        let old_count=if all{self.doc.nodes[parent].children.len()}else{usize::from(old.is_some())};
        self.state.work(old_count)?;self.state.copies(old_count.checked_mul(std::mem::size_of::<usize>()).ok_or("Replacement roots size overflow.")?)?;
        let mut old_roots=Vec::new();old_roots.try_reserve_exact(old_count).map_err(|_|"Cannot reserve replacement roots.")?;
        if all{old_roots.extend(self.doc.nodes[parent].children.iter().copied());}else if let Some(old)=old{old_roots.push(old);}
        let mut outgoing=Vec::new();
        for &root in &old_roots{let nodes=if all{self.leaving_subtree(root)?}else{self.leaving_child(root)?};outgoing.try_reserve(nodes.len()).map_err(|_|"Cannot reserve replacement subtrees.")?;outgoing.extend(nodes);}
        if !all&&outgoing.iter().any(|node|seen.contains(node)) {return Err("Fragment source overlaps the replaced subtree.".into());}
        self.validate_button_children(parent,&incoming)?;
        self.validate_resource_children(parent,&incoming)?;
        self.validate_native_control_resource_batch(&incoming)?;
        if roots.is_empty() && old_count==0 {return Ok(Value::Host(*handle));}

        let total=self.doc.nodes[parent].children.len().checked_add(roots.len()).ok_or("Fragment destination size overflow.")?;
        self.state.work(total.saturating_add(incoming.len()).saturating_add(outgoing.len()))?;
        let final_count = total.checked_sub(old_count).ok_or("Fragment final child count underflow.")?;
        self.state.copies(final_count.checked_mul(std::mem::size_of::<usize>()).ok_or("Fragment destination copy overflow.")?)?;
        let mut children=Vec::new();children.try_reserve_exact(final_count).map_err(|_|"Fragment destination reservation failed.")?;
        let position=if all{0}else{reference.and_then(|reference|self.doc.nodes[parent].children.iter().position(|&node|node==reference))
            .unwrap_or(self.doc.nodes[parent].children.len())};
        if all{children.extend(roots.iter().copied());}else{
        for (index,&node) in self.doc.nodes[parent].children.iter().enumerate() {
            if index==position {children.extend(roots.iter().copied());}
            if Some(node)!=old {children.push(node);}
        }
        if position==self.doc.nodes[parent].children.len() {children.extend(roots.iter().copied());}
        }
        let mut overrides=Vec::new();overrides.try_reserve(roots.len()+old_roots.len()).map_err(|_|"Fragment owner projection reservation failed.")?;
        for &root in &old_roots {overrides.push((root,None));}
        for &root in &roots {overrides.push((root,Some(parent)));}
        for &root in &roots{self.validate_svg_edge(node_handle(parent),node_handle(root))?;}
        let connected=self.doc.nodes.connected(parent);
        if incoming.iter().any(|&node|tag(self.doc,node)=="style"){self.validate_style_destination(parent)?;}
        let link_plans = self.prepare_fragment_links(&links)?;
        let sheets=self.prepare_style_transfers(&incoming,&outgoing,connected)?;
        let form_plan=self.prepare_select_form_change(None,&overrides)?;
        let images=self.prepare_image_connections(&incoming,connected)?;
        let caption = self.prepare_caption_replacement(caption_owner, (parent, &children), None,
            &incoming, &outgoing)?;
        let growth = caption.as_ref().map_or(0, |plan| plan.growth);
        let bytes = child_link_bytes(&children).checked_add(form_plan.retained_bytes)
            .and_then(|bytes| bytes.checked_add(growth)).ok_or("Fragment child/native storage overflow.")?;
        self.state.prepare_range_changes(3,incoming.len().saturating_add(outgoing.len()))?;
        let old_links = child_link_bytes(&self.doc.nodes[parent].children);
        let closed = self.details_insertion_closures(parent, &roots, &incoming, &outgoing)?;
        let details = self.prepare_details_insertions(closed, old_links, bytes)?;
        let scripts_staged = connected && self.stage_inserted_dynamic_scripts(&incoming, &[parent])?;
        // An old child can be inserted again by the same replacement.
        let mut gone = outgoing.clone();
        gone.retain(|node| !seen.contains(node));
        let player = if connected { self.created_player(&incoming) } else { None };
        let mut moved = gone.clone();
        moved.try_reserve(incoming.len()).map_err(|_| "Cannot reserve the moved nodes.")?;
        moved.extend(&incoming);
        let followers = self.prepare_followers(&forms::ContentChange { nodes: &moved, leaving: gone.len(), parent: Some(parent), source: source_parent, ..Default::default() })?;
        details.admit(self.state, old_links, bytes, form_plan.retained_bytes)?;
        if all {self.state.ranges_remove(parent,0,old_count,&outgoing);}
        if fragment{self.state.ranges_remove(donor,0,roots.len(),&incoming);}
        else if let Some(source)=source_parent.filter(|source|*source!=parent){self.state.ranges_remove(source,source_at.unwrap(),1,&incoming);}
        if !all&&old.is_some() { self.state.ranges_remove(parent,position,1,&outgoing); }
        self.state.ranges_insert(parent,position,roots.len());
        // All validation, quota checks, allocations and native plans precede
        // the first write. No author callback or fallible work in publication.
        if fragment{self.doc.nodes.clear_children(donor);}
        self.doc.nodes.replace_children(parent,children);
        for node in outgoing {self.state.detached_nodes.insert(node);}
        for &node in &incoming {
            if connected {self.state.detached_nodes.remove(&node);} else {self.state.detached_nodes.insert(node);}
        }
        if connected { self.note_inserted_autofocus(&incoming); }
        form_plan.commit(self.forms);self.commit_image_connections(images);self.commit_inline_sheet_batch(sheets);
        self.commit_departure(&gone);
        self.commit_followers(followers, &moved);
        if player.is_some() { self.state.embedded_video = player; }
        self.commit_fragment_links(link_plans);
        if let Some(plan) = caption { plan.commit(self.forms); }
        self.commit_details_insertions(details);
        self.state.dom_committed();self.state.dirty=true;
        self.settle_form_owners(incoming.iter().copied())?;
        if connected {
            self.apply_referrer_meta_change(referrer_policy);
        }
        if connected {self.state.layout_changed();}
        if connected && !scripts_staged {
            self.queue_inserted_dynamic_scripts(&incoming, &[parent])?;
        }
        Ok(Value::Host(old.map_or(*handle,node_handle)))
    }
}

#[cfg(test)]
#[path="script_document_fragment_tests.rs"]
mod tests;

#[cfg(test)]
#[path="script_noscript_text_fragments_tests.rs"]
mod noscript_text_fragments_tests;

#[cfg(test)]
#[path="script_noscript_replace_children_tests.rs"]
mod noscript_replace_children_tests;

#[cfg(test)]
#[path="script_component_tree_tests.rs"]
mod component_tree_tests;
