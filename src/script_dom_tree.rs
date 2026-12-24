//! Bounded DOM creation, tree mutation and named form lookup. Node identities
//! remain in the document arena until realm teardown. Loaded resources and the
//! native form model are protected from unsupported structural mutations.
//! Semantics: https://dom.spec.whatwg.org/#concept-node-pre-insert
//! https://html.spec.whatwg.org/multipage/forms.html#dom-form-nameditem
use super::*;
use crate::http::script_referrer::Policy;

pub(super) struct CaptionReplacement {
    owner: usize,
    caption: String,
    pub(super) growth: usize,
}

impl CaptionReplacement {
    pub(super) fn commit(self, forms: &mut Forms) {
        let current = &mut forms.controls.get_mut(&self.owner).expect("Prepared native BUTTON").caption;
        if self.growth == 0 {
            current.clear();
            current.push_str(&self.caption);
        } else {
            *current = self.caption;
        }
    }
}

pub(super) fn element_node_name(doc: &Document, node: usize) -> String {
    let local = tag(doc, node);
    if doc.nodes[node].namespace == crate::html::Namespace::Svg {
        local.to_owned()
    } else {
        local.to_ascii_uppercase()
    }
}

pub(super) fn node_mutation_method(name: &str) -> bool {
    crate::javascript::NODE_MUTATION_METHODS.iter().any(|&(method, _)| method == name)
}

pub(super) fn native_node_member(name:&str)->bool {
    node_constant(name).is_some() || "constructor __proto__ nodeType nodeName baseURI isConnected ownerDocument parentNode parentElement childNodes firstChild lastChild previousSibling nextSibling nodeValue textContent getRootNode hasChildNodes normalize cloneNode isEqualNode isSameNode compareDocumentPosition contains lookupPrefix lookupNamespaceURI isDefaultNamespace insertBefore appendChild replaceChild removeChild addEventListener removeEventListener dispatchEvent".split_ascii_whitespace().any(|candidate|candidate==name)
}

// Finite real main-Document Node facts, not a new Document interface family.
pub(super) fn document_node_property(name:&str)->bool {
    matches!(name,"nodeType"|"nodeName"|"isConnected"|"ownerDocument"|"parentNode"|"parentElement"|"firstChild"|"lastChild"|"previousSibling"|"nextSibling")
}

pub(super) const MAX_DOM_DEPTH: usize = 128;

#[derive(Default)]
pub(super) struct DomState {
    pub(super) created: node_sets::NodeSet,
    pub(super) connected: Vec<bool>,
    pub(super) pending_focus: Option<usize>,
    pub(super) pending_blur: Option<usize>,
    pub(super) native_focus_removed:bool,
    pub(super) collections: Vec<dom_collections::TagCollection>,
    pub(super) child_lists: identity_map::IdentityMap<usize>,
    pub(super) inert_child_lists: identity_map::IdentityMap<u32>,
    pub(super) fragment_scripts: node_sets::NodeSet,
    pub(super) force_async: node_sets::NodeSet,
    pub(super) retriable_parser_scripts: node_sets::NodeSet,
}

pub(super) use crate::html::inert_dom_tag;

// Keep the host element visible to queries while excluding its inert children.
pub(super) fn exposes_inert_host(name: &str, namespace: crate::html::Namespace) -> bool {
    name == "script" || matches!(name, "iframe" | "template" | "style") && namespace == crate::html::Namespace::Html
}

pub(super) fn exposes_query_host(name: &str, namespace: crate::html::Namespace) -> bool {
    exposes_inert_host(name, namespace)
        || name == "noscript" && namespace == crate::html::Namespace::Html
}

fn common_node_property(name: &str) -> bool {
    matches!(
        name,
        "nodeName"
            | "nodeType"
            | "parentNode"
            | "parentElement"
            | "ownerDocument"
            | "isConnected"
            | "firstChild"
            | "lastChild"
            | "nextSibling"
            | "previousSibling"
    )
}

fn script_attribute(property: &str) -> Option<&'static str> {
    Some(match property {
        "src" => "src",
        "type" => "type",
        "charset" => "charset",
        "nonce" => "nonce",
        "integrity" => "integrity",
        "crossOrigin" => "crossorigin",
        "referrerPolicy" => "referrerpolicy",
        "fetchPriority" => "fetchpriority",
        "async" => "async",
        "defer" => "defer",
        "noModule" => "nomodule",
        _ => return None,
    })
}

fn boolean_script_attribute(name: &str) -> bool {
    matches!(name, "async" | "defer" | "nomodule")
}

impl State {
    fn id_storage_available(&self, states:usize) -> Result<usize, String> {
        self.tree_replacement_available()?.checked_sub(states)
            .ok_or("DOM retained ID index replacement allowance exhausted.".into())
    }

    fn push_document_id(&mut self, ids: &mut Vec<(usize, usize)>, node: usize, order: usize, states:usize) -> Result<(), String> {
        let old = ids.capacity().checked_mul(size_of::<(usize, usize)>()).ok_or("DOM ID index backing overflow.")?;
        let available = self.id_storage_available(states)?.checked_sub(old).ok_or("DOM retained ID index allowance exhausted.")?;
        let (growth, _) = retained_storage::grow(ids, 1, available)?;
        self.work(1)?;
        let records = 1usize.checked_add(if growth.is_some(){ids.len()}else{0}).ok_or("DOM ID index movement overflow.")?;
        self.copies(records.checked_mul(size_of::<(usize, usize)>()).ok_or("DOM ID index copy overflow.")?)?;
        if let Some(mut next) = growth {next.append(ids);*ids=next;}
        ids.push((node,order));
        Ok(())
    }

    fn index_id_text<'a>(&mut self, doc: &'a Document, node: usize) -> Result<Option<&'a str>,String> {
        let fields=match &doc.nodes.get(node).ok_or("DOM ID index owner disappeared.")?.kind {
            NodeKind::Element{attrs,..}=>attrs.len(), _=>0,
        };
        self.work(fields.saturating_add(1))?;
        Ok(doc.attr(node,"id"))
    }

    fn compare_document_ids(&mut self, doc: &Document, a: (usize,usize), b: (usize,usize)) -> Result<std::cmp::Ordering,String> {
        let left=self.index_id_text(doc,a.0)?.ok_or("DOM ID index owner lost its ID.")?;
        let right=self.index_id_text(doc,b.0)?.ok_or("DOM ID index owner lost its ID.")?;
        self.work(left.len().min(right.len()).saturating_add(1))?;
        Ok(left.cmp(right).then(a.1.cmp(&b.1)))
    }

    fn sift_document_ids(&mut self, doc: &Document, ids: &mut [(usize,usize)], mut root: usize) -> Result<(),String> {
        while let Some(left)=root.checked_mul(2).and_then(|value|value.checked_add(1)).filter(|&child|child<ids.len()) {
            let mut child=left;
            if left+1<ids.len() && self.compare_document_ids(doc,ids[left],ids[left+1])?.is_lt() {child+=1;}
            if !self.compare_document_ids(doc,ids[root],ids[child])?.is_lt() {break;}
            self.copies(3*size_of::<(usize,usize)>())?;
            ids.swap(root,child);root=child;
        }
        Ok(())
    }

    fn sort_document_ids(&mut self, doc: &Document, ids: &mut Vec<(usize,usize)>) -> Result<(),String> {
        // Fallible in-place heap sort: every comparison and move is admitted,
        // and failure only changes this unpublished replacement index.
        for root in (0..ids.len()/2).rev() {self.sift_document_ids(doc,ids,root)?;}
        for end in (1..ids.len()).rev() {
            self.copies(3*size_of::<(usize,usize)>())?;
            ids.swap(0,end);self.sift_document_ids(doc,&mut ids[..end],0)?;
        }
        let mut kept=0;
        for read in 0..ids.len() {
            self.work(1)?;
            if kept!=0 {
                let a=self.index_id_text(doc,ids[kept-1].0)?.ok_or("DOM ID index owner lost its ID.")?;
                let b=self.index_id_text(doc,ids[read].0)?.ok_or("DOM ID index owner lost its ID.")?;
                self.work(a.len().min(b.len()).saturating_add(1))?;
                if a==b {continue;}
            }
            if kept!=read {self.copies(size_of::<(usize,usize)>())?;ids[kept]=ids[read];}
            kept+=1;
        }
        ids.truncate(kept);
        Ok(())
    }

    pub(super) fn document_id(&mut self, doc: &Document, id: &str) -> Result<Option<usize>,String> {
        let(mut low,mut high)=(0,self.tree.ids.len());
        while low<high {
            let middle=low+(high-low)/2;
            let node=self.tree.ids[middle].0;
            let candidate=self.index_id_text(doc,node)?.ok_or("DOM ID index owner lost its ID.")?;
            self.work(candidate.len().min(id.len()).saturating_add(1))?;
            match candidate.cmp(id) {
                std::cmp::Ordering::Less=>low=middle+1,
                std::cmp::Ordering::Greater=>high=middle,
                std::cmp::Ordering::Equal=>return Ok(Some(node)),
            }
        }
        Ok(None)
    }

    pub(super) fn rebuild_dom_tree(&mut self, doc: &Document) -> Result<(), String> {
        self.ensure_node_sets(doc.nodes.len())?;
        if !self.dirty {
            return Ok(());
        }
        let retained_on_entry=self.retained;
        let mut stack=std::mem::take(&mut self.tree_stack);
        stack.clear();
        let result=self.rebuild_dom_tree_with_stack(doc,&mut stack);
        stack.clear();
        if result.is_err() && self.retained>retained_on_entry && self.retained>self.retained_limit {
            // No author callback runs during a rebuild. Speculative replacement
            // credit cannot survive a failed publication as an overdrawn cache.
            let bytes=stack.capacity()*size_of::<tree_order::Visit>();
            let Some(retained)=self.retained.checked_sub(bytes) else {
                self.tree_stack=stack;
                return Err("DOM traversal retained accounting underflow.".into());
            };
            self.retained=retained;stack=Vec::new();
        }
        self.tree_stack=stack;
        result
    }

    fn rebuild_dom_tree_with_stack(&mut self,doc:&Document,stack:&mut Vec<tree_order::Visit>)->Result<(),String> {
        // Active lookup deliberately excludes inert subtrees; physical parent
        // links and connection state must still describe created script nodes.
        self.work(doc.nodes.len())?;
        let states=self.prepare_rebuilt_states(doc.nodes.len())?;
        let state_bytes=states.bytes();
        let mut tree = Tree {
            active: states.active,
            parents: states.parents,
            sibling_slots: states.siblings,
            ..Tree::default()
        };
        let mut connected = states.connected;
        if !doc.nodes.is_empty() {
            // Leave one current root order slot before optional scratch growth.
            self.reserve_tree_stack(stack,1,state_bytes.checked_add(size_of::<usize>()).ok_or("DOM root traversal backing overflow.")?)?;
            stack.push((0,None,false,usize::MAX));
        }
        while let Some((node, parent, inert, slot)) = stack.pop() {
            self.work(1)?;
            if node >= doc.nodes.len() || connected[node] {
                return Err("DOM tree has an invalid child or repeated parent.".into());
            }
            connected[node] = true;
            tree.parents[node] = parent;
            tree.sibling_slots[node] = slot;
            let name = tag(doc, node);
            let inert_children = doc.inert_children(node);
            // The embedding element belongs to this document. Indexing it
            // leaves its fallback subtree inert and never creates a child window.
            if !inert && (!inert_children || exposes_query_host(name, doc.nodes[node].namespace)) {
                tree.active[node] = true;
                let has_id=self.index_id_text(doc,node)?.is_some_and(|id| !id.is_empty() && id.len() <= self.limits.host.string_bytes);
                let id_min=if has_id {(tree.ids.len()+1).saturating_sub(tree.ids.capacity())*size_of::<(usize,usize)>()}else{0};
                let other=state_bytes.checked_add(tree.ids.capacity()*size_of::<(usize,usize)>()).and_then(|bytes|bytes.checked_add(id_min))
                    .ok_or("DOM order/ID joint backing overflow.")?;
                self.push_tree_order(&mut tree.order,node,other)?;
                // Legacy embedding trees can have a direct body without an
                // html root. Normal HTML trees require an immediate HTML child.
                if tree.body.is_none() && (name=="body" && parent==Some(0) || matches!(name,"body"|"frameset") && parent==tree.document_element && parent.is_some_and(|p|tag(doc,p)=="html" && doc.nodes[p].namespace==crate::html::Namespace::Html) && doc.nodes[node].namespace==crate::html::Namespace::Html) {
                    tree.body = Some(node);
                }
                if name=="title" && doc.nodes[node].namespace==crate::html::Namespace::Html && tree.title.is_none() {tree.title=Some(node);}
                if name == "head" && tree.head.is_none() {
                    tree.head = Some(node);
                }
                if parent == Some(0)
                    && tree.document_element.is_none()
                    && matches!(doc.nodes[node].kind, NodeKind::Element { .. })
                {
                    tree.document_element = Some(node);
                }
                if has_id {
                    // The index reads document-owned text; it retains no ID copy.
                    let other=state_bytes.checked_add(tree.order.capacity()*size_of::<usize>()).ok_or("DOM order/ID backing overflow.")?;
                    self.push_document_id(&mut tree.ids, node, tree.order.len() - 1, other)?;
                }
            }
            let other=state_bytes.checked_add(tree.order.capacity()*size_of::<usize>())
                .and_then(|bytes|bytes.checked_add(tree.ids.capacity()*size_of::<(usize,usize)>())).ok_or("DOM traversal metadata overflow.")?;
            self.reserve_tree_stack(stack,doc.nodes[node].children.len(),other)?;
            stack.extend(
                doc.nodes[node]
                    .children
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(slot, &child)| (child, Some(node), inert || inert_children, slot)),
            );
        }
        // Saved handles and static NodeLists retain detached ordinary subtrees,
        // whose internal topology is separate from connected document lookup.
        self.work(self.detached_nodes.scan_work())?;
        self.work(
            self.detached_nodes
                .iter()
                .map(|node| doc.nodes[node].children.len())
                .sum(),
        )?;
        self.work(self.detached_nodes.scan_work())?;
        for parent in self.detached_nodes.iter() {
            for (slot, &child) in doc.nodes[parent].children.iter().enumerate() {
                if self.detached_nodes.contains(&child) {
                    tree.parents[child] = Some(parent);
                    tree.sibling_slots[child] = slot;
                }
            }
        }
        self.sort_document_ids(doc, &mut tree.ids)?;
        let old_ids = self.tree.ids.capacity() * size_of::<(usize, usize)>();
        let new_ids = tree.ids.capacity() * size_of::<(usize, usize)>();
        self.retained = self.retained.checked_sub(old_ids).and_then(|bytes|bytes.checked_sub(self.node_state_bytes()))
            .and_then(|bytes|bytes.checked_sub(self.order_bytes()))
            .and_then(|bytes|bytes.checked_add(new_ids)).and_then(|bytes|bytes.checked_add(state_bytes))
            .and_then(|bytes|bytes.checked_add(tree.order.capacity()*size_of::<usize>()))
            .ok_or("DOM ID index retained accounting overflow.")?;
        self.tree = tree;
        self.dom.connected = connected;
        self.dirty = false;
        if doc.native_hover.get().is_some_and(|node|!self.dom.connected.get(node).copied().unwrap_or(false)){doc.native_hover.set(None);self.layout_changed();}
        if doc.native_focus.get().is_some_and(|node|!self.dom.connected.get(node).copied().unwrap_or(false)){
            doc.native_focus.set(None);self.dom.native_focus_removed=true;self.layout_changed();
        }
        Ok(())
    }
}

impl Page {
    pub fn take_focus_request(&mut self) -> Option<usize> {
        self.state.dom.pending_focus.take()
    }

    pub fn take_blur_request(&mut self) -> Option<usize> {
        self.state.dom.pending_blur.take()
    }
}

impl Bridge<'_> {
    pub(super) fn iframe_raw_text_child(&self, parent: usize) -> Option<usize> {
        let item = self.doc.nodes.get(parent)?;
        if item.namespace != crate::html::Namespace::Html || tag(self.doc, parent) != "iframe" { return None; }
        let [child] = item.children.as_slice() else { return None; };
        matches!(self.doc.nodes.get(*child)?.kind, NodeKind::Text(_)).then_some(*child)
    }

    pub(super) fn accessible_iframe_text(&self, node: usize) -> bool {
        self.state.tree.parents.get(node).copied().flatten().is_some_and(|parent|
            self.state.tree.active.get(parent) == Some(&true) && self.iframe_raw_text_child(parent) == Some(node))
    }

    // Only publish the represented raw Text child or the empty child list.
    // Other physical shapes still require their own representation/guards.
    pub(super) fn check_iframe_child_topology(&self, node: usize) -> Result<(), String> {
        let item = self.doc.nodes.get(node).ok_or("Invalid child topology owner.")?;
        if !item.children.is_empty() && item.namespace == crate::html::Namespace::Html
            && matches!(&item.kind, NodeKind::Element { tag, .. } if tag == "iframe")
            && self.iframe_raw_text_child(node).is_none()
        {
            return Err("Iframe fallback child topology requires raw-text document parsing.".into());
        }
        Ok(())
    }

    pub(super) fn comment_receiver(&self, object:u32)->bool {
        node_index(object).is_some_and(|node|self.dom_accessible(node)
            && matches!(self.doc.nodes[node].kind,NodeKind::Comment(_)))
    }

    pub(super) fn processing_instruction_receiver(&self, object: u32) -> bool {
        self.inert_node_type(object) == Some(7)
            || node_index(object).is_some_and(|node| self.dom_accessible(node)
                && matches!(self.doc.nodes[node].kind, NodeKind::ProcessingInstruction { .. }))
    }

    pub(super) fn processing_instruction_target(&mut self, object: u32) -> Result<Value, String> {
        if self.inert_node_type(object) == Some(7) { return self.inert_get(object, "target"); }
        let node = self.dom_node(object)?;
        let NodeKind::ProcessingInstruction { target, .. } = &self.doc.nodes[node].kind else {
            return Err("ProcessingInstruction target requires a genuine node.".into());
        };
        self.state.copies(target.len())?;
        Ok(Value::String(target.clone()))
    }

    pub(super) fn create_processing_instruction(&mut self, owner: u32, args: &[Value]) -> Result<Value, String> {
        let target = self.text(args.first().ok_or("ProcessingInstruction requires a target.")?)?;
        let data = match args.get(1) {
            None | Some(Value::Undefined) => DomString::new(),
            Some(data) => self.dom_text(data)?,
        };
        if self.inert_document(owner) {
            return self.create_inert_processing_instruction(owner, target, data);
        }
        self.create_dom_node(NodeKind::ProcessingInstruction { target, data })
    }

    pub(super) fn node_identity_receiver(&self,object:u32)->bool {
        !self.is_frame_handle(object) && (self.namespace_receiver(object) || self.inert_node_type(object).is_some())
    }

    pub(super) fn text_content_receiver(&self, object: u32) -> bool {
        self.node_identity_receiver(object) || self.frame_contains_node(object).is_some()
    }

    pub(super) fn has_child_nodes(&mut self, object: u32) -> Result<Value, String> {
        self.native_node_access(object).map_err(|(_, message)| message)?;
        self.state.work(1)?;
        let has_children = if let Some((owner, root)) = self.frame_contains_node(object) {
            !self.contains_child_document(owner)?.nodes[root].children.is_empty()
        } else if let Some(children) = self.inert_children(object) {
            !children.is_empty()
        } else if self.attr_receiver(object) || self.template_children_parked(object) {
            // Attr has no children. Loaded template contents have a separate fragment.
            false
        } else {
            let root = if object == DOCUMENT { 0 } else { node_index(object).ok_or("Unknown native child topology.")? };
            self.check_iframe_child_topology(root)?;
            !self.doc.nodes[root].children.is_empty()
        };
        Ok(Value::Bool(has_children))
    }

    pub(super) fn canonical_node_value(&mut self, object: u32) -> Result<Value, String> {
        self.native_node_access(object).map_err(|(_, message)| message)?;
        if self.attr_receiver(object) { return self.attr_get(object, "value"); }
        let Some(data) = self.character_data_source(object) else { return Ok(Value::Null); };
        let bytes = data.logical_bytes();
        if bytes > self.state.limits.host.string_bytes { return Err("Node value exceeds the host string allowance.".into()); }
        self.state.copies(bytes)?;
        Self::dom_string_copy(self.character_data_source(object).unwrap())
    }

    pub(super) fn document_node_get(&mut self,property:&str)->Result<Option<Value>,String> {
        if !document_node_property(property) {return Ok(None);}
        Ok(Some(match property {
            "nodeType"=>Value::Number(9.0),
            "nodeName"=>return self.string("#document").map(Some),
            "isConnected"=>Value::Bool(true),
            "firstChild"|"lastChild"=>{
                self.state.rebuild(self.doc)?;
                let root=self.doc.nodes.first().ok_or("Main Document root is unavailable.")?;
                let child=if property=="firstChild" {root.children.first()}else{root.children.last()};
                child.map_or(Value::Null,|&node|Value::Host(node_handle(node)))
            }
            _=>Value::Null,
        }))
    }

    pub(super) fn attr_element_receiver(&self, object: u32) -> bool {
        node_index(object).is_some_and(|node| self.dom_accessible(node)
            && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }))
    }

    pub(super) fn html_inner_text_receiver(&self, object: u32) -> bool {
        self.attr_element_receiver(object) && node_index(object)
            .is_some_and(|node| self.doc.nodes[node].namespace == crate::html::Namespace::Html)
    }

    pub(in crate::scripting) fn element_naming_error(&self, node: usize) -> String {
        let parent = self.state.tree.parents[node];
        let grandparent = parent.and_then(|index| self.state.tree.parents[index]);
        let name = |index: Option<usize>| index.filter(|&index| index != 0)
            .map_or("none", |index| prefix(tag(self.doc, index), 48));
        format!(
            "Element naming requires known namespace provenance. Receiver tag={}, namespace=unknown parser context, owner=main document, parent={}, grandparent={}.",
            name(Some(node)), name(parent), name(grandparent)
        )
    }

    pub(in crate::scripting) fn html_tab_index(&mut self, node: usize) -> Result<i32, String> {
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { return Err("tabIndex requires an HTML Element.".into()); };
        if self.doc.nodes[node].namespace != crate::html::Namespace::Html {
            return Err("tabIndex for unsupported foreign parser contexts is unavailable.".into());
        }
        self.state.work(attrs.len())?;
        self.state.copies(attrs.iter().map(|attr| attr.name.bytes() + if attr.name.html_is("tabindex") { attr.value.len() } else { 0 }).sum())?;
        if let Some(value) = self.doc.attr(node, "tabindex").and_then(forms::parse_tab_index) { return Ok(value); }
        if matches!(tag(self.doc, node), "a" | "area" | "button" | "frame" | "iframe" | "input" | "object" | "select" | "textarea") { return Ok(0); }
        if tag(self.doc, node) == "summary" {
            if let Some(parent) = self.state.tree.parents[node].filter(|&parent| tag(self.doc, parent) == "details") {
                match self.doc.nodes[parent].namespace {
                    crate::html::Namespace::Html => {}
                    // Only the HTML element gives SUMMARY its focusable default.
                    crate::html::Namespace::Svg | crate::html::Namespace::Other => return Ok(-1),
                    _ => return Err("tabIndex summary default has an unknown parent namespace.".into()),
                }
                for &child in &self.doc.nodes[parent].children {
                    self.state.work(1)?;
                    if tag(self.doc, child) == "summary" {
                        match self.doc.nodes[child].namespace {
                            crate::html::Namespace::Html => {}
                            crate::html::Namespace::Svg | crate::html::Namespace::Other => continue,
                            _ => return Err("tabIndex summary default has an unknown sibling namespace.".into()),
                        }
                        return Ok(if child == node { 0 } else { -1 });
                    }
                }
            }
        }
        Ok(-1)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn unavailable_offset(&self, node: usize, property: &str) -> String {
        let class = match tag(self.doc, node) {
            "html" => "html", "head" => "head", "div" => "div", "span" => "span",
            "input" => "input", "textarea" => "textarea", "button" => "button", "a" => "anchor",
            _ => "other",
        };
        format!("Element property {property:?} requires measured offset geometry. Receiver node={node}; class={class}; connected={}; created={}; geometry-attached={}. No coordinate was fabricated.",
            self.state.dom.connected[node], self.state.dom.created.contains(&node), self.state.geometry.is_some())
    }

    #[cold]
    #[inline(never)]
    fn unavailable_scroll(&self, node:usize, property:&str) -> String {
        format!("Element property {property:?} requires measured scrolling-area geometry. Receiver node={node}; tag={}; connected={}; created={}; geometry-attached={}. No extent was fabricated.",
            tag(self.doc,node),self.state.dom.connected[node],self.state.dom.created.contains(&node),self.state.geometry.is_some())
    }

    pub(super) fn doctype_receiver(&self,object:u32)->bool{
        self.inert_node_type(object)==Some(10)||node_index(object).is_some_and(|node|self.dom_accessible(node)&&matches!(self.doc.nodes[node].kind,NodeKind::DocumentType(_)))
    }
    pub(super) fn namespace_receiver(&self, object: u32) -> bool {
        object == DOCUMENT
            || self.inert_node_type(object).is_some()
            || self.attr_receiver(object)
            || node_index(object).is_some_and(|node| self.dom_accessible(node))
            || self.frame_node_constant_readonly(object)
    }

    pub(super) fn is_default_namespace(&mut self,object:u32,args:&[Value])->Result<Value,String>{self.native_is_default_namespace(object,args)}

    pub(super) fn dom_accessible(&self, node: usize) -> bool {
        if node == 0 || node >= self.doc.nodes.len() || self.inert_adopted_node(node_handle(node)) {
            return false;
        }
        if self.state.tree.active.get(node).copied().unwrap_or(false)
                || self.state.detached_nodes.contains(&node)
                || self.state.detached_images.contains(&node)
                || self.state.dom.created.contains(&node) { return true; }
        // A raw-text child retains its Text identity when the sheet or script
        // connects. Its containing resource still owns all content mutations.
        if matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_))
            && self.state.dom.connected.get(node)==Some(&true)
            && (self.accessible_iframe_text(node) || self.state.tree.parents.get(node).copied().flatten().is_some_and(|parent|
                tag(self.doc,parent)=="script" || self.created_html_style(parent)
                    || self.doc.scripting_enabled && tag(self.doc,parent)=="noscript"
                        && self.doc.nodes[parent].namespace==crate::html::Namespace::Html)) {
            return true;
        }
        if !self.state.dirty || self.state.dom.connected.get(node) != Some(&true) { return false; }
        // Mutation commits current parents/connection state before rebuilding
        // lookup caches. A reinserted parsed subtree remains a genuine Node in
        // that interval; prove its actual non-inert ancestry without changing
        // state or accepting an arbitrary in-range handle.
        let mut current = node;
        for _ in 0..self.doc.nodes.len() {
            if current == 0 { return true; }
            let name = tag(self.doc, current);
            if self.doc.inert_children(current)
                && (current != node || !exposes_query_host(name, self.doc.nodes[current].namespace)) {
                return false;
            }
            let Some(parent) = self.state.tree.parents.get(current).copied().flatten() else { return false; };
            let Some(parent_node) = self.doc.nodes.get(parent) else { return false; };
            if !parent_node.children.contains(&current) { return false; }
            current = parent;
        }
        false
    }

    pub(super) fn dom_node(&mut self, handle: u32) -> Result<usize, String> {
        self.state.rebuild(self.doc)?;
        node_index(handle)
            .filter(|&node| self.dom_accessible(node))
            .ok_or_else(|| "DOM node is inert or unavailable in this subset.".into())
    }

    pub(super) fn dom_stylesheet(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry|
            entry.namespace == crate::html::Namespace::Html
                && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "link"))
    }

    // Inert hosts always keep their contents apart from their child list.
    pub(super) fn template_children_parked(&self, object: u32) -> bool {
        self.inert_node_type(object).is_none()
            && node_index(object).is_some_and(|node| self.doc.parked_template(node))
    }

    /// Give a parsed host its own child list before its first tree change. The
    /// content fragment takes over the parser's records first, so a refusal here
    /// or later leaves the same contents and the same empty child list.
    pub(super) fn own_template_children(&mut self, node: usize) -> Result<(), String> {
        if !self.doc.parked_template(node) { return Ok(()); }
        self.state.work(self.doc.nodes[node].children.len().saturating_add(1))?;
        self.doc.ordinary_templates.try_reserve(1).map_err(|_| "Cannot reserve template child ownership.")?;
        if !self.doc.nodes[node].children.is_empty() {
            self.template_content(node_handle(node))?;
            self.doc.nodes[node].children.clear();
            self.state.dirty = true;
        }
        self.doc.ordinary_templates.insert(node);
        self.state.rebuild(self.doc)
    }

    pub(super) fn created_html_style(&self, node: usize) -> bool {
        self.state.dom.created.contains(&node) && self.doc.nodes.get(node).is_some_and(|entry|
            entry.namespace == crate::html::Namespace::Html
                && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "style"))
    }

    fn inert_created_video(&self, node: usize) -> bool {
        self.state.dom.created.contains(&node)
            && !self.state.dom.connected.get(node).copied().unwrap_or(false)
            && self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && self.doc.nodes[node].children.is_empty()
            && self.doc.attr(node, "src").is_none()
            && self.doc.attr(node, "poster").is_none()
    }

    fn movable_idle_bound_video(&self, node: usize) -> bool {
        self.state.dom.created.contains(&node)
            && self.state.dom.connected.get(node).copied().unwrap_or(false)
            && self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && self.doc.nodes[node].children.is_empty()
            && self.doc.attr(node, "src").is_none()
            && self.doc.attr(node, "poster").is_none()
            && self.state.media_changes.pending.is_none()
            && self.state.embedded_video.as_ref().is_some_and(|video| {
                video.node == node && video.current_src.is_empty()
                    && video.ready == 0 && video.network == 0
                    && video.paused && !video.playing && !video.load_pending
                    && !video.frame_ready && video.error_code.is_none()
                    && !video.retired.load(std::sync::atomic::Ordering::Relaxed)
            })
    }

    pub(super) fn style_text_attribute(&self, object: u32, property: &str) -> bool {
        matches!(property, "type" | "media") && node_index(object).is_some_and(|node|self.created_html_style(node))
    }

    pub(super) fn dom_script(&self, node: usize) -> bool {
        html_script_element(self.doc, node) && self.state.dom.created.contains(&node)
    }

    pub(super) fn supports_script_preparation(&self, node: usize) -> bool {
        self.dom_script(node) || self.state.dom.retriable_parser_scripts.contains(&node)
    }

    pub(super) fn dom_method(&self, object: u32, property: &str) -> Option<&'static str> {
        if self.fragment_receiver(object) {return match property {
            "appendChild"=>Some("appendChild"),"insertBefore"=>Some("insertBefore"),
            "replaceChild"=>Some("replaceChild"),"removeChild"=>Some("removeChild"),_=>None,
        };}
        if object==DOCUMENT {match property {"createAttribute"=>return Some("createAttribute"),"createAttributeNS"=>return Some("createAttributeNS"),_=>{}}}
        if self.namespace_receiver(object) {
            match property {
                "isDefaultNamespace" => return Some("isDefaultNamespace"),
                "compareDocumentPosition" => return Some("compareDocumentPosition"),
                _ => {}
            }
        }
        let node = node_index(object).filter(|&node| node < self.doc.nodes.len())?;
        match property {
            "getBoundingClientRect" if self.class_list_element_receiver(object) => Some("getBoundingClientRect"),
            "scrollIntoView" if self.class_list_element_receiver(object) => Some("scrollIntoView"),
            "scrollTo" | "scrollBy" if self.class_list_element_receiver(object) => Some(if property == "scrollTo" { "scrollTo" } else { "scrollBy" }),
            "getAttributeNode" if self.attr_element_receiver(object) => Some("getAttributeNode"),
            "hasAttributes" if self.attr_element_receiver(object) => Some("hasAttributes"),
            "getAttributeNodeNS" if self.attr_element_receiver(object) => Some("getAttributeNodeNS"),
            "getAttributeNS" if self.attr_element_receiver(object) => Some("getAttributeNS"),
            "setAttributeNS" if self.attr_element_receiver(object) => Some("setAttributeNS"),
            "removeAttributeNS" if self.attr_element_receiver(object) => Some("removeAttributeNS"),
            "removeAttributeNode" if self.attr_element_receiver(object) => Some("removeAttributeNode"),
            "setAttributeNode" if self.attr_element_receiver(object) => Some("setAttributeNode"),
            "setAttributeNodeNS" if self.attr_element_receiver(object) => Some("setAttributeNodeNS"),
            "appendChild" => Some("appendChild"),
            "insertBefore" => Some("insertBefore"),
            "replaceChild" => Some("replaceChild"),
            "removeChild" => Some("removeChild"),
            "focus" | "blur" if matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) => {
                Some(if property == "focus" { "focus" } else { "blur" })
            }
            _ => None,
        }
    }

    pub(super) fn dom_readonly(&self, object: u32, property: &str) -> bool {
        if object==DOCUMENT && document_node_property(property) {return true;}
        if property=="length" && self.comment_receiver(object) {return true;}
        if property=="childNodes" {return object==DOCUMENT || node_index(object).is_some_and(|node|self.dom_accessible(node));}
        if property == "attributes" { return self.class_list_element_receiver(object); }
        if property == "origin" && node_index(object).is_some_and(|node|
            self.dom_accessible(node) && self.anchor_url_property(node, property)) { return true; }
        if matches!(property,"localName"|"prefix"|"namespaceURI") {
            return self.attr_element_receiver(object) && node_index(object).is_some_and(|node|
                self.doc.nodes[node].namespace.element_uri().is_some());
        }
        if matches!(property, "offsetLeft" | "offsetTop" | "offsetWidth" | "offsetHeight" | "scrollWidth" | "scrollHeight") {
            return node_index(object).is_some_and(|node| self.dom_accessible(node)
                && self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }));
        }
        if node_constant(property).is_some() {
            return object == DOCUMENT
                || node_index(object).is_some_and(|node| self.dom_accessible(node))
                || self.frame_node_constant_readonly(object);
        }
        node_index(object).is_some() && common_node_property(property)
    }

    pub(super) fn dom_string_setter(&self, object: u32, property: &str) -> bool {
        if property == "innerHTML" { return self.attr_element_receiver(object); }
        if property == "innerText" { return self.html_inner_text_receiver(object); }
        let Some(node) = node_index(object).filter(|&node| node < self.doc.nodes.len()) else {
            return false;
        };
        if property=="charset" && self.resource_charset_element(node) {return true;}
        if self.html_text_reflection(node,property).is_some() {return true;}
        if property != "origin" && self.anchor_url_property(node, property) { return true; }
        self.supports_script_preparation(node)
            && script_attribute(property).is_some_and(|name| !boolean_script_attribute(name))
            || self.dom_stylesheet(node)
                && script_stylesheets::link_attribute(property)
                    .is_some_and(|name| name != "disabled")
            || matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) && property == "data"
            || self.comment_receiver(object) && matches!(property,"data"|"nodeValue"|"textContent")
    }

    pub(super) fn dom_validate_call(
        &self,
        object: u32,
        method: &str,
        args: &[Value],
    ) -> Result<(), (&'static str, String)> {
        if self.doctype_receiver(object)&&matches!(method,"appendChild"|"insertBefore"|"replaceChild"|"removeChild"){
            return Err(if method=="removeChild"{("NotFoundError","A DocumentType has no children.".into())}else{("HierarchyRequestError","A DocumentType cannot contain children.".into())});
        }
        if method==script_inert_documents::CREATE_DOCTYPE {
            let invalid=match args.first(){Some(Value::String(s))=>s.encode_utf16().any(|u|matches!(u,0|0x09|0x0a|0x0c|0x0d|0x20|0x3e)),Some(Value::StringUnits(s))=>s.iter().any(|u|matches!(*u,0|0x09|0x0a|0x0c|0x0d|0x20|0x3e)),_=>false};
            if invalid{return Err(("InvalidCharacterError","Invalid doctype name.".into()));}
        }
        if object==DOCUMENT&&method=="createElement"{if let Some(name)=args.first(){if !super::script_attribute_names::valid_element_local_name_dom(super::script_attribute_names::converted_name(name)?){return Err(("InvalidCharacterError","Invalid element local name.".into()));}}}
        if object==DOCUMENT && method=="createAttribute" {
            if let Some(Value::String(name))=args.first() {if !super::script_attribute_names::valid_attribute_name(name) {return Err(("InvalidCharacterError","Invalid attribute local name.".into()));}}
        }
        if object==DOCUMENT && method=="createAttributeNS" {
            if let (Some(namespace),Some(Value::String(name)))=(args.first(),args.get(1)) {
                super::script_attribute_names::validate_namespace_value(namespace,name)?;
            }
        }
        if (object == DOCUMENT || self.inert_document(object)) && method=="createElementNS" {
            if let(Some(namespace),Some(name))=(args.first(),args.get(1)){super::script_attribute_names::validate_element_namespace_dom(namespace,super::script_attribute_names::converted_name(name)?)?;}
        }
        if matches!(method,"setAttributeNode"|"setAttributeNodeNS") && node_index(object).is_some() {return self.validate_attr_attachment(object,args);}
        if method == "replaceChild" && node_index(object).is_some() {
            return self.validate_replace_child(object, args);
        }
        if method=="setAttribute"&&node_index(object).is_some(){if let Some(name)=args.first(){if !super::script_attribute_names::valid_attribute_name_dom(super::script_attribute_names::converted_name(name)?){return Err(("InvalidCharacterError","Invalid attribute local name.".into()));}}}
        if method == "setAttributeNS" && self.attribute_names_receiver(object) {
            if let (Some(namespace),Some(name))=(args.first(),args.get(1)){super::script_attribute_names::validate_namespace_dom(namespace,super::script_attribute_names::converted_name(name)?)?;}
        }
        if method == "compareDocumentPosition" {
            if !matches!(args.first(), Some(Value::Host(other)) if self.namespace_receiver(*other)) {
                return Err(("TypeError", "compareDocumentPosition requires a Node argument.".into()));
            }
        }
        if method == "removeAttributeNode" && node_index(object).is_some() {
            return self.validate_attr_removal(object, args);
        }
        if node_index(object).is_some()
            && matches!(method, "appendChild" | "insertBefore" | "removeChild")
        {
            if method!="removeChild"{if let Some(Value::Host(source))=args.first(){if self.inert_node_type(*source).is_some_and(|kind|kind!=11){return self.validate_inert_direct_insertion(object,*source,method,args);}}}
            if let (true, Some(Value::Host(handle))) = (method != "removeChild", args.first()) {
                if let Some(template) = self.checked_inert_fragment(*handle) {
                    return self.validate_inert_fragment_insertion(object, template, method, args);
                }
            }
            if method!="removeChild"&&args.first().is_some_and(|value|matches!(value,Value::Host(handle) if self.doctype_receiver(*handle))) {
                return Err(("HierarchyRequestError","DocumentType requires a Document parent.".into()));
            }
            if !matches!(args.first(), Some(Value::Host(handle)) if node_index(*handle).is_some()) {
                return Err(("TypeError", format!("{method} requires a DOM node.")));
            }
            if method == "insertBefore"
                && !matches!(
                    args.get(1),
                    Some(Value::Null | Value::Undefined) | Some(Value::Host(_))
                )
            {
                return Err((
                    "TypeError",
                    "insertBefore requires a node or null reference.".into(),
                ));
            }
            // Removal has its own simple precondition. Pre-insertion checks the
            // parent, then an inclusive ancestor, then the reference child.
            if let (true, Some(parent), Some(Value::Host(handle))) = (method != "removeChild", node_index(object), args.first()) {
                self.validate_pre_insertion(parent, *handle, args.get(1).filter(|_| method == "insertBefore"))?;
            }
            if method=="removeChild" {
                if let (Some(parent),Some(Value::Host(handle)))=(node_index(object).and_then(|id|self.doc.nodes.get(id)),args.first()) {
                    if node_index(*handle).is_some_and(|child|child<self.doc.nodes.len() && !parent.children.contains(&child)) {
                        return Err(("NotFoundError","The node is not a child of this parent.".into()));
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_pre_insertion(&self, parent: usize, incoming: u32, reference: Option<&Value>) -> Result<(), (&'static str, String)> {
        if !self.doc.nodes.get(parent).is_some_and(|node| matches!(node.kind, NodeKind::Element { .. } | NodeKind::DocumentFragment)) {
            return Err(("HierarchyRequestError", "This Node cannot contain children.".into()));
        }
        let mut ancestor = Some(parent);
        for _ in 0..=MAX_DOM_DEPTH {
            let Some(node) = ancestor else { break; };
            if node_index(incoming) == Some(node) {
                return Err(("HierarchyRequestError", "Insertion would create a DOM cycle.".into()));
            }
            ancestor = self.state.tree.parents.get(node).copied().flatten();
        }
        if let Some(Value::Host(reference)) = reference {
            if node_index(*reference).is_none_or(|child| !self.doc.dom_children(parent).contains(&child)) {
                return Err(("NotFoundError", "The reference node is not a child of this parent.".into()));
            }
        }
        Ok(())
    }

    fn validate_inert_fragment_insertion(
        &self,
        object: u32,
        template: Option<u32>,
        method: &str,
        args: &[Value],
    ) -> Result<(), (&'static str, String)> {
        let parent = node_index(object).filter(|&node| self.dom_accessible(node))
            .ok_or_else(|| ("TypeError", "Fragment destination is unavailable.".into()))?;
        if !matches!(self.doc.nodes[parent].kind, NodeKind::Element { .. } | NodeKind::DocumentFragment) {
            return Err(("HierarchyRequestError", "This Node cannot contain children.".into()));
        }
        if let Some(host) = template.and_then(node_index) {
            let mut ancestor = Some(parent);
            for _ in 0..=MAX_DOM_DEPTH {
                let Some(node) = ancestor else { break; };
                if node == host {
                    return Err(("HierarchyRequestError", "Fragment insertion would create a DOM cycle.".into()));
                }
                ancestor = self.state.tree.parents[node];
            }
        }
        if method == "insertBefore" {
            match args.get(1) {
                Some(Value::Null | Value::Undefined) => {}
                Some(Value::Host(reference)) if *reference == DOCUMENT || self.inert_node_type(*reference).is_some()
                    || node_index(*reference).is_some() => {
                    if !node_index(*reference).is_some_and(|node|
                        self.dom_accessible(node) && self.state.tree.parents[node] == Some(parent))
                    {
                        return Err(("NotFoundError", "The reference node is not a child of this parent.".into()));
                    }
                }
                _ => return Err(("TypeError", "insertBefore requires a node or null reference.".into())),
            }
        }
        // A fragment can have changed since its native slots were reserved.
        // Reuse the direct sink's current subtree/activation validation before
        // the host transaction, so refusal is typed and publishes no prefix.
        if let Some(Value::Host(source))=args.first(){
            let children=self.inert_children(*source).ok_or(("NotSupportedError","Inert fragment source is unavailable.".into()))?;
            for &child in children{self.validate_inert_direct_insertion(object,child,method,args)?;}
        }
        Ok(())
    }

    pub(super) fn dom_has(&mut self, object: u32, property: &str) -> Result<Option<bool>, String> {
        if property=="innerText" && self.html_inner_text_receiver(object) {self.state.work(1)?;return Ok(Some(true));}
        if self.doctype_receiver(object)&&matches!(property,"name"|"publicId"|"systemId"|"nodeValue"|"textContent"){self.state.work(1)?;return Ok(Some(true));}
        if self.fragment_receiver(object) && matches!(property,"nodeValue"|"textContent") {self.state.work(1)?;return Ok(Some(true));}
        if self.fragment_receiver(object) {self.state.work(1)?;return Ok(Some(common_node_property(property)||property=="childNodes"||self.dom_method(object,property).is_some()));}
        if property=="childNodes" && node_index(object).is_some() {self.dom_node(object)?;return Ok(Some(true));}
        if property=="controls"&&self.media_interface_receiver(object) {self.node(object)?;return Ok(Some(true));}
        if self.media_element_receiver(object) {if let Some(value)=self.media_element_has(object,property)? {return Ok(Some(value));}}
        let Some(node) = node_index(object) else {
            return Ok(None);
        };
        let node = self.dom_node(node_handle(node))?;
        if property=="charset" && self.resource_charset_element(node) {return Ok(Some(true));}
        if matches!(property, "loading" | "decoding" | "fetchPriority")
            && self.html_text_reflection(node, property).is_some() {
            return Ok(Some(true));
        }
        if self.anchor_url_property(node, property) { return Ok(Some(true)); }
        if self.style_text_attribute(object, property) { return Ok(Some(true)); }
        if property=="src"&&tag(self.doc,node)=="script"&&self.doc.nodes[node].namespace==crate::html::Namespace::Html {return Ok(Some(true));}
        if property=="href"&&tag(self.doc,node)=="link"&&self.doc.nodes[node].namespace==crate::html::Namespace::Html {return Ok(Some(true));}
        if matches!(property,"dir"|"lang"|"align"|"useMap") {
            if self.doc.nodes[node].namespace==crate::html::Namespace::UnknownForeign {return Err("HTML reflection requires a known namespace context.".into());}
            return Ok(Some(self.html_text_reflection(node,property).is_some()));
        }
        if property == "getBoundingClientRect" { return Ok(Some(self.class_list_element_receiver(object))); }
        if property == "attributes" {
            if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { return Ok(Some(false)); }
            if !matches!(self.doc.nodes[node].namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg) { return Err("Attribute map requires known namespace provenance.".into()); }
            return Ok(Some(true));
        }
        if matches!(property,"localName"|"prefix"|"namespaceURI") {
            if matches!(self.doc.nodes[node].kind,NodeKind::Element {..}) && self.doc.nodes[node].namespace.element_uri().is_none() {
                return Err(self.element_naming_error(node));
            }
            return Ok(Some(matches!(self.doc.nodes[node].kind,NodeKind::Element {..})));
        }
        if property == "classList" { return Ok(Some(matches!(self.doc.nodes[node].kind,NodeKind::Element {..}))); }
        if property=="srcdoc" {
            if self.doc.nodes[node].namespace==crate::html::Namespace::UnknownForeign {return Err("srcdoc requires known namespace provenance.".into());}
            return Ok(Some(self.iframe_srcdoc_property(node)));
        }
        if node_constant(property).is_some() { return Ok(Some(true)); }
        if matches!(property, "tabIndex" | "offsetLeft" | "offsetTop" | "offsetWidth" | "offsetHeight" | "scrollWidth" | "scrollHeight") && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
            if self.doc.nodes[node].namespace != crate::html::Namespace::Html {
                return Err("tabIndex for unsupported foreign parser contexts is unavailable.".into());
            }
            return Ok(Some(true));
        }
        if self.frame_content(node, property).is_some() { return Ok(Some(true)); }
        if self.dom_stylesheet(node)
            && (script_stylesheets::link_attribute(property).is_some()
                || matches!(property, "onload" | "onerror"))
        {
            return Ok(Some(true));
        }
        if matches!(property, "vspace" | "hspace") {
            if self.doc.nodes[node].namespace == crate::html::Namespace::UnknownForeign {
                return Err("Spacing lookup requires a known namespace context.".into());
            }
            return Ok(Some(self.html_spacing_property(node, property)));
        }
        if property == "border" {
            if self.doc.nodes[node].namespace == crate::html::Namespace::UnknownForeign {
                return Err("Border lookup requires a known namespace context.".into());
            }
            return Ok(Some(self.html_border_property(node)));
        }
        if property == "isMap" {
            if self.doc.nodes[node].namespace == crate::html::Namespace::UnknownForeign {
                return Err("Image-map reflection requires a known namespace context.".into());
            }
            return Ok(Some(self.html_image_map_property(node)));
        }
        if matches!(property, "innerHTML" | "outerHTML") && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { return Ok(Some(true)); }
        if common_node_property(property) || self.dom_method(object, property).is_some() {
            return Ok(Some(true));
        }
        if self.doc.nodes[node].kind.character_data().is_some() {
            return Ok(Some(matches!(
                property,
                "data" | "nodeValue" | "textContent" | "length"
            )));
        }
        if tag(self.doc, node) == "script" && matches!(property, "nonce" | "text" | "textContent") {
            return Ok(Some(true));
        }
        if self.supports_script_preparation(node)
            && (script_attribute(property).is_some()
                || matches!(property, "text" | "textContent" | "onload" | "onerror"))
        {
            return Ok(Some(true));
        }
        Ok(None)
    }

    pub(super) fn dom_get(&mut self, object: u32, property: &str) -> Result<Option<Value>, String> {
        if self.fragment_receiver(object) {
            if property=="nodeValue" {self.state.work(1)?;return Ok(Some(Value::Null));}
            if property=="textContent" {let node=self.dom_node(object)?;return self.text_content(node).map(|value|Some(Self::dom_string_owned(value)));}
            if !common_node_property(property) && property!="childNodes" {self.state.work(1)?;return Ok(Some(Value::Undefined));}
        }
        if property=="childNodes" && node_index(object).is_some() {return self.create_child_list(object).map(Some);}
        if property=="controls"&&self.media_interface_receiver(object) {return self.media_element_get(object,property);}
        if self.media_element_receiver(object) {if let Some(value)=self.media_element_get(object,property)? {return Ok(Some(value));}}
        if node_index(object).is_none() {
            return Ok(None);
        }
        let node = self.dom_node(object)?;
        // Tree walkers repeatedly read these properties from the same set of
        // Node interfaces. The checked node identity is sufficient to select
        // them before testing unrelated element properties.
        if common_node_property(property) {
            return Ok(Some(match property {
                "nodeType" => Value::Number(match self.doc.nodes[node].kind {
                    NodeKind::Text(_) => 3.0,
                    NodeKind::Cdata(_) => 4.0,
                    NodeKind::ProcessingInstruction { .. } => 7.0,
                    NodeKind::Comment(_) => 8.0,
                    NodeKind::DocumentType(_) => 10.0,
                    NodeKind::DocumentFragment => 11.0,
                    _ => 1.0,
                }),
                "nodeName" => {
                    let name = match &self.doc.nodes[node].kind {
                        NodeKind::ProcessingInstruction { target, .. } => {
                            self.state.copies(target.len())?;
                            return Ok(Some(Value::String(target.into())));
                        }
                        NodeKind::DocumentType(data) => {
                            return Self::dom_string_value(self.state, &data.name).map(Some);
                        }
                        NodeKind::DocumentFragment => "#document-fragment",
                        NodeKind::Text(_) => "#text",
                        NodeKind::Cdata(_) => "#cdata-section",
                        NodeKind::Comment(_) => "#comment",
                        _ => return self.string(&element_node_name(self.doc, node)).map(Some),
                    };
                    return self.string(name).map(Some);
                }
                "ownerDocument" => Value::Host(DOCUMENT),
                "isConnected" => Value::Bool(self.state.dom.connected[node]),
                "parentNode" => return self.element_parent(node, true).map(Some),
                "parentElement" => return self.element_parent(node, false).map(Some),
                "firstChild" | "lastChild" => {
                    self.check_iframe_child_topology(node)?;
                    let children = &self.doc.nodes[node].children;
                    let mut child = None;
                    if property == "firstChild" {
                        for &candidate in children {
                            self.state.work(1)?;
                            if self.dom_accessible(candidate) { child = Some(candidate); break; }
                        }
                    } else {
                        for &candidate in children.iter().rev() {
                            self.state.work(1)?;
                            if self.dom_accessible(candidate) { child = Some(candidate); break; }
                        }
                    }
                    child.map_or(Value::Null, |child| Value::Host(node_handle(child)))
                }
                _ => {
                    let mut found = None;
                    if let Some(parent) = self.state.tree.parents[node] {
                        let siblings = &self.doc.nodes[parent].children;
                        self.state.work(1)?;
                        let slot = self.state.tree.sibling_slots.get(node).copied();
                        let index = if slot.is_some_and(|slot| siblings.get(slot) == Some(&node)) {
                            slot
                        } else {
                            // Checked detached-tree updates can publish a
                            // parent before the complete index is rebuilt.
                            self.state.work(siblings.len())?;
                            siblings.iter().position(|&child| child == node)
                        };
                        if let Some(index) = index {
                            let forward = property == "nextSibling";
                            let count = if forward { siblings.len() - index - 1 } else { index };
                            for distance in 1..=count {
                                self.state.work(1)?;
                                let sibling = siblings[if forward { index + distance } else { index - distance }];
                                if self.dom_accessible(sibling) {
                                    found = Some(sibling);
                                    break;
                                }
                            }
                        }
                    }
                    found.map_or(Value::Null, |child| Value::Host(node_handle(child)))
                }
            }));
        }
        if property=="innerText" && self.html_inner_text_receiver(object) {
            return self.text_content(node).map(|text|Some(Self::dom_string_owned(text)));
        }
        if element_names::property(property)&&matches!(self.doc.nodes[node].kind,NodeKind::Element{..}){return self.element_name_get(node,property).map(Some);}
        if let NodeKind::DocumentType(data)=&self.doc.nodes[node].kind {
            let text=match property {"name"=>Some(&data.name),"publicId"=>Some(&data.public_id),"systemId"=>Some(&data.system_id),_=>None};
            if let Some(text)=text{return Self::dom_string_value(self.state,text).map(Some);}
            if matches!(property,"nodeValue"|"textContent"){return Ok(Some(Value::Null));}
        }
        if property=="charset" && self.resource_charset_element(node) {return self.resource_charset_get(node).map(Some);}
        if self.anchor_url_property(node, property) { return self.anchor_url_get(node, property).map(Some); }
        if self.style_text_attribute(object, property) {
            let raw=self.doc.attr(node,property).unwrap_or("");
            if raw.len()>self.state.limits.host.string_bytes{return Err("Style attribute exceeds the configured string allowance.".into());}
            self.state.copies(raw.len())?;return Ok(Some(Value::String(raw.to_owned())));
        }
        if property=="src"&&tag(self.doc,node)=="script"&&self.doc.nodes[node].namespace==crate::html::Namespace::Html {return self.image_source(node).map(Some);}
        if property=="href"&&tag(self.doc,node)=="link"&&self.doc.nodes[node].namespace==crate::html::Namespace::Html {return self.reflected_url(node,"href").map(Some);}
        if matches!(property,"dir"|"lang"|"align"|"useMap")
            || matches!(property, "loading" | "decoding" | "fetchPriority")
                && self.html_text_reflection(node, property).is_some() {
            return self.html_text_reflection_get(node,property).map(Some);
        }
        if matches!(property, "innerHTML" | "outerHTML") && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
            return self.serialize_html(node, property == "outerHTML").map(Some);
        }
        if property == "attributes" {
            if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { return Ok(Some(Value::Undefined)); }
            if !matches!(self.doc.nodes[node].namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg) { return Err("Attribute map requires known namespace provenance.".into()); }
            return Ok(Some(Value::Host(script_named_map::handle(object))));
        }
        if matches!(property,"localName"|"prefix"|"namespaceURI") {
            if !matches!(self.doc.nodes[node].kind,NodeKind::Element {..}) {return Ok(Some(Value::Undefined));}
            let uri = self.doc.nodes[node].namespace.element_uri().ok_or_else(|| self.element_naming_error(node))?;
            return match property {
                "prefix"=>Ok(Some(Value::Null)),
                "namespaceURI"=>self.string(uri).map(Some),
                _=>{
                    let name=tag(self.doc,node);
                    if name.len()>self.state.limits.host.string_bytes {return Err("Element local name exceeds the host string bound.".into());}
                    self.state.copies(name.len())?;
                    Ok(Some(Value::String(name.to_owned())))
                },
            };
        }
        if property=="srcdoc" {return self.iframe_srcdoc_get(node).map(Some);}
        if matches!(property,"scrollWidth"|"scrollHeight") {
            if !matches!(self.doc.nodes[node].kind,NodeKind::Element {..})
                || self.doc.nodes[node].namespace != crate::html::Namespace::Html {
                return Err("Scroll dimensions require a known HTML Element.".into());
            }
            // A detached Element has no associated CSS layout box. Connected
            // extents require renderer measurements, never a client-size alias.
            if !self.state.dom.connected[node] { return Ok(Some(Value::Number(0.0))); }
            if matches!(property,"scrollWidth"|"scrollHeight") {
                if let Some(geometry)=&mut self.state.geometry {
                    let root=self.state.tree.document_element==Some(node);
                    return geometry.read(self.doc,self.forms,node,root,property,&mut self.state.host_work,&mut self.state.copy_work).map(|value|Some(Value::Number(value)));
                }
            }
            return Err(self.unavailable_scroll(node,property));
        }
        if property == "classList" {
            if !matches!(self.doc.nodes[node].kind,NodeKind::Element {..}) { return Ok(Some(Value::Undefined)); }
            if !matches!(self.doc.nodes[node].namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg) { return Err("Class token list requires known namespace provenance.".into()); }
            return Ok(Some(Value::Host(script_class_list::handle(object))));
        }
        if matches!(property, "vspace" | "hspace") {
            return self.html_spacing_get(node, property).map(Some);
        }
        if property == "border" { return self.html_border_get(node).map(Some); }
        if property == "isMap" { return self.html_image_map_get(node).map(Some); }
        if let Some(number) = node_constant(property) {
            return Ok(Some(Value::Number(f64::from(number))));
        }
        if property == "tabIndex" { return self.html_tab_index(node).map(|value| Some(Value::Number(f64::from(value)))); }
        if matches!(property, "offsetLeft" | "offsetTop") && !self.form_named_control(object, property) {
            let axis = if property == "offsetLeft" {crate::script_geometry::Axis::X} else {crate::script_geometry::Axis::Y};
            return self.html_offset(object, Offset::Coordinate(axis)).map(Some);
        }
        if let Some(value) = self.frame_content(node, property) { return Ok(Some(value)); }
        if let Some(value) = self.doc.nodes[node].kind.character_dom_string() {
            return Ok(Some(match property {
                "data" | "nodeValue" | "textContent" => {
                    Self::dom_string_value(self.state,value)?
                }
                "length" => {
                    self.state.copies(value.logical_bytes())?;
                    Value::Number(value.utf16_len() as f64)
                }
                _ => Value::Undefined,
            }));
        }
        if let Some(value) = self.stylesheet_get(node, property)? {
            return Ok(Some(value));
        }
        // Legacy script loaders inspect readyState from a load listener.
        // This interface has no such property. Keep Document.readyState separate.
        if property == "readyState" && html_script_element(self.doc, node) {
            return Ok(Some(Value::Undefined));
        }
        if tag(self.doc, node) == "script" && property == "nonce" {
            let nonce = self.doc.attr(node, "nonce").unwrap_or("").to_owned();
            return self.string(&nonce).map(Some);
        }
        if tag(self.doc, node) == "script" && matches!(property, "text" | "textContent") {
            return self.script_child_text(node).map(|text| Some(Self::dom_string_owned(text)));
        }
        if self.created_html_style(node) && matches!(property, "textContent" | "innerText") {
            return self
                .raw_child_text(node)
                .map(|text| Some(Value::String(text)));
        }
        if self.supports_script_preparation(node) {
            if let Some(name) = script_attribute(property) {
                return Ok(Some(if boolean_script_attribute(name) {
                    Value::Bool(
                        self.doc.attr(node, name).is_some()
                            || name == "async" && self.state.dom.force_async.contains(&node),
                    )
                } else if name == "src" {
                    self.image_source(node)?
                } else {
                    let value = self.doc.attr(node, name).unwrap_or("").to_owned();
                    self.string(&value)?
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn create_dom_node(&mut self,kind:NodeKind)->Result<Value,String>{let namespace=if matches!(kind,NodeKind::Element{..}){crate::html::Namespace::Html}else{crate::html::Namespace::None};self.create_dom_node_ns(kind,namespace)}
    pub(super) fn create_dom_node_ns(&mut self, kind: NodeKind,namespace:crate::html::Namespace) -> Result<Value, String> {
        self.state.rebuild(self.doc)?;
        if self.doc.nodes.len().saturating_add(self.state.blank_frame_nodes) >= self.state.node_limit {
            return Err("DOM appended-node limit reached (256 per document).".into());
        }
        let bytes = match &kind {
            NodeKind::Element {tag,id,href,attrs,expanded_name}=>tag.capacity()+id.as_ref().map_or(0,String::capacity)+href.as_ref().map_or(0,String::capacity)+attrs.capacity()*size_of::<crate::html::Attribute>()+attrs.iter().map(crate::html::Attribute::owned_bytes).sum::<usize>()+crate::html::element_names::owned_bytes(expanded_name),
            NodeKind::Text(text) | NodeKind::Cdata(text) | NodeKind::Comment(text) => text.capacity(),
            NodeKind::ProcessingInstruction { target, data } => target.capacity().saturating_add(data.capacity()),
            NodeKind::DocumentFragment => 0,
            NodeKind::DocumentType(data)=>data.capacity(),
        };
        let node = self.doc.nodes.len();
        let handle = u32::try_from(node).ok().and_then(|index|NODE_BASE.checked_add(index))
            .filter(|handle|*handle<STYLE_BASE).ok_or("DOM node identity space exhausted.")?;
        // Native state for a newly created textarea must exist before script
        // initialization reads value/defaultValue on the still-parentless node.
        let textarea = if namespace == crate::html::Namespace::Html
            && matches!(&kind, NodeKind::Element { tag, .. } if tag == "textarea") {
            if !matches!(&kind, NodeKind::Element { id: None, href: None, attrs, .. } if attrs.is_empty()) {
                return Err("Created native TEXTAREA requires bare initial attributes.".into());
            }
            self.state.work(self.forms.default_scan_work())?;
            script_text_content::deadline(self.state)?;
            Some(self.forms.prepare_created_textarea(node)?)
        } else { None };
        let native_bytes = textarea.as_ref().map_or(0, |plan| plan.retained_bytes);
        let bytes = bytes.checked_add(native_bytes).ok_or("DOM/native payload allowance overflow.")?;
        // Reserve every owner container before bytes or a native identity are published.
        let remaining = self.state.retained_limit.saturating_sub(self.state.retained);
        let available = remaining.checked_sub(bytes).ok_or_else(||format!(
            "DOM retained node/payload backing allowance exhausted ({remaining} bytes available; {bytes} payload bytes requested)."))?;
        let (node_growth, node_bytes) = self.prepare_main_nodes(1, available)?;
        let work = match &kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) | NodeKind::Comment(text) => text.used_bytes(),
            NodeKind::ProcessingInstruction { target, data } => target.len().saturating_add(data.used_bytes()),
            _ => bytes,
        };
        if textarea.is_some() { script_text_content::deadline(self.state)?; }
        self.state.replace_storage(0, bytes.checked_add(node_bytes).ok_or("DOM node/payload storage overflow.")?, work)?;
        self.commit_main_nodes(node_growth);
        if namespace==crate::html::Namespace::Html&&matches!(&kind, NodeKind::Element { tag, .. } if tag == "script") {
            self.state.dom.force_async.insert(node);
        }
        self.doc.nodes.push(Node {
            namespace,
            kind,
            children: Vec::new(),
        });
        self.state.dom.created.insert(node);
        self.state.detached_nodes.insert(node);
        self.state.tree.active.push(false);
        self.state.tree.parents.push(None);
        self.state.dom.connected.push(false);
        if let Some(plan) = textarea { plan.commit(self.forms); }
        Ok(Value::Host(handle))
    }

    // No mutation may invalidate a loaded resource, native form value, form
    // ownership, button caption or disabled fieldset's first-legend relation.
    pub(super) fn mutation_ancestors(&mut self, node: usize) -> Result<(), String> {
        self.checked_mutation_ancestors(node, false, None)
    }

    pub(super) fn passive_text_mutation_ancestors(&mut self, node: usize) -> Result<(), String> {
        self.checked_mutation_ancestors(node, true, None)
    }

    fn is_native_leaf_text(&self, child: usize) -> bool {
        let node = &self.doc.nodes[child];
        node.namespace == crate::html::Namespace::None
            && matches!(node.kind, NodeKind::Text(_))
            && node.children.is_empty()
    }

    // Direct main-document leaf Text uses the same metered passive-host
    // admission as character data. Other child kinds retain ordinary guards.
    pub(super) fn text_child_mutation_ancestors(&mut self, parent: usize, child: usize) -> Result<(), String> {
        if self.is_native_leaf_text(child) {
            self.passive_text_mutation_ancestors(parent)
        } else {
            self.mutation_ancestors(parent)
        }
    }

    fn script_text_child_mutation_ancestors(&mut self, parent: usize, child: usize) -> Result<(), String> {
        if self.state.dom.retriable_parser_scripts.contains(&parent)
            && self.is_native_leaf_text(child)
        {
            self.checked_mutation_ancestors(parent, true, Some(parent))
        } else {
            self.text_child_mutation_ancestors(parent, child)
        }
    }

    fn checked_mutation_ancestors(&mut self, node: usize, passive_text: bool, retry_script: Option<usize>) -> Result<(), String> {
        self.checked_replacement_ancestors(node,passive_text,retry_script,None)
    }

    pub(super) fn checked_replacement_ancestors(&mut self, node: usize, passive_text: bool,
        retry_script: Option<usize>, caption_owner: Option<usize>) -> Result<(), String> {
        // CharacterData edits to existing button Text do not replace control
        // children. A nested NOSCRIPT fallback still retains its inert guard.
        self.own_template_children(node)?;
        let button_text_data = passive_text && matches!(self.doc.nodes[node].kind, NodeKind::Text(_));
        let mut crossed_noscript = false;
        let mut current = Some(node);
        while let Some(index) = current {
            self.state.work(1)?;
            if self.forms.controls.contains_key(&index) && caption_owner != Some(index)
                && !(button_text_data && !crossed_noscript
                    && tag(self.doc, index) == "button")
                || tag(self.doc, index) == "input"
                || tag(self.doc, index) == "script"
                    && !self.dom_script(index) && retry_script != Some(index)
                || matches!(
                    tag(self.doc, index),
                    "title"
                        | "style"
                        | "iframe"
                        | "object"
                        | "select"
                        | "option"
                        | "textarea"
                        | "video" | "audio" | "source"
                )
                || tag(self.doc, index) == "optgroup" && self.doc.nodes[index].namespace != crate::html::Namespace::Html
                || tag(self.doc, index) == "noscript" && self.doc.scripting_enabled
                    && (!passive_text || !self.movable_noscript_host(index)?)
            {
                return Err("Changing native control contents or inert resource subtrees is not implemented.".into());
            }
            crossed_noscript |= tag(self.doc, index) == "noscript";
            current = self.state.tree.parents[index];
        }
        Ok(())
    }

    /// Only innerHTML opts in to traversal of an old bare LINK. Its separate
    /// precommit stylesheet-state check must pass before children are replaced.
    pub(super) fn mutation_subtree_for_fragment(&mut self, root: usize, bare_links: bool) -> Result<(Vec<usize>, usize), String> {
        self.checked_mutation_subtree(root, bare_links, false)
    }

    pub(super) fn mutation_subtree_with_styles(&mut self, root: usize) -> Result<(Vec<usize>, usize, Option<Policy>), String> {
        self.checked_mutation_subtree_with_metadata(root, false, true, true, false)
    }

    fn mutation_subtree_for_connected_move(&mut self, root: usize) -> Result<(Vec<usize>, usize, Option<Policy>), String> {
        self.checked_mutation_subtree_with_metadata(root, false, true, true, true)
    }

    // Moving the host does not interpret its raw fallback text. Actual fallback
    // elements remain subject to the resource boundary even if scripting changes.
    pub(super) fn movable_noscript_host(&mut self, node: usize) -> Result<bool, String> {
        let host = &self.doc.nodes[node];
        if host.namespace != crate::html::Namespace::Html || tag(self.doc, node) != "noscript" {
            return Ok(false);
        }
        self.state.work(host.children.len())?;
        Ok(host.children.iter().all(|&child| {
            let child = &self.doc.nodes[child];
            matches!(&child.kind, NodeKind::Text(_))
                && child.namespace == crate::html::Namespace::None
                && child.children.is_empty()
        }))
    }

    pub(super) fn checked_mutation_subtree(&mut self, root: usize, bare_links: bool, direct_style: bool) -> Result<(Vec<usize>, usize), String> {
        let (nodes, depth, _) = self.checked_mutation_subtree_with_metadata(root, bare_links, direct_style, false, false)?;
        Ok((nodes, depth))
    }

    fn checked_mutation_subtree_with_metadata(
        &mut self, root: usize, bare_links: bool, direct_style: bool, allow_referrer: bool,
        allow_idle_bound_video: bool,
    ) -> Result<(Vec<usize>, usize, Option<Policy>), String> {
        let mut nodes = Vec::new();
        let mut stack = vec![(root, 1usize)];
        let mut depth = 0;
        let mut referrer_policy = None;
        while let Some((node, level)) = stack.pop() {
            self.state.work(1)?;
            depth = depth.max(level);
            self.validate_svg_node(node)?;
            let blocked_noscript = tag(self.doc, node) == "noscript"
                && self.doc.scripting_enabled && !self.movable_noscript_host(node)?;
            if allow_referrer && tag(self.doc, node) == "meta" {
                let referrer = self.movable_referrer_meta(node)?;
                if !referrer && !self.movable_desktop_viewport_meta(node)?
                    && !self.movable_inert_origin_trial_meta(node)? {
                    return Err("DOM tree mutation of this metadata requires document processing.".into());
                }
                if referrer {
                    referrer_policy = self.referrer_meta_content_policy(node).or(referrer_policy);
                }
            }
            if !self.doc.nodes[node].children.is_empty() { self.own_template_children(node)?; }
            let name = tag(self.doc, node);
            if self.native_button(node) || self.fresh_button(node) {
                self.state.work(self.doc.nodes.len())?;
                let (work,copy) = forms::button_caption_work(self.doc,node)?;
                self.state.work(work)?;self.state.copies(copy)?;
                forms::validate_button_caption(self.doc,node)?;
            }
            let select_branch = self.owned_select_member(root, node);
            let owned_select = matches!(name, "select" | "option" | "optgroup") && select_branch;
            let select_hr = name == "hr" && self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && self.doc.nodes[node].children.is_empty()
                && self.state.tree.parents[node].is_some_and(|parent|tag(self.doc,parent)=="select"
                    && self.doc.nodes[parent].namespace==crate::html::Namespace::Html);
            if select_branch && matches!(&self.doc.nodes[node].kind, NodeKind::Element { .. })
                && !matches!(name, "select" | "option" | "optgroup") && !select_hr {
                return Err("Moving nonconventional select descendants or resources is not implemented.".into());
            }
            if forms::kind(self.doc, node).is_some() && !owned_select && !self.hidden_input(node) && !self.owned_fragment_text_input(node) && !self.owned_native_checkbox(node) && !self.owned_native_radio(node) && !self.owned_native_textarea(node) && !self.fresh_text_input(node) && !self.created_file_input(node) && !self.native_button(node) && !self.fresh_button(node)
                || matches!(
                    name,
                    "html"
                        | "head"
                        | "body"
                        | "fieldset"
                        | "legend"
                        | "title"
                        | "object"
                        | "embed"
                        | "base"
                        | "audio" | "source"
                )
                || name == "video" && !self.inert_created_video(node)
                    && !(allow_idle_bound_video && self.movable_idle_bound_video(node))
                // Native form ownership is staged by the existing subtree
                // transaction. Foreign hosts and explicit external form-ID
                // associations retain their separate guards below.
                || name == "form" && self.doc.nodes[node].namespace != crate::html::Namespace::Html
                || name=="template"&&!self.doc.is_template(node)
                || name == "meta" && !allow_referrer
                || name == "style" && !(direct_style && self.created_html_style(node))
                || (name=="option" || name=="optgroup" && self.doc.nodes[node].namespace!=crate::html::Namespace::Html) && !owned_select
                || blocked_noscript
                || name == "script" && !self.dom_script(node)
                || name == "link" && !self.dom_stylesheet(node)
                    && !(bare_links && script_stylesheets::bare_fragment_link(self.doc, node))
            {
                let frame = if name == "iframe" {
                    let source = match self.doc.attr(node, "src").map(str::trim) {
                        None => "absent",
                        Some("") => "empty",
                        Some("about:blank") => "blank",
                        Some(_) => "other",
                    };
                    format!(" Frame source={source}; srcdoc={}; sandbox={}; hidden={}; inline-style={}.",
                        self.doc.attr(node, "srcdoc").is_some(), self.doc.attr(node, "sandbox").is_some(),
                        self.doc.attr(node, "hidden").is_some(), self.doc.attr(node, "style").is_some())
                } else { String::new() };
                return Err(format!("DOM tree mutation of controls, loaded resources or structural roots is not implemented. Blocked node={node}; tag={:?}; connected={}; created={}.{frame}",
                    prefix(name, 64), self.state.dom.connected.get(node).copied().unwrap_or(false), self.state.dom.created.contains(&node)));
            }
            let frame = name == "iframe";
            let image = name == "img";
            if frame { self.validate_blank_frame(node)?; }
            if image { self.validate_plain_image(node)?; }
            if let Some(id)=self.doc.dom_attr(node,"id").filter(|id|!id.is_empty()) {
                if form_id_guards::used(self.doc,self.forms,self.state,[Some(id),None])? {
                    return Err("Moving an id used by an explicit form association is not implemented.".into());
                }
            }
            nodes.push(node);
            stack.extend(
                self.doc.nodes[node]
                    .children
                    .iter()
                    .rev()
                    .map(|&child| (child, level + 1)),
            );
        }
        Ok((nodes, depth, referrer_policy))
    }

    fn validate_replace_child(&self, object: u32, args: &[Value]) -> Result<(), (&'static str, String)> {
        // Web IDL converts BOTH Node arguments before the tree algorithm.
        if args.iter().take(2).count() != 2 || !args.iter().take(2).all(|value|
            matches!(value, Value::Host(handle) if self.namespace_receiver(*handle))) {
            return Err(("TypeError", "replaceChild requires two Node arguments.".into()));
        }
        let parent = node_index(object).unwrap();
        if !matches!(self.doc.nodes[parent].kind, NodeKind::Element { .. } | NodeKind::DocumentFragment) {
            return Err(("HierarchyRequestError", "Text nodes cannot contain children.".into()));
        }
        let Value::Host(incoming) = args[0] else { unreachable!() };
        if self.doctype_receiver(incoming){return Err(("HierarchyRequestError","DocumentType requires a Document parent.".into()));}
        // An inclusive ancestor is invalid before old-child membership is tested.
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            if node_index(incoming) == Some(node) || incoming == DOCUMENT && node == 0 {
                return Err(("HierarchyRequestError", "Replacement would create a DOM cycle.".into()));
            }
            ancestor = self.state.tree.parents.get(node).copied().flatten();
        }
        let Value::Host(outgoing) = args[1] else { unreachable!() };
        if node_index(outgoing).is_none_or(|child| !self.doc.nodes[parent].children.contains(&child)) {
            return Err(("NotFoundError", "The replaced node is not a child of this parent.".into()));
        }
        if incoming == DOCUMENT || self.attr_receiver(incoming) {
            return Err(("HierarchyRequestError", "A Document or Attr cannot be inserted as a child.".into()));
        }
        Ok(())
    }

    pub(super) fn validate_native_control_resource_batch(&mut self, nodes: &[usize]) -> Result<(), String> {
        self.state.work(nodes.len().saturating_mul(2))?;
        if nodes.iter().any(|&node| self.fresh_text_input(node) || self.created_file_input(node) || self.owned_native_checkbox(node)
            || self.owned_native_radio(node) || self.owned_native_textarea(node)
            || self.fresh_button(node) || self.native_button(node))
            && nodes.iter().any(|&node| matches!(tag(self.doc, node), "script" | "link" | "iframe"))
        {
            return Err("New native INPUT admission with script, stylesheet or frame subtrees is not implemented; no tree was changed.".into());
        }
        Ok(())
    }

    pub(super) fn caption_owner_at(&mut self, mut ancestor: Option<usize>) -> Result<Option<usize>, String> {
        while let Some(index) = ancestor {
            self.state.work(1)?;
            if self.native_button(index) { return Ok(Some(index)); }
            ancestor = self.state.tree.parents[index];
        }
        Ok(None)
    }

    pub(super) fn prepare_caption_replacement(&mut self, owner: Option<usize>,
        destination: (usize, &[usize]), source: Option<(usize, &[usize])>,
        incoming: &[usize], outgoing: &[usize]) -> Result<Option<CaptionReplacement>, String> {
        let Some(owner) = owner else { return Ok(None); };
        self.state.work(incoming.len().saturating_add(outgoing.len()))?;
        if incoming.iter().chain(outgoing).any(|&node| !forms::button_caption_node(self.doc, node)) {
            return Err("Native BUTTON replacement requires passive caption descendants.".into());
        }
        let (work, copies) = forms::button_caption_work(self.doc, owner)?;
        self.state.work(work)?;
        self.state.copies(copies)?;
        let caption = forms::projected_button_caption(self.doc, owner, destination, source)?;
        // Reuse retained capacity on shorter labels and charge a larger
        // allocation only once, even when replacements alternate in size.
        let capacity = self.forms.controls[&owner].caption.capacity();
        let growth = if caption.len() > capacity { caption.capacity() - capacity } else { 0 };
        Ok(Some(CaptionReplacement { owner, caption, growth }))
    }

    fn replace_dom_child(&mut self, parent: usize, args: &[Value]) -> Result<Value, String> {
        // The named hierarchy/membership errors have already passed validate_call.
        let Value::Host(incoming) = args[0] else { unreachable!() };
        let Value::Host(outgoing) = args[1] else { unreachable!() };
        let child = self.dom_node(incoming)?;
        if self.fragment_receiver(incoming) {return self.splice_document_fragment(parent,"replaceChild",args);}
        let old = self.dom_node(outgoing)?;
        let source_parent = self.state.tree.parents[child];
        // Project passive caption replacements before changing either tree.
        // Moving between distinct native controls stays outside this path.
        let destination_caption = self.caption_owner_at(Some(parent))?;
        let source_caption = self.caption_owner_at(source_parent)?;
        if destination_caption.is_some() && source_caption.is_some() && destination_caption != source_caption {
            return Err("Passive replacement between distinct native BUTTON controls is not implemented.".into());
        }
        let caption_owner = destination_caption.or(source_caption);
        let destination_guard = if destination_caption.is_some() {
            self.checked_replacement_ancestors(parent,self.is_native_leaf_text(child),None,destination_caption)
        } else {
            self.text_child_mutation_ancestors(parent, child)
        };
        destination_guard.map_err(|error| format!("{error} (replacement destination)"))?;
        if let Some(source) = source_parent {
            let source_guard = if source_caption.is_some() {
                self.checked_replacement_ancestors(source,self.is_native_leaf_text(child),None,source_caption)
            } else {
                self.text_child_mutation_ancestors(source, child)
            };
            source_guard.map_err(|error| format!("{error} (replacement source)"))?;
        }
        self.validate_svg_edge(node_handle(parent),node_handle(child))?;
        let (incoming_nodes, depth, referrer_policy) = self.mutation_subtree_with_styles(child)?;
        self.validate_button_children(parent,&incoming_nodes)?;
        self.validate_native_control_resource_batch(&incoming_nodes)?;
        let (outgoing_nodes, _, _) = self.mutation_subtree_with_styles(old)?;
        if !matches!(self.doc.nodes[parent].namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg) && !self.fragment_receiver(node_handle(parent))
            || matches!(tag(self.doc, parent), "script" | "link" | "iframe")
            || incoming_nodes.iter().chain(&outgoing_nodes).any(|&node|
                self.doc.nodes[node].namespace==crate::html::Namespace::UnknownForeign
                    || matches!(tag(self.doc, node), "link" | "iframe")
                    || tag(self.doc, node) == "script" && !self.post_connection_script(node)) {
            return Err("replaceChild in foreign, script, stylesheet or frame contexts is not implemented; no tree was changed.".into());
        }
        if tag(self.doc, parent) == "picture" && tag(self.doc, child) == "img" {
            return Err("Dynamic picture image selection is not implemented.".into());
        }
        let mut parent_depth = 0usize;
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            self.state.work(1)?;
            parent_depth += 1;
            ancestor = self.state.tree.parents[node];
        }
        if parent_depth.saturating_add(depth) > MAX_DOM_DEPTH { return Err("DOM tree depth limit reached during replacement.".into()); }
        let work = self.doc.nodes[parent].children.len()
            .checked_add(source_parent.map_or(0, |node| self.doc.nodes[node].children.len()))
            .and_then(|count| count.checked_add(incoming_nodes.len()))
            .and_then(|count| count.checked_add(outgoing_nodes.len()))
            .ok_or("DOM replacement work size overflow.")?;
        self.state.work(work)?;
        if child==old {
            if let Some(owner) = caption_owner {
                self.state.work(incoming_nodes.len())?;
                if incoming_nodes.iter().any(|&node| !forms::button_caption_node(self.doc, node)) {
                    return Err("Native BUTTON replacement requires passive caption descendants.".into());
                }
                let (work, copies) = forms::button_caption_work(self.doc, owner)?;
                self.state.work(work)?;
                self.state.copies(copies)?;
                forms::validate_button_caption(self.doc, owner)?;
            }
            // Final links are identical, but DOM adoption removes and inserts
            // this Node. Preserve those live Range and native focus effects.
            let position=self.doc.nodes[parent].children.iter().position(|&node|node==child).ok_or("Self replacement child link is unavailable.")?;
            self.state.prepare_range_changes(2,incoming_nodes.len())?;
            let closed = self.details_insertion_closures(parent, &[child], &incoming_nodes, &[])?;
            let details = self.prepare_details_insertions(closed, 0, 0)?;
            let connected = self.state.dom.connected[parent];
            let scripts_staged = connected && self.stage_inserted_dynamic_scripts(&incoming_nodes, parent)?;
            details.admit(self.state, 0, 0, 0)?;
            self.state.ranges_remove(parent,position,1,&incoming_nodes);
            self.state.ranges_insert(parent,position,1);
            let focus_removed=self.doc.native_focus.get().is_some_and(|node|incoming_nodes.contains(&node));
            if focus_removed {
                self.doc.native_focus.set(None);self.state.dom.native_focus_removed=true;
            }
            self.commit_details_insertions(details);
            self.state.dom_committed();self.state.dirty=true;
            if connected {
                self.apply_referrer_meta_change(referrer_policy);
            }
            if focus_removed || connected { self.state.layout_changed(); }
            if connected && !scripts_staged {
                self.queue_inserted_dynamic_scripts(&incoming_nodes, parent)?;
            }
            return Ok(Value::Host(outgoing));
        }

        // Stage the final vectors. Removing an existing sibling before locating
        // old handles either sibling order; incoming may also descend from old.
        let mut children = Vec::new();
        let destination_count = self.doc.nodes[parent].children.len().checked_sub(usize::from(source_parent==Some(parent)))
            .ok_or("DOM replacement child count underflow.")?;
        self.state.copies(destination_count.checked_mul(size_of::<usize>()).ok_or("DOM replacement child copy overflow.")?)?;
        children.try_reserve_exact(destination_count).map_err(|_| "DOM replacement children reservation failed.")?;
        for &node in &self.doc.nodes[parent].children {
            if node == child { continue; }
            children.push(if node == old { child } else { node });
        }
        let mut source_children = Vec::new();
        let mut old_links = child_link_bytes(&self.doc.nodes[parent].children);
        if let Some(source) = source_parent.filter(|&source| source != parent) {
            let count = self.doc.nodes[source].children.len().checked_sub(1).ok_or("DOM replacement source child count underflow.")?;
            self.state.copies(count.checked_mul(size_of::<usize>()).ok_or("DOM replacement source copy overflow.")?)?;
            source_children.try_reserve_exact(count).map_err(|_| "DOM replacement source reservation failed.")?;
            old_links = old_links.checked_add(child_link_bytes(&self.doc.nodes[source].children)).ok_or("DOM replacement old link storage overflow.")?;
            source_children.extend(self.doc.nodes[source].children.iter().copied().filter(|&node| node != child));
        }
        let mut incoming_set = HashSet::new();
        incoming_set.try_reserve(incoming_nodes.len()).map_err(|_| "DOM replacement topology reservation failed.")?;
        incoming_set.extend(incoming_nodes.iter().copied());
        let connected = self.state.dom.connected[parent];
        let changed_layout = connected || self.state.dom.connected[child];
        if incoming_nodes.iter().any(|&node|tag(self.doc,node)=="style"){self.validate_style_destination(parent)?;}
        let sheets=self.prepare_style_transfers(&incoming_nodes,&outgoing_nodes,connected)?;
        let images = self.prepare_image_connections(&incoming_nodes, connected)?;

        let form_plan = self.prepare_select_form_change(None, &[(old, None), (child, Some(parent))])?;
        let source = source_parent.filter(|&node| node != parent)
            .map(|node| (node, source_children.as_slice()));
        let caption = self.prepare_caption_replacement(caption_owner, (parent, &children), source,
            &incoming_nodes, &outgoing_nodes)?;
        let caption_growth = caption.as_ref().map_or(0, |plan| plan.growth);
        let bytes = child_link_bytes(&children).checked_add(child_link_bytes(&source_children))
            .and_then(|bytes|bytes.checked_add(form_plan.retained_bytes))
            .and_then(|bytes|bytes.checked_add(caption_growth)).ok_or("DOM replacement child/native storage overflow.")?;
        self.state.prepare_range_changes(3,incoming_nodes.len().saturating_add(outgoing_nodes.len()))?;
        let (source_position,replacement_position) = if self.state.ranges.is_empty() {(None,0)} else {
            self.state.work(children.len().saturating_add(source_parent.map_or(0,|source|self.doc.nodes[source].children.len())))?;
            (source_parent.and_then(|source|self.doc.nodes[source].children.iter().position(|&node|node==child)),
             children.iter().position(|&node|node==child).ok_or("Range replacement position is unavailable.")?)
        };
        let closed = self.details_insertion_closures(parent, &[child], &incoming_nodes, &outgoing_nodes)?;
        let details = self.prepare_details_insertions(closed, old_links, bytes)?;
        let scripts_staged = connected && self.stage_inserted_dynamic_scripts(&incoming_nodes, parent)?;
        details.admit(self.state, old_links, bytes, form_plan.retained_bytes)?;
        if let (Some(source),Some(index))=(source_parent,source_position) {self.state.ranges_remove(source,index,1,&incoming_nodes);}
        self.state.ranges_remove(parent,replacement_position,1,&outgoing_nodes);
        self.state.ranges_insert(parent,replacement_position,1);
        // No fallible work remains after publishing either parent's new list.
        if let Some(source) = source_parent.filter(|&source| source != parent) { self.doc.nodes[source].children = source_children; }
        self.doc.nodes[parent].children = children;
        self.state.tree.parents[old] = None;
        self.state.tree.parents[child] = Some(parent);
        for node in outgoing_nodes {
            if !incoming_set.contains(&node) {
                self.state.dom.connected[node] = false;
                self.state.detached_nodes.insert(node);
            }
        }
        for &node in &incoming_nodes {
            self.state.dom.connected[node] = connected;
            if connected { self.state.detached_nodes.remove(&node); }
            else { self.state.detached_nodes.insert(node); }
        }
        form_plan.commit(self.forms);
        if let Some(plan) = caption { plan.commit(self.forms); }
        self.commit_image_connections(images);self.commit_inline_sheet_batch(sheets);
        self.commit_details_insertions(details);
        self.state.dom_committed();
        self.state.dirty = true;
        if connected {
            self.apply_referrer_meta_change(referrer_policy);
        }
        if changed_layout { self.state.layout_changed(); }
        if connected && !scripts_staged {
            self.queue_inserted_dynamic_scripts(&incoming_nodes, parent)?;
        }
        Ok(Value::Host(outgoing))
    }

    // An anonymous visible leaf can use already-paid order capacity. Retain
    // the normal rebuild for moves, indexed IDs, inert parents, and subtrees.
    fn leaf_append_order_slot(&mut self, parent: usize, child: usize, required_copy: usize) -> Result<Option<usize>, String> {
        let tree = &self.state.tree;
        if self.state.dirty || tree.order.len() == tree.order.capacity()
            || !tree.active[parent] || !self.state.dom.connected[parent] || self.state.dom.connected[child]
            || tree.parents[child].is_some() || !self.doc.nodes[child].children.is_empty() || parent == 0 {
            return Ok(None);
        }
        let child_name = tag(self.doc, child);
        if self.doc.inert_children(parent) || matches!(child_name, "body" | "head")
            || (inert_dom_tag(child_name, self.doc.scripting_enabled)
                && !exposes_inert_host(child_name, self.doc.nodes[child].namespace)) {
            return Ok(None);
        }
        let anchor = match self.doc.nodes[parent].children.last() {
            Some(&last) if tree.active[last] && self.doc.nodes[last].children.is_empty() => last,
            None => parent,
            _ => return Ok(None),
        };
        let fields = match &self.doc.nodes[child].kind {
            NodeKind::Element { attrs, .. } => attrs.len(),
            _ => 0,
        };
        let worst_work = tree.order.len().saturating_add(tree.ids.len()).saturating_add(fields).saturating_add(1);
        if worst_work > self.state.host_work { return Ok(None); }
        if self.state.index_id_text(self.doc, child)?.is_some_and(|id| !id.is_empty()) { return Ok(None); }
        let order = &self.state.tree.order;
        let suffix = order.iter().rev().position(|&node| node == anchor);
        let length = order.len();
        self.state.work(suffix.map_or(length, |n| n + 1))?;
        let Some(suffix) = suffix else { return Ok(None); };
        let ids = if suffix == 0 { 0 } else { self.state.tree.ids.len() };
        let copy = suffix.saturating_add(ids).saturating_add(1).saturating_mul(size_of::<usize>());
        if copy > self.state.copy_work.saturating_sub(required_copy) { return Ok(None); }
        self.state.work(ids)?;
        self.state.copies(copy)?;
        Ok(Some(length - suffix))
    }

    fn prepare_caption_child_edit(&mut self, owner: usize, parent: usize, child: usize,
        reference: Option<usize>, remove: bool, descendants: &[usize]) -> Result<Option<CaptionReplacement>, String> {
        let current = &self.doc.nodes[parent].children;
        let count = current.len().checked_add(1).ok_or("BUTTON child count overflow.")?;
        self.state.work(count)?;
        self.state.copies(count.checked_mul(size_of::<usize>()).ok_or("BUTTON child copy overflow.")?)?;
        let mut children = Vec::new();
        children.try_reserve_exact(count).map_err(|_| "BUTTON child reservation failed.")?;
        for &node in current {
            if node == child { continue; }
            if reference == Some(node) { children.push(child); }
            children.push(node);
        }
        if !remove && reference.is_none() { children.push(child); }
        self.prepare_caption_replacement(Some(owner), (parent, &children), None, descendants, &[])
    }

    fn mutate_dom_tree(
        &mut self,
        parent: usize,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        if !matches!(self.doc.nodes[parent].kind, NodeKind::Element { .. } | NodeKind::DocumentFragment) {
            return Err("HierarchyRequestError: Text nodes cannot contain children.".into());
        }
        let Some(Value::Host(handle)) = args.first() else {
            return Err("A DOM node is required.".into());
        };
        if method != "removeChild" {
            if self.inert_node_type(*handle).is_some_and(|kind|kind!=11){self.validate_inert_direct_insertion(node_handle(parent),*handle,method,args).map_err(|(name,message)|format!("{name}: {message}"))?;let reference=if method=="insertBefore"{if let Some(Value::Host(reference))=args.get(1){node_index(*reference)}else{None}}else{None};return self.splice_checked_inert_node(parent,*handle,reference);}
            if let Some(template) = self.checked_inert_fragment(*handle) {
                self.validate_inert_fragment_insertion(node_handle(parent), template, method, args)
                    .map_err(|(name, error)| format!("{name}: {error}"))?;
                let reference = match (method, args.get(1)) {
                    ("insertBefore", Some(Value::Host(reference))) => node_index(*reference),
                    _ => None,
                };
                return self.splice_checked_inert_fragment(parent, *handle, reference);
            }
        }
        let child = self.dom_node(*handle)?;
        if self.fragment_receiver(*handle) && method!="removeChild" {return self.splice_document_fragment(parent,method,args);}
        let reference = if method == "insertBefore" {
            match args.get(1) {
                Some(Value::Host(handle)) => Some(self.dom_node(*handle)?),
                Some(Value::Null | Value::Undefined) => None,
                _ => return Err("insertBefore requires a node or null reference.".into()),
            }
        } else {
            None
        };
        if reference.is_some_and(|reference| self.state.tree.parents[reference] != Some(parent))
            || method == "removeChild" && self.state.tree.parents[child] != Some(parent)
        {
            return Err("NotFoundError: The reference node is not a child of this parent.".into());
        }
        let mut ancestor = Some(parent);
        let mut parent_depth = 0usize;
        let mut caption_owner = None;
        while let Some(index) = ancestor {
            self.state.work(1)?;
            if caption_owner.is_none() && self.native_button(index) { caption_owner = Some(index); }
            if index == child && method != "removeChild" {
                return Err("HierarchyRequestError: Insertion would create a DOM cycle.".into());
            }
            parent_depth += 1;
            ancestor = self.state.tree.parents[index];
        }
        if reference == Some(child) {
            if self.connected_referrer_self_insertion(parent, child)? {
                // Referrer insertion runs even when the node retains its slot.
                return self.replace_dom_child(parent, &[Value::Host(*handle), Value::Host(*handle)]);
            }
            return Ok(Value::Host(node_handle(child)));
        }
        if method!="removeChild"{self.validate_svg_edge(node_handle(parent),node_handle(child))?;}
        let old_parent = self.state.tree.parents[child];
        let first_select = self.prepare_select_option_change(parent, child, method, reference)?;
        let first_select_edge = first_select.is_some();
        // Construct one original OPTION text leaf before admitting the option.
        // No existing native option, connected/inert tree or resource is bypassed.
        let fresh_option_text = matches!(method,"appendChild"|"insertBefore") && reference.is_none()
            && self.doc.kind==crate::html::DocumentKind::Html
            && self.doc.nodes[parent].namespace==crate::html::Namespace::Html && tag(self.doc,parent)=="option"
            && self.state.dom.created.contains(&parent) && !self.state.dom.connected[parent]
            && self.state.tree.parents[parent].is_none() && self.state.detached_nodes.contains(&parent)
            && self.doc.nodes[parent].children.is_empty() && old_parent.is_none() && self.is_native_leaf_text(child)
            && self.inert_node_type(node_handle(parent)).is_none();
        let caption_owner = caption_owner.filter(|_| !first_select_edge && !fresh_option_text);
        if caption_owner.is_some() {
            self.checked_replacement_ancestors(parent, self.is_native_leaf_text(child), None, caption_owner)?;
        } else if !first_select_edge && !fresh_option_text {
            self.script_text_child_mutation_ancestors(parent, child)?;
        }
        // Moving Text from an eligible script can run the original source
        // at the removal hook, before inserting at the destination.
        if let Some(source) = old_parent.filter(|_| method != "removeChild" && !first_select_edge) {
            // The native capability checked both source and destination for
            // admitted OPTION/category moves. Other sources retain this guard.
            if source != parent || caption_owner.is_none() {
                self.text_child_mutation_ancestors(source, child)?;
            }
        }
        let (descendants, depth, referrer_policy) = if first_select_edge {
            // The prepared capability admits OPTION leaves or one OPTGROUP
            // level. Every descendant participates in connection/range hooks.
            let group=tag(self.doc,child)=="optgroup";
            let leaves=&self.doc.nodes[child].children;
            let count=1+leaves.len()+if group{leaves.iter().map(|&n|self.doc.nodes[n].children.len()).sum::<usize>()}else{0};
            self.state.work(count)?;self.state.copies(count*size_of::<usize>())?;
            let mut nodes=Vec::new();nodes.try_reserve_exact(count).map_err(|_|"Cannot reserve SELECT descendants.")?;
            nodes.push(child);nodes.extend_from_slice(leaves);
            if group{for &option in leaves{nodes.extend_from_slice(&self.doc.nodes[option].children);}}
            (nodes, if group{3}else if leaves.is_empty(){1}else{2}, None)
        } else { (if method != "removeChild" && self.state.dom.connected[parent]
            && self.state.dom.connected[child] {
            self.mutation_subtree_for_connected_move(child)
        } else {
            self.mutation_subtree_with_styles(child)
        }).map_err(|error| format!(
            "{error} Operation={method}; parent={parent}; child={child}; old_parent={old_parent:?}."))? };
        if method!="removeChild"&&descendants.iter().any(|&node|tag(self.doc,node)=="style"){self.validate_style_destination(parent)?;}
        self.validate_button_children(parent,&descendants)?;
        self.validate_native_control_resource_batch(&descendants)?;
        if method != "removeChild" && tag(self.doc, parent) == "picture" && tag(self.doc, child) == "img" {
            return Err("Dynamic picture image selection is not implemented.".into());
        }
        if method != "removeChild" && parent_depth.saturating_add(depth) > MAX_DOM_DEPTH {
            return Err("DOM tree depth limit reached (128).".into());
        }
        if self.supports_script_preparation(parent) && !matches!(self.doc.nodes[child].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) {
            return Err("Created scripts accept text children only in this subset.".into());
        }
        self.state.work(
            self.doc.nodes[parent]
                .children
                .len()
                .saturating_add(old_parent.map_or(0, |node| self.doc.nodes[node].children.len()))
                .saturating_add(descendants.len()),
        )?;
        let caption = if let Some(owner) = caption_owner {
            self.prepare_caption_child_edit(owner, parent, child, reference, method == "removeChild", &descendants)?
        } else { None };
        let caption_growth = caption.as_ref().map_or(0, |plan| plan.growth);
        let was_connected = self.state.dom.connected[child];
        let connected = method != "removeChild" && self.state.dom.connected[parent];
        let sheets=self.prepare_style_transfers(&descendants,&[],connected)?;
        let image_plans = self.prepare_image_connections(&descendants, connected)?;
        let frames = self.prepare_blank_frames(&descendants, connected, parent)?;
        let form_plan = match first_select { Some(plan) => plan,
            None => self.prepare_select_form_change(None, &[(child, if method == "removeChild" { None } else { Some(parent) })])? };
        let (child_growth, child_bytes) = if method=="removeChild" || old_parent==Some(parent) { (None, 0) } else {
            let available = self.state.retained_limit.saturating_sub(self.state.retained)
                .checked_sub(form_plan.retained_bytes).and_then(|bytes| bytes.checked_sub(caption_growth))
                .ok_or("DOM child/native storage allowance exhausted.")?;
            retained_storage::grow(&self.doc.nodes[parent].children, 1, available)?
        };
        let copied = old_parent.map_or(0, |node| self.doc.nodes[node].children.len())
            .checked_add(if method=="removeChild" {0}else{self.doc.nodes[parent].children.len()+1})
            .and_then(|slots|slots.checked_add(if child_growth.is_some(){self.doc.nodes[parent].children.len()}else{0}))
            .and_then(|slots|slots.checked_mul(size_of::<usize>()))
            .and_then(|bytes|bytes.checked_add(form_plan.retained_bytes)).ok_or("DOM child/native copy work overflow.")?;
        let bytes = child_bytes.checked_add(form_plan.retained_bytes)
            .and_then(|bytes| bytes.checked_add(caption_growth)).ok_or("DOM child/native storage overflow.")?;
        self.state.prepare_range_changes(2,descendants.len())?;
        let source_position = if self.state.ranges.is_empty() {None} else {
            self.state.work(old_parent.map_or(0,|source|self.doc.nodes[source].children.len()))?;
            old_parent.and_then(|source|self.doc.nodes[source].children.iter().position(|&node|node==child))
        };
        let order_slot = if method == "appendChild" {
            self.leaf_append_order_slot(parent, child, copied)?
        } else { None };
        let closed = if method != "removeChild" {
            self.details_insertion_closures(parent, &[child], &descendants, &[])?
        } else { Vec::new() };
        let details = self.prepare_details_insertions(closed, 0, bytes)?;
        let changed_script_children = if connected {
            Some(descendants.as_slice())
        } else if method == "removeChild" && self.state.dom.connected[parent]
            && self.state.dom.retriable_parser_scripts.contains(&parent)
        {
            // Only the surviving parent gets the children-changed hook.
            Some(&[][..])
        } else {
            None
        };
        let scripts_staged = if let Some(nodes) = changed_script_children {
            self.stage_inserted_dynamic_scripts(nodes, parent)?
        } else {
            false
        };
        // A video created by this Document can become its first media owner
        // when it enters the connected tree. Stage the empty binding before
        // mutation so the same script job can address its media interface.
        let video_candidate = if connected && self.state.embedded_video.is_none() {
            descendants.iter().copied().find(|&node| tag(self.doc,node)=="video"
                && self.state.dom.created.contains(&node))
        } else { None };
        let video_binding = video_candidate.filter(|_|crate::embedded_video::authored_node(self.doc).is_none())
            .map(|node| crate::embedded_video::Snapshot {
                tasks: crate::media_tasks::shared(self.state.limits.host.media_tasks),
                retired: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                node, current_src: String::new(), width: 0, height: 0, duration: None,
                position: std::time::Duration::ZERO, observed: std::time::Instant::now(),
                clock: crate::embedded_video::ClockKind::WallTime,
                playing: false, paused: true, load_pending: false, frame_ready: false,
                error_code: None, ended: false, seeking: false, ready: 0, network: 0,
            });
        details.admit(self.state, 0, bytes, copied)?;
        if let (Some(source),Some(index))=(old_parent,source_position) {self.state.ranges_remove(source,index,1,&descendants);}
        if let Some(mut children) = child_growth {
            children.append(&mut self.doc.nodes[parent].children);
            self.doc.nodes[parent].children=children;
        }
        if let Some(old_parent) = old_parent {
            self.doc.nodes[old_parent]
                .children
                .retain(|&node| node != child);
        }
        if method != "removeChild" {
            let position = reference
                .and_then(|reference| {
                    self.doc.nodes[parent]
                        .children
                        .iter()
                        .position(|&node| node == reference)
                })
                .unwrap_or(self.doc.nodes[parent].children.len());
            self.state.ranges_insert(parent,position,1);
            self.doc.nodes[parent].children.insert(position, child);
        }
        self.state.tree.parents[child] = if method == "removeChild" {
            None
        } else {
            Some(parent)
        };
        for &node in &descendants {
            self.state.dom.connected[node] = connected;
            if connected {
                self.state.detached_nodes.remove(&node);
            } else {
                self.state.detached_nodes.insert(node);
            }
        }
        form_plan.commit(self.forms);
        if let Some(plan) = caption { plan.commit(self.forms); }
        self.commit_inline_sheet_batch(sheets);
        self.commit_blank_frames(&descendants, frames);
        self.commit_image_connections(image_plans);
        self.commit_details_insertions(details);
        self.state.dom_committed();
        if let Some(snapshot) = video_binding {
            self.state.embedded_video = Some(snapshot);
        }
        if connected {
            self.apply_referrer_meta_change(referrer_policy);
        }
        if let Some(at) = order_slot.filter(|_| !self.state.dirty) {
            let tree = &mut self.state.tree;
            if at != tree.order.len() {
                for (_, ordinal) in &mut tree.ids {
                    if *ordinal >= at { *ordinal += 1; }
                }
            }
            tree.order.insert(at, child);
            tree.active[child] = true;
            tree.sibling_slots[child] = self.doc.nodes[parent].children.len() - 1;
        } else {
            self.state.dirty = true;
        }
        if was_connected || connected {
            self.state.layout_changed();
        }
        for &node in &descendants {
            if self.dom_stylesheet(node) {
                self.queue_dynamic_stylesheet(node)?;
            }
        }
        if let Some(nodes) = changed_script_children.filter(|_| !scripts_staged) {
            self.queue_inserted_dynamic_scripts(nodes, parent)?;
        }
        Ok(Value::Host(node_handle(child)))
    }

    fn script_child_text(&mut self, node: usize) -> Result<DomString, String> {
        script_text_content::deadline(self.state)?;
        let mut parts = Vec::new();
        for &child in &self.doc.nodes[node].children {
            self.state.work(1)?;
            if let NodeKind::Text(text) | NodeKind::Cdata(text) = &self.doc.nodes[child].kind {
                script_text_replacement::push_values(self.state, &mut parts, text, 0)?;
            }
        }
        self.state.work(parts.len().checked_mul(6).ok_or("Script child text work overflow.")?)?;
        let inspected = parts.iter().try_fold(0usize, |bytes, part| bytes.checked_add(part.used_bytes()).ok_or("Script child text source work overflow."))?;
        self.state.copies(inspected)?;
        let available = script_text_content::available(self.state, script_text_replacement::bytes(&[&parts], 0)?)?;
        let (copies, budget, raw) = script_text_content::plan(&parts, self.state.limits.host.string_bytes, available)?;
        self.state.copies(copies.saturating_sub(inspected))?;
        script_text_content::deadline(self.state)?;
        let text = DomString::concat_with_scratch(&parts, budget, raw)?;
        script_text_content::deadline(self.state)?;
        Ok(text)
    }

    fn raw_child_text(&mut self, node: usize) -> Result<String, String> {
        let mut text = String::new();
        for &child in &self.doc.nodes[node].children {
            self.state.work(1)?;
            if let NodeKind::Text(value) | NodeKind::Cdata(value) = &self.doc.nodes[child].kind {
                let value=value.scalar()?;
                if text.len().saturating_add(value.len()) > self.state.limits.host.string_bytes {
                    return Err("Raw element text exceeds the configured string allowance.".into());
                }
                self.state.copies(value.len())?;
                text.try_reserve(value.len()).map_err(|_| "Raw element text reservation failed.")?;
                text.push_str(value);
            }
        }
        Ok(text)
    }

    fn set_script_text(&mut self, node: usize, value: &Value) -> Result<(), String> {
        let text = if matches!(value, Value::Null) {
            DomString::new()
        } else {
            self.dom_text(value)?
        };
        self.state.work(self.doc.nodes[node].children.len())?;
        let (child_growth, added) = if text.is_empty() { (None, 0) } else {
            let minimum = self.main_node_minimum(1)?;
            let available = self.state.retained_limit.saturating_sub(self.state.retained)
                .checked_sub(text.capacity()).and_then(|bytes|bytes.checked_sub(minimum))
                .ok_or("Script text/child/node storage allowance exhausted.")?;
            retained_storage::capacity(&self.doc.nodes[node].children, 1, available)?
        };
        // Keep the private child buffer reserved while node construction admits
        // the Text. No callback can observe this reservation; failure refunds it.
        self.state.prepare_range_changes(1,self.doc.nodes[node].children.len())?;
        self.state.replace_storage(0, added, if text.is_empty(){0}else{size_of::<usize>()})?;
        let new_child = if text.is_empty() {
            None
        } else {
            let created = match self.create_dom_node(NodeKind::Text(text)) {
                Ok(value) => value,
                Err(error) => { self.state.retained -= added; return Err(error); }
            };
            let Value::Host(handle) = created else {
                unreachable!();
            };
            node_index(handle)
        };
        self.state.ranges_remove(node,0,self.doc.nodes[node].children.len(),&self.doc.nodes[node].children);
        if let Some(children) = child_growth { self.doc.nodes[node].children = children; }
        for child in self.doc.nodes[node].children.drain(..) {
            self.state.detached_nodes.insert(child);
            self.state.dom.connected[child] = false;
            self.state.tree.parents[child] = None;
        }
        if let Some(child) = new_child {
            self.doc.nodes[node].children.push(child);
            self.state.tree.parents[child] = Some(node);
            self.state.dom.connected[child] = self.state.dom.connected[node];
            if self.state.dom.connected[node] {
                self.state.detached_nodes.remove(&child);
            }
        }
        self.state.dom_committed();
        self.state.dirty = true;
        if self.state.dom.connected[node] {
            self.queue_dynamic_script(node)?;
        }
        Ok(())
    }

    pub(super) fn dom_set(&mut self,object:u32,property:&str,value:&Value)->Result<bool,String>{self.dom_set_with_character_splice(object,property,value,None)}
    pub(super) fn dom_set_with_character_splice(&mut self,object:u32,property:&str,value:&Value,splice:Option<(usize,usize,usize)>)->Result<bool,String> {
        if self.doctype_receiver(object)&&matches!(property,"nodeValue"|"textContent"){self.state.work(1)?;return Ok(true);}
        if self.fragment_receiver(object) {
            if property=="nodeValue" {self.state.work(1)?;return Ok(true);}
            if property=="textContent" {let text=if matches!(value,Value::Null|Value::Undefined){DomString::new()}else{self.dom_text(value)?};let node=self.dom_node(object)?;self.set_text_content(node,text)?;return Ok(true);}
        }
        if node_index(object).is_none() {
            return Ok(false);
        }
        let node = self.dom_node(object)?;
        if property == "innerText" && self.html_inner_text_receiver(object) {
            let text = self.dom_text(value)?;
            if text.is_empty() && crate::html::valid_custom_element_name(tag(self.doc, node)) {
                // Empty innerText replaces children. Reuse the checked native
                // replacement path for custom hosts with nested components.
                let fragment = self.create_dom_node(NodeKind::DocumentFragment)?;
                self.parent_replace_all(node_handle(node), &[fragment])?;
            } else {
                self.set_text_content(node, text)?;
            }
            return Ok(true);
        }
        if property=="charset" && self.resource_charset_element(node) {
            self.resource_charset_set(node,value)?;
            return Ok(true);
        }
        if property != "origin" && self.anchor_url_property(node, property) {
            self.anchor_url_set(node, property, value)?;
            return Ok(true);
        }
        if let Some(attribute)=self.html_text_reflection(node,property) {
            let value=self.text(value)?;self.attribute(node,attribute,Some(value))?;return Ok(true);
        }
        if let Some(old_bytes) = self.doc.nodes[node].kind.character_data_capacity() {
            if !matches!(property, "data" | "nodeValue" | "textContent") {
                return Ok(false);
            }
            self.state.prepare_pi_invalidation()?;
            let renders_text = matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_));
            let retry_script = self.state.tree.parents[node].filter(|parent| {
                renders_text && self.state.dom.retriable_parser_scripts.contains(parent)
            });
            let option = self.option_character_data_owner(node)?;
            if option.is_none() { self.checked_mutation_ancestors(node, true, retry_script)?; }
            let text = if matches!(value, Value::Null) && property != "data" {
                DomString::new()
            } else {
                self.dom_text(value)?
            };
            let option_content = option.map(|option|self.prepare_option_content(option,&text)).transpose()?.flatten();
            let option_bytes = option_content.as_ref().map_or(0,|plan|plan.bytes);
            if option_bytes!=0 && self.state.retained.checked_add(text.capacity()).and_then(|n|n.checked_add(option_bytes)).is_none_or(|n|n>self.state.retained_limit) {
                return Err("CharacterData OPTION combined scratch allowance exhausted.".into());
            }
            self.state.prepare_range_changes(1,0)?;
            self.state.replace_storage(old_bytes, text.capacity(), text.used_bytes())?;
            if let Some((offset,removed,inserted))=splice{self.state.ranges_splice_data(object,offset,removed,inserted);}else{self.state.ranges_replace_data(node);}
            match &mut self.doc.nodes[node].kind {
                NodeKind::Text(data) | NodeKind::Cdata(data) | NodeKind::Comment(data) | NodeKind::ProcessingInstruction { data, .. } => {
                    *data = text;
                }
                _ => unreachable!("character data was checked above"),
            }
            if let Some(plan) = option_content { plan.commit(self.forms); }
            self.state.dom_committed();
            self.state.invalidate_pi_attributes(object);
            if self.state.dom.connected[node] && renders_text {
                self.state.layout_changed();
                if let Some(parent) =
                    self.state.tree.parents[node].filter(|&parent| self.supports_script_preparation(parent))
                {
                    self.queue_dynamic_script(parent)?;
                }
            }
            return Ok(true);
        }
        if property == "innerHTML" {
            if let Value::StringUnits(units)=value{
                self.set_inner_html_units(node,&units)?;
            }else{
                let text=self.text(value)?;
                self.set_inner_html(node,&text)?;
            }
            return Ok(true);
        }
        if property == "outerHTML" && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
            return Err("outerHTML replacement is not implemented.".into());
        }
        if self.stylesheet_set(node, property, value)? {
            return Ok(true);
        }
        if self.supports_script_preparation(node) {
            if matches!(property, "text" | "textContent") {
                self.set_script_text(node, value)?;
                return Ok(true);
            }
            if let Some(name) = script_attribute(property) {
                let text = if boolean_script_attribute(name) {
                    value.truthy().then(String::new)
                } else {
                    Some(self.text(value)?)
                };
                self.attribute(node, name, text)?;
                if name == "async" {
                    self.state.dom.force_async.remove(&node);
                }
                if name == "src" && self.state.dom.connected[node] {
                    self.queue_dynamic_script(node)?;
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn dom_call(
        &mut self,
        object: u32,
        method: &str,
        args: &[Value],
    ) -> Result<Option<Value>, String> {
        if object==DOCUMENT && method=="createDocumentFragment" {
            return self.create_dom_node(NodeKind::DocumentFragment).map(Some);
        }
        if node_index(object).is_some() {
            match method {
                "hasAttributes" => {
                    let node = self.node(object)?;
                    let NodeKind::Element {attrs,..} = &self.doc.nodes[node].kind else {unreachable!()};
                    return Ok(Some(Value::Bool(!attrs.is_empty())));
                }
                "getAttributeNode" => return self.get_attribute_node(object, args).map(Some),
                "getAttributeNodeNS" => return self.get_attribute_node_ns(object, args).map(Some),
                "getAttributeNS" => return self.get_attribute_ns(object, args).map(Some),
                "setAttributeNS" => return self.set_attribute_ns(object, args).map(Some),
                "removeAttributeNS" => return self.remove_attribute_ns(object, args).map(Some),
                "removeAttributeNode" => return self.remove_attribute_node(object, args).map(Some),
                "setAttributeNode"|"setAttributeNodeNS"=>return self.set_attribute_node(object,args).map(Some),
                _ => (),
            }
        }
        if object==DOCUMENT && matches!(method,"createAttribute"|"createAttributeNS") {return self.create_attribute(args,method=="createAttributeNS").map(Some);}
        if object==DOCUMENT&&method=="createElementNS"{return self.create_expanded_element(object,args).map(Some);}
        if object==DOCUMENT&&method=="createElement"&&(matches!(args.first(),Some(Value::StringUnits(_)))||matches!(args.first(),Some(Value::String(s)) if !s.is_ascii())){return self.create_raw_local_element(object,args).map(Some);}
        if object == DOCUMENT && matches!(method, "createElement" | "createTextNode" | "createComment") {
            let value=args.first().ok_or("DOM creation requires one argument.")?;
            let text = if method=="createElement"{DomString::from(self.text(value)?)}else{self.dom_text(value)?};
            if method == "createComment" {
                return self.create_dom_node(NodeKind::Comment(text)).map(Some);
            }
            if method == "createTextNode" {
                return self.create_dom_node(NodeKind::Text(text)).map(Some);
            }
            if text.eq_ignore_ascii_case("img") {
                return self.create_image(&[]).map(Some);
            }
            return self
                .create_dom_node(NodeKind::Element {expanded_name:Vec::new(),
                    tag: text.to_ascii_lowercase(),
                    id: None,
                    href: None,
                    attrs: Vec::new(),
                })
                .map(Some);
        }
        if node_index(object).is_none() {
            return Ok(None);
        }
        if method == "replaceChild" {
            let node = self.dom_node(object)?;
            return self.replace_dom_child(node, args).map(Some);
        }
        if matches!(method, "appendChild" | "insertBefore" | "removeChild") {
            let node = self.dom_node(object)?;
            return self.mutate_dom_tree(node, method, args).map(Some);
        }
        if method == "scrollIntoView" {
            return self.element_scroll_into_view(object, args).map(Some);
        }
        if matches!(method, "scrollTo" | "scrollBy") {
            return self.element_scroll_method(object, method, args, None).map(Some);
        }
        if matches!(method, "focus" | "blur") {
            let node = self.node(object)?;
            if method == "blur" {
                if self.doc.native_focus.get() == Some(node) || self.state.dom.pending_focus == Some(node) {
                    self.state.dom.pending_focus = None;
                    self.state.dom.pending_blur = Some(node);
                }
            } else if self.state.tree.active[node]
                && self
                    .forms
                    .controls
                    .get(&node)
                    .is_some_and(|control| control.focusable())
            {
                self.state.dom.pending_blur = None;
                self.state.dom.pending_focus = Some(node);
            }
            return Ok(Some(Value::Undefined));
        }
        Ok(None)
    }

    pub(super) fn named_document_property(&mut self, name: &str) -> Result<Value, String> {
        self.state.rebuild(self.doc)?;
        let mut found = None;
        if name.is_empty() {
            return Ok(Value::Undefined);
        }
        for position in 0..self.state.tree.order.len() {
            let node = self.state.tree.order[position];
            self.state.work(1)?;
            if tag(self.doc, node) != "form" {
                continue;
            }
            let bytes=self.doc.dom_attr(node,"name").map_or(0,DomString::logical_bytes);
            self.state.work(bytes.saturating_add(name.len()))?;
            if self.doc.dom_attr(node,"name").is_some_and(|value|value==name) {
                if found.is_some() {
                    return Err("Multiple named forms require a live HTMLCollection, which is not implemented.".into());
                }
                found = Some(node);
            }
        }
        Ok(found.map_or(Value::Undefined, |node| Value::Host(node_handle(node))))
    }

    pub(super) fn named_form_property(&mut self, form: usize, name: &str) -> Result<Value, String> {
        self.named_form_property_dom(form,crate::dom_string::DomStringRef::Scalar(name))
    }
    pub(super) fn named_form_property_dom(&mut self, form:usize,name:crate::dom_string::DomStringRef<'_>)->Result<Value,String>{
        self.state.rebuild(self.doc)?;
        if name.is_empty() {
            return Ok(Value::Undefined);
        }
        let mut found = None;
        for position in 0..self.state.tree.order.len() {
            let node = self.state.tree.order[position];
            self.state.work(1)?;
            let Some(control) = self.forms.controls.get(&node) else {
                continue;
            };
            if control.owner != Some(form) || control.kind == Kind::Image {
                continue;
            }
            if self.collection_element_named_match(node_handle(node),name)? {
                if found.is_some() {
                    return Err(
                        "Multiple named controls require RadioNodeList, which is not implemented."
                            .into(),
                    );
                }
                found = Some(node);
            }
        }
        Ok(found.map_or(Value::Undefined, |node| Value::Host(node_handle(node))))
    }
}

// https://dom.spec.whatwg.org/#locate-a-namespace (null prefix only).
// Supported HTML and SVG elements have a null prefix and keep their parser
// namespace. Unsupported foreign parser contexts have no proven namespace.
pub(super) fn default_namespace(
    doc: &Document, node: usize, parent: Option<usize>, state: &mut State,
) -> Result<Option<&'static str>, String> {
    state.work(1)?;
    let item = doc.nodes.get(node).ok_or("Invalid namespace node.")?;
    let element = if matches!(item.kind,NodeKind::DocumentFragment) { None } else if node == 0 {
        let mut found = None;
        for &child in &item.children {
            state.work(1)?;
            let item = doc.nodes.get(child).ok_or("Invalid document namespace child.")?;
            if matches!(item.kind, NodeKind::Element { .. }) { found = Some(item); break; }
        }
        found
    } else if matches!(item.kind, NodeKind::Element { .. }) { Some(item) }
    else if let Some(parent) = parent.filter(|&parent| parent != 0) {
        state.work(1)?;
        let item = doc.nodes.get(parent).ok_or("Invalid namespace parent.")?;
        if matches!(item.kind,NodeKind::DocumentFragment) {return Ok(None);}
        if !matches!(item.kind, NodeKind::Element { .. }) {
            return Err("Namespace parent is not an Element.".into());
        }
        Some(item)
    } else { None };
    match element.map(|item| item.namespace) {
        None => Ok(None),
        Some(namespace) => namespace.element_uri().map(Some)
            .ok_or_else(|| "Namespace lookup for unsupported foreign parser context is unavailable.".into()),
    }
}

// Inherited Node constants describe the interface, not implemented node factories.
pub(super) const NODE_CONSTANTS: &[(&str,u16)] = &[
    ("ELEMENT_NODE",1),
    ("ATTRIBUTE_NODE",2),
    ("TEXT_NODE",3),
    ("CDATA_SECTION_NODE",4),
    ("ENTITY_REFERENCE_NODE",5),
    ("ENTITY_NODE",6),
    ("PROCESSING_INSTRUCTION_NODE",7),
    ("COMMENT_NODE",8),
    ("DOCUMENT_NODE",9),
    ("DOCUMENT_TYPE_NODE",10),
    ("DOCUMENT_FRAGMENT_NODE",11),
    ("NOTATION_NODE",12),
    ("DOCUMENT_POSITION_DISCONNECTED",1),
    ("DOCUMENT_POSITION_PRECEDING",2),
    ("DOCUMENT_POSITION_FOLLOWING",4),
    ("DOCUMENT_POSITION_CONTAINS",8),
    ("DOCUMENT_POSITION_CONTAINED_BY",16),
    ("DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC",32),
];
pub(super) fn node_constant(property: &str) -> Option<u16> {
    NODE_CONSTANTS.iter().find(|(key,_)|*key==property).map(|(_,value)|*value)
}

#[cfg(test)]
mod button_text_mutation_tests {
    use super::*;

    #[test]
    fn native_button_leaf_text_data_mutates_without_relaxing_textarea_guard() {
        let mut doc = crate::html::parse("<html><body><button id=go type=button>Old<span>Nested</span></button><textarea id=guard>Text</textarea></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let changed = page.console_eval(&mut doc, &mut forms,
            "var button=document.getElementById('go'),leaf=button.firstChild,nested=button.lastChild.firstChild;leaf.data='Ready';nested.data='Changed';if(button.textContent!=='ReadyChanged'||button.firstChild!==leaf||leaf.parentNode!==button||nested.parentNode!==button.lastChild)throw 'button leaf text';");
        assert_eq!(changed.errors, 0, "{}", page.report());
        let before = format!("{:?}", doc.nodes);
        let refused = page.console_eval(&mut doc, &mut forms,
            "document.getElementById('guard').firstChild.data='Changed';");
        assert_eq!(refused.errors, 1);
        assert_eq!(format!("{:?}", doc.nodes), before);
    }
}

#[cfg(test)]
mod custom_inner_text_clear_tests {
    use super::*;

    #[test]
    fn empty_inner_text_on_custom_host_removes_nested_component_with_real_record() {
        let mut doc = crate::html::parse("<div><x-view-model id=host><x-button-view id=old><span>Old</span></x-button-view></x-view-model></div>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let result = page.console_eval(&mut doc, &mut forms, r#"
var host=document.getElementById('host'),old=document.getElementById('old'),observer=new MutationObserver(function(){});
observer.observe(host,{childList:true});host.innerText='';
var records=observer.takeRecords();
if(host.firstChild!==null||host.textContent!==''||old.parentNode!==null||records.length!==1||records[0].target!==host||records[0].removedNodes[0]!==old||records[0].addedNodes.length)throw 'custom innerText clear';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }
}

#[cfg(test)]
mod namespaced_creation_tests {
    use super::*;
    #[test]
    fn svg_element_names_reflect_proven_namespace_and_preserve_fragment_replacement_guards() {
        let mut doc = crate::html::parse(concat!(
            "<html><body><circle id=htmlShape></circle><svg id=drawing>",
            "<g><circle id=shape></circle></g></svg><div id=neighbor></div><math id=guard><mi>x</mi></math></body></html>"
        ));
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let read = page.console_eval(&mut doc, &mut forms, r#"
            var shape=document.getElementById('shape'), ordinary=document.getElementById('htmlShape');
            var drawing=document.getElementById('drawing'), svgNS='http://www.w3.org/2000/svg';
            if (shape.namespaceURI!==svgNS || shape.localName!=='circle' || shape.prefix!==null ||
                shape.nodeName!=='circle' || shape.tagName!=='circle' || !shape.isDefaultNamespace(svgNS))
                throw 'SVG naming';
            if (ordinary.namespaceURI!=='http://www.w3.org/1999/xhtml' || ordinary.tagName!=='CIRCLE' ||
                ordinary.localName!=='circle' || ordinary.isDefaultNamespace(svgNS))
                throw 'HTML naming';
            shape.namespaceURI='changed';
            if (shape.namespaceURI!==svgNS || !('namespaceURI' in shape)) throw 'immutable namespace';
            var fragment=document.createDocumentFragment();
            fragment.appendChild(document.createElement('div'));
        "#);
        assert_eq!(read.errors, 0, "{}", page.report());
        let replacement = page.console_eval(&mut doc, &mut forms,
            "var inserted=fragment.firstChild;document.body.replaceChild(fragment,drawing);if(drawing.isConnected||shape.isConnected||inserted.parentNode!==document.body||fragment.childNodes.length!==0||drawing.namespaceURI!==svgNS)throw 'real SVG retirement';var blocked=document.createDocumentFragment();blocked.appendChild(document.createElement('div'));");
        assert_eq!(replacement.errors, 0, "{}", page.report());
        // The HTML parser proves every document namespace, so mark this one by hand.
        for node in &mut doc.nodes {
            if node.namespace == crate::html::Namespace::Other { node.namespace = crate::html::Namespace::UnknownForeign; }
        }
        let nodes = format!("{:?}", doc.nodes);
        let commits = page.state.dom_commits;
        let refused = page.console_eval(&mut doc, &mut forms,
            "document.body.replaceChild(blocked,document.getElementById('guard'));");
        assert_eq!(refused.errors, 1, "unknown foreign subtree replacement must fail atomically");
        assert_eq!(format!("{:?}", doc.nodes), nodes);
        assert_eq!(page.state.dom_commits, commits);
    }

    fn start(source:&str)->(Document,Forms,Page,Outcome) {
        let mut doc=crate::html::parse("<html><head></head><body><p id='target'>Original</p></body></html>");doc.scripting_enabled=true;
        let mut forms=Forms::new(&doc);let mut page=Page::for_test();
        let outcome=page.start(&mut doc,&mut forms,&[Script {node:0,label:"Original namespaced creation".into(),source:source.into()}]);(doc,forms,page,outcome)
    }
    #[test]
    fn namespaced_html_creation_preserves_case_owner_identity_and_real_tree() {
        let source=r#"
var ns='http://www.w3.org/1999/xhtml',factory=document.createElementNS;
if(factory!==document.createElementNS||factory.length!==2||!('createElementNS' in document))throw 'method identity';
var lower=factory.call(document,ns,'div'),mixed=factory.bind(document)(ns,'DiV'),upper=factory.apply(document,[ns,'IMG']),image=factory.call(document,ns,'img');
if(lower.localName!=='div'||mixed.localName!=='DiV'||upper.localName!=='IMG'||mixed.tagName!=='DIV'||mixed.nodeName!=='DIV')throw 'case identity';
if(lower.nodeType!==1||lower.ownerDocument!==document||lower.parentNode!==null||lower.prefix!==null||lower.namespaceURI!==ns||!lower.isDefaultNamespace(ns))throw 'owner namespace';
if(upper instanceof Image||!(image instanceof Image))throw 'uppercase resource alias';
lower.id='created';lower.textContent='Namespaced original';document.body.appendChild(lower);
if(document.getElementById('created')!==lower||!lower.isConnected||lower.parentNode!==document.body||lower.textContent!=='Namespaced original')throw 'real tree';
var failed=0;try{new factory(ns,'div');}catch(e){if(e.name==='TypeError')failed++;}if(failed!==1)throw 'constructible method';
document.title='namespaced-ok';
"#;
        let(doc,_,page,result)=start(source);assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.title,"namespaced-ok");assert!(!page.has_host_tasks());
    }
    #[test]
    fn namespaced_creation_conversion_reentry_branding_arity_and_typed_validation_order() {
        let source=r#"
var ns='http://www.w3.org/1999/xhtml',order='',factory=document.createElementNS;
var namespace={toString:function(){order+='namespace';var nested=factory.call(document,ns,'span');if(nested.ownerDocument!==document)throw 'nested owner';return ns;}};
var name={toString:function(){order+='name';return 'div';}};
var created=factory.call(document,namespace,name);if(order!=='namespacename'||created.localName!=='div')throw 'conversion order';
order='';var caught=0;
try{factory.call({},namespace,name);}catch(e){if(e.name==='TypeError')caught++;}
try{factory.call(document,namespace);}catch(e){if(e.name==='TypeError')caught++;}
if(caught!==2||order!=='')throw 'preconversion validation';
try{factory.call(document,Symbol('namespace'),name);}catch(e){if(e.name==='TypeError')caught++;}
if(caught!==3||order!=='')throw 'Symbol conversion order';
try{factory.call(document,namespace,Symbol('name'));}catch(e){if(e.name==='TypeError')caught++;}
if(caught!==4||order!=='namespace')throw 'name Symbol order';
for(var pair of [[null,'p:bad name'],[ns,':div'],[ns,'p:'],[ns,'1invalid']]){try{factory.call(document,pair[0],pair[1]);throw 'accepted invalid name';}catch(e){if(e.name!=='InvalidCharacterError')throw e;}}
for(var pair of [[null,'p:div'],['','p:div'],[ns,'xml:div'],[ns,'xmlns'],['http://www.w3.org/2000/xmlns/','div']]){try{factory.call(document,pair[0],pair[1]);throw 'accepted namespace mismatch';}catch(e){if(e.name!=='NamespaceError')throw e;}}
document.title='conversions-ok';
"#;
        let(doc,_,page,result)=start(source);assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.title,"conversions-ok");assert!(!page.has_host_tasks());
    }
    #[test]
    fn namespaced_creation_unsupported_slices_do_not_allocate_or_queue_resources() {
        let(mut doc,mut forms,mut page,result)=start("var ns='http://www.w3.org/1999/xhtml';");assert_eq!(result.errors,0);
        let nodes=doc.nodes.len();let created=page.state.dom.created.clone();
        for operation in ["document.createElementNS(null,'p:div');","document.createElementNS('','p:div');","document.createElementNS('urn:original','xml:img');","document.createElementNS(ns,'xmlns:div');","document.createElementNS(ns,'div',{});","document.createElementNS(ns,'div',{is:'original-custom'});"] {
            let result=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(result.errors,1,"{operation}: {}",page.report());assert_eq!(doc.nodes.len(),nodes);assert_eq!(page.state.dom.created,created);assert!(!page.has_host_tasks());
        }
        let out=page.console_eval(&mut doc,&mut forms,"var inertScript=document.createElementNS('http://www.w3.org/2000/svg','script');if(!(inertScript instanceof SVGElement)||inertScript.localName!=='script'||inertScript.namespaceURI!=='http://www.w3.org/2000/svg'||inertScript.parentNode!==null||inertScript.isConnected)throw 'actual inert SVG data';var refused=false;try{document.body.appendChild(inertScript);}catch(e){refused=e instanceof DOMException&&e.name==='NotSupportedError';}if(!refused||inertScript.parentNode!==null||inertScript.ownerDocument!==document)throw 'SVG script data cannot activate';");
        assert_eq!(out.errors,0,"{}",page.report());assert_eq!(doc.nodes.len(),nodes);assert_eq!(page.state.dom.created,created);assert!(!page.has_host_tasks());
        // Names valid under the current element rule now have real native data.
        // Namespace/registry/activation refusals above still publish no native nodes.
        let out=page.console_eval(&mut doc,&mut forms,"var first=document.createElementNS(ns,'div=valid'),second=document.createElementNS(ns,'élement');if(first.localName!=='div=valid'||second.localName!=='élement'||first.namespaceURI!==ns||second.cloneNode().localName!=='élement')throw 'actual valid names';");
        assert_eq!(out.errors,0,"{}",page.report());
        assert!(super::super::script_attribute_names::validate_element_namespace(Some("urn:original"),"div=valid").is_ok());
        let err=super::super::script_attribute_names::validate_element_namespace(None,"xml:div=valid").unwrap_err();assert_eq!(err.0,"NamespaceError");
    }
    #[test]
    fn namespaced_creation_small_profiles_rollback_and_names_exceed_old_128_bytes() {
        let(mut doc,mut forms,mut page,result)=start("var ns='http://www.w3.org/1999/xhtml';");assert_eq!(result.errors,0);
        let before=doc.nodes.len();let retained=page.state.retained;let old_nodes=page.state.node_limit;page.state.node_limit=before;
        let result=page.console_eval(&mut doc,&mut forms,"document.createElementNS(ns,'div');");assert_eq!(result.errors,1);assert_eq!(doc.nodes.len(),before);assert_eq!(page.state.retained,retained);
        page.state.node_limit=old_nodes;let old_retained=page.state.retained_limit;page.state.retained_limit=retained+2;
        let result=page.console_eval(&mut doc,&mut forms,"document.createElementNS(ns,'div');");assert_eq!(result.errors,1);assert_eq!(doc.nodes.len(),before);assert_eq!(page.state.retained,retained);
        page.state.retained_limit=old_retained;
        let old_states=page.state.node_state_bytes();let old_core=doc.nodes.capacity();
        let source=format!("var name='{}';var element=document.createElementNS(ns,name);if(element.localName!==name)throw 'name truncated';", "n".repeat(512));
        let result=page.console_eval(&mut doc,&mut forms,&source);assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.nodes.len(),before+1);assert_eq!(page.state.retained,retained+512+page.state.node_state_bytes()-old_states+(doc.nodes.capacity()-old_core)*size_of::<Node>());assert!(!page.has_host_tasks());
    }
}

#[cfg(test)]
mod noscript_loader_context_tests {
    use super::*;
    #[test]
    fn noscript_loader_context_native_raw_reads_keep_resource_mutation_refusal_and_recover() {
        let mut d=crate::html::parse_loaded_document_with_scripting("<body><noscript id=fallback><img id=hidden src=unused><script>bad()</script></noscript><p id=out>Real</p>",true,&||Ok(())).unwrap();
        let mut f=Forms::new(&d);let mut p=Page::new();let location=crate::navigation::address("https://noscript-context.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&location);p.set_resource_base(&location);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
        p.begin_job();p.runtime.execute("var fallback=document.getElementById('fallback'),old=fallback.firstChild,blocker=document.createElement('span'),watch=new MutationObserver(function(){});watch.observe(fallback,{childList:true});if(document.getElementById('hidden')!==null||document.querySelectorAll('noscript').length!==1||old.nodeType!==3||!old.data.includes('<img')||fallback.textContent!==old.data)throw 'actual native raw noscript reads';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap();
        let before=format!("{:?}",d.nodes);let commits=p.state.dom_commits;
        p.begin_job();let error=p.runtime.execute("fallback.appendChild(blocker);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("inert resource subtrees"),"{error}");
        assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(p.state.dom_commits,commits);
        p.begin_job();p.runtime.execute("if(fallback.firstChild!==old||watch.takeRecords().length||blocker.parentNode!==null)throw 'protected noscript tree unchanged';document.getElementById('out').textContent='Recovered';if(fallback.textContent!==old.data||document.getElementById('out').textContent!=='Recovered')throw 'native read recovery';",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap();
        assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
    }
}

#[cfg(test)]
mod noscript_host_retirement_tests {
 use super::*;
 fn fixture(raw:bool)->(Document,Forms,Page){let source="<body><div id=from><noscript id=fallback><img id=fake src=missing><script>window.bad=1;</script>&amp;</noscript></div><div id=to></div><p id=out>Real</p>";let mut d=if raw{crate::html::parse_loaded_document_with_scripting(source,true,&||Ok(())).unwrap()}else{crate::html::parse(source)};d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();let l=crate::navigation::address("https://noscript-host.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&l);p.set_resource_base(&l);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
 fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
 #[test]
 fn noscript_host_retirement_whole_text_host_moves_retires_and_reconnects_with_actual_records(){
  let(mut d,mut f,mut p)=fixture(true);run(&mut d,&mut f,&mut p,r#"var from=document.getElementById('from'),to=document.getElementById('to'),host=document.getElementById('fallback'),text=host.firstChild,raw=text.data,watch=new MutationObserver(function(){});watch.observe(from,{childList:true});watch.observe(to,{childList:true});to.appendChild(host);var records=watch.takeRecords();if(from.childNodes.length||to.firstChild!==host||host.firstChild!==text||text.parentNode!==host||text.data!==raw||host.ownerDocument!==document||records.length!==2||records[0].target!==from||records[0].removedNodes[0]!==host||records[1].target!==to||records[1].addedNodes[0]!==host||document.getElementById('fake')!==null||window.bad!==undefined)throw 'whole raw host move';to.innerHTML='<p id=safe>Safe</p>';records=watch.takeRecords();if(host.parentNode!==null||host.firstChild!==text||text.parentNode!==host||host.textContent!==raw||host.innerHTML!==raw||document.getElementById('fallback')!==null||records.length!==1||records[0].removedNodes[0]!==host||records[0].addedNodes[0]!==document.getElementById('safe'))throw 'whole raw host retirement';from.appendChild(host);records=watch.takeRecords();if(document.getElementById('fallback')!==host||host.firstChild!==text||records.length!==1||records[0].addedNodes[0]!==host||window.bad!==undefined)throw 'whole raw host reconnect';from.removeChild(host);records=watch.takeRecords();if(host.parentNode!==null||text.data!==raw||records.length!==1||records[0].removedNodes[0]!==host)throw 'whole raw host removal';"#);assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
 }
 #[test]
 fn noscript_host_retirement_interior_and_nontext_fallback_guards_remain_atomic(){
  let(mut d,mut f,mut p)=fixture(true);run(&mut d,&mut f,&mut p,"var host=document.getElementById('fallback'),text=host.firstChild,blocker=document.createElement('span'),watch=new MutationObserver(function(){});watch.observe(host,{childList:true,characterData:true,subtree:true});");p.state.rebuild(&d).unwrap();let before=format!("{:?}",d.nodes);let commits=p.state.dom_commits;
  for code in ["host.appendChild(blocker);"]{p.begin_job();let error=p.runtime.execute(code,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("inert resource subtrees"),"{error}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(p.state.dom_commits,commits);p.begin_job();run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||blocker.parentNode!==null||host.firstChild!==text)throw 'interior unchanged';");}
  p.begin_job();run(&mut d,&mut f,&mut p,"text.data='changed';var changed=watch.takeRecords();if(host.firstChild!==text||text.parentNode!==host||text.data!=='changed'||host.textContent!=='changed'||blocker.parentNode!==null||changed.length!==1||changed[0].type!=='characterData'||changed[0].target!==text)throw 'actual direct Text edit replaces former refusal';");
  p.begin_job();run(&mut d,&mut f,&mut p,"host.innerHTML='<b>changed</b>';var replaced=watch.takeRecords();if(host.firstChild===text||host.firstChild.nodeType!==3||host.firstChild.data!=='<b>changed</b>'||text.parentNode!==null||text.data!=='changed'||replaced.length!==1||replaced[0].target!==host||replaced[0].removedNodes[0]!==text||replaced[0].addedNodes[0]!==host.firstChild||blocker.parentNode!==null)throw 'actual raw markup replacement';");
  let(mut d,mut f,mut p)=fixture(false);run(&mut d,&mut f,&mut p,"var host=document.getElementById('fallback'),to=document.getElementById('to');");let before=format!("{:?}",d.nodes);let commits=p.state.dom_commits;p.begin_job();let error=p.runtime.execute("to.appendChild(host);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("loaded resources"),"{error}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(p.state.dom_commits,commits);p.begin_job();run(&mut d,&mut f,&mut p,"if(host.parentNode!==document.getElementById('from')||to.childNodes.length||document.getElementById('fake')!==null)throw 'nontext guarded';document.getElementById('out').textContent='Recovered';");
 }
 #[test]
 fn noscript_host_retirement_move_quotas_preserve_tree_records_and_recover(){
  let(mut d,mut f,mut p)=fixture(true);run(&mut d,&mut f,&mut p,"var from=document.getElementById('from'),to=document.getElementById('to'),host=document.getElementById('fallback'),text=host.firstChild,watch=new MutationObserver(function(){});watch.observe(from,{childList:true});watch.observe(to,{childList:true});");p.state.rebuild(&d).unwrap();let before=format!("{:?}",d.nodes);let commits=p.state.dom_commits;let limit=p.state.retained_limit;
  for mode in 0..3{p.begin_job();match mode{0=>p.state.copy_work=0,1=>p.state.host_work=0,_=>p.state.retained_limit=p.state.retained};let error=p.runtime.execute("to.appendChild(host);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();let category=error.to_ascii_lowercase();assert!(match mode{0=>category.contains("dom string work limit"),1=>category.contains("dom work limit"),_=>category.contains("allowance")||category.contains("retained")||category.contains("storage")},"{mode}: {error}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(p.state.dom_commits,commits);p.state.retained_limit=limit;p.begin_job();run(&mut d,&mut f,&mut p,"if(host.parentNode!==from||host.firstChild!==text||to.childNodes.length||watch.takeRecords().length)throw 'move refusal atomic';");}
  p.begin_job();run(&mut d,&mut f,&mut p,"to.appendChild(host);if(host.parentNode!==to||host.firstChild!==text||watch.takeRecords().length!==2||window.bad!==undefined)throw 'fresh move recovery';");assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
 }
}

#[cfg(test)]
#[path="script_noscript_character_data_tests.rs"]
mod noscript_character_data_tests;

#[cfg(test)]
#[path="script_noscript_text_algorithms_tests.rs"]
mod noscript_text_algorithms_tests;

#[cfg(test)]
#[path="script_noscript_text_children_tests.rs"]
mod noscript_text_children_tests;

#[cfg(test)]
#[path="script_noscript_variadic_text_tests.rs"]
mod noscript_variadic_text_tests;

#[cfg(test)]
mod created_video_tree_tests {
    use super::*;

    #[test]
    fn inert_created_video_connects_once_without_exposing_loaded_media_mutation() {
        let mut doc = crate::html::parse("<html><body><p id=after>After</p></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let result = page.console_eval(&mut doc, &mut forms, r#"
var after=document.getElementById('after'),video=document.createElement('video');
if(video.parentNode!==null||video.isConnected)throw 'initial video state';
document.body.insertBefore(video,after);
if(video.parentNode!==document.body||!video.isConnected||video.nextSibling!==after)throw 'connected video order';
var host=document.createElement('div');
document.body.insertBefore(host,after);
host.appendChild(video);
if(video.parentNode!==host||!video.isConnected)throw 'idle video relocation';
var destination=document.createElement('div');
document.body.insertBefore(destination,after);
destination.appendChild(host);
if(video.parentNode!==host||!video.isConnected||host.parentNode!==destination)throw 'idle video subtree relocation';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
        let refused = page.console_eval(&mut doc, &mut forms, "host.removeChild(video);");
        assert_eq!(refused.errors, 1, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms, r#"
if(video.parentNode!==host||!video.isConnected)throw 'idle video removed';
var audio=document.createElement('audio');
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
        let refused = page.console_eval(&mut doc, &mut forms, "document.body.insertBefore(audio,video);");
        assert_eq!(refused.errors, 1, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms,
            "if(audio.parentNode!==null||audio.isConnected)throw 'unsupported audio inserted';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }
}

#[cfg(test)]
mod child_edge_work_tests {
    use super::*;

    #[test]
    fn child_edges_charge_only_nodes_examined() {
        let mut markup = String::from("<html><body><div id=host>");
        for _ in 0..128 { markup.push_str("<span></span>"); }
        markup.push_str("</div></body></html>");
        let mut doc = crate::html::parse(&markup);
        doc.scripting_enabled = true;
        let host = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("host")).unwrap();
        let expected_first = doc.nodes[host].children[0];
        let expected_last = *doc.nodes[host].children.last().unwrap();
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        page.begin_job();
        page.state.rebuild(&doc).unwrap();
        for (property, expected) in [("firstChild", expected_first), ("lastChild", expected_last)] {
            let before = page.state.host_work;
            let value = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }
                .dom_get(node_handle(host), property).unwrap();
            assert!(matches!(value, Some(Value::Host(child)) if child == node_handle(expected)));
            assert_eq!(before - page.state.host_work, 1, "{property} must charge one inspected child");
        }
    }
}
