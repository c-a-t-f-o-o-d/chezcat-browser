//! Real, bounded initial blank contexts. No child navigation, DOM writes or
//! painting is claimed. Only authored-hidden, created frames without navigation enter.
//! https://html.spec.whatwg.org/multipage/iframe-embed-object.html
use super::*;

pub(super) fn accessor(method: &str) -> Option<(&'static str, bool)> {
    match method {
        crate::javascript::IFRAME_SRC_GET => Some(("src", false)),
        crate::javascript::IFRAME_SRC_SET => Some(("src", true)),
        crate::javascript::IFRAME_SANDBOX_GET => Some(("sandbox", false)),
        crate::javascript::IFRAME_SANDBOX_SET => Some(("sandbox", true)),
        _ => None,
    }
}

const FRAME_BASE: u32 = 512;
const FRAME_STRIDE: u32 = 16;
const MAX_BLANK_FRAMES: usize = 8;

pub(super) struct BlankFrame {
    clock_origin: Instant,
    owner: usize,
    connected: bool,
    broadcast_connected: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    last_activation: Option<Instant>,
    document: Document,
    origin: crate::url::Origin,
    base: crate::navigation::Location,
    policy: crate::csp::PolicySet,
    scripts_allowed: bool,
    observable_load: bool,
}

impl State {
    // Native activation reaches existing same-origin descendant Windows. A new
    // initial blank Window starts inactive, and detached/foreign frames receive
    // no notification. Child painting/input/navigation remain unsupported.
    pub(super) fn notify_blank_frame_activation(&mut self, now: Instant) {
        for frame in &mut self.blank_frames {
            if frame.connected && self.origin.as_ref() == Some(&frame.origin) {
                frame.last_activation = Some(now);
            }
        }
    }

    pub(super) fn incumbent_has_transient_activation(&self, now: Instant) -> bool {
        if self.navigation_incumbent == Some(WINDOW) {return self.has_transient_activation(now);}
        self.navigation_incumbent.and_then(frame_handle)
            .filter(|(_, offset)| *offset == 0)
            .and_then(|(index, _)| self.blank_frames.get(index))
            .is_some_and(|frame| Self::activation_is_live(frame.last_activation, now))
    }
}

pub(super) fn blank_window_connected(frames: &[BlankFrame], handle: u32) -> bool {
    frame_handle(handle).is_some_and(|(index, offset)| {
        offset == 0 && frames.get(index).is_some_and(|frame| frame.connected)
    })
}

fn window(index: usize) -> u32 { FRAME_BASE + index as u32 * FRAME_STRIDE }
fn frame_handle(handle: u32) -> Option<(usize, u32)> {
    (FRAME_BASE..FRAME_BASE + MAX_BLANK_FRAMES as u32 * FRAME_STRIDE).contains(&handle)
        .then(|| (((handle - FRAME_BASE) / FRAME_STRIDE) as usize, (handle - FRAME_BASE) % FRAME_STRIDE))
}
/// The node of a child document that a handle stands for.
pub(super) fn frame_node(state: &State, handle: u32) -> Option<&Node> {
    let (index, offset) = frame_handle(handle)?;
    let node = match offset { 1 => 0, 4..=6 => (offset - 3) as usize, _ => return None };
    state.blank_frames.get(index)?.document.nodes.get(node)
}
fn document_node(index: usize, node: usize) -> u32 {
    if node == 0 { window(index) + 1 } else { window(index) + 3 + node as u32 }
}

impl Bridge<'_> {
    pub(super) fn frame_light_dom_element(&self, handle: u32) -> Result<(), String> {
        let (index, offset) = frame_handle(handle).ok_or("Unknown child Element.")?;
        self.frame_window_access(self.state.navigation_incumbent.or(Some(WINDOW)), window(index))?;
        let frame = self.state.blank_frames.get(index).ok_or("Unknown child document.")?;
        if !frame.connected || !self.frame_element_sibling_receiver(handle)
            || frame.document.nodes[(offset - 3) as usize].namespace != crate::html::Namespace::Html
        {
            return Err("Child Element is outside the supported blank document.".into());
        }
        Ok(())
    }

    pub(super) fn frame_element_sibling_receiver(&self,handle:u32)->bool {
        let Some((index,offset))=frame_handle(handle) else {return false;};
        if !matches!(offset,4..=6) {return false;}
        self.state.blank_frames.get(index).and_then(|frame|frame.document.nodes.get((offset-3) as usize))
            .is_some_and(|node|matches!(node.kind,NodeKind::Element {..}))
    }

    pub(super) fn frame_element_sibling(&mut self,handle:u32,next:bool)->Result<Value,String> {
        let(index,offset)=frame_handle(handle).ok_or("Unknown blank sibling receiver.")?;
        self.frame_window_access(self.state.navigation_incumbent.or(Some(WINDOW)),window(index))?;
        if !self.frame_element_sibling_receiver(handle) {return Err("Blank element sibling getter requires a genuine Element.".into());}
        let nodes=self.state.blank_frames.get(index).ok_or("Unknown blank sibling context.")?.document.nodes.len();
        self.state.work(nodes.saturating_mul(2))?;
        let edges=self.state.blank_frames[index].document.nodes.iter().map(|node|node.children.len()).sum::<usize>();
        self.state.work(edges.saturating_mul(3))?;
        let frame=self.state.blank_frames.get(index).ok_or("Unknown blank sibling context.")?;
        if !frame.connected {return Err("Retained child sibling browsing-context teardown is not implemented.".into());}
        let node=(offset-3) as usize;
        if frame.document.nodes[node].namespace!=crate::html::Namespace::Html {return Err("Blank sibling receiver has unknown namespace provenance.".into());}
        let mut parent=None;
        for (id,item) in frame.document.nodes.iter().enumerate() {
            if item.children.contains(&node) {
                if parent.replace(id).is_some() {return Err("Repeated blank sibling parent.".into());}
            }
        }
        let Some(parent)=parent else {return Ok(Value::Null);};
        let siblings=&frame.document.nodes[parent].children;
        let mut position=None;
        for (at,&child) in siblings.iter().enumerate() {
            if child>=frame.document.nodes.len() {return Err("Invalid blank sibling child index.".into());}
            if child==node && position.replace(at).is_some() {return Err("Repeated blank sibling receiver.".into());}
        }
        let at=position.ok_or("Blank sibling receiver is absent from its parent.")?;
        let count=if next {siblings.len()-at-1}else{at};
        for skip in 0..count {
            let child=siblings[if next {at+1+skip}else{at-1-skip}];
            let item=&frame.document.nodes[child];
            if item.namespace==crate::html::Namespace::UnknownForeign {return Err("Blank sibling has unknown namespace provenance.".into());}
            match item.kind {
                NodeKind::Element {..}=>{
                    let result=document_node(index,child);
                    if !self.frame_element_sibling_receiver(result) {return Err("Blank sibling identity is outside supported handles.".into());}
                    return Ok(Value::Host(result));
                },
                NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentType(_) => {},
                NodeKind::DocumentFragment=>return Err("Invalid blank sibling container.".into()),
            }
        }
        Ok(Value::Null)
    }

    pub(super) fn event_timestamp(&self,owner:u32,now:Instant)->Result<f64,String> {
        if owner==WINDOW {return Ok(self.state.clock_ms(now));}
        let(index,offset)=frame_handle(owner).ok_or("Unknown Event owner Window.")?;
        if offset!=0 {return Err("Event owner is not a Window.".into());}
        let frame=self.state.blank_frames.get(index).ok_or("Event owner Window is unavailable.")?;
        Ok(now.saturating_duration_since(frame.clock_origin).as_millis() as f64)
    }
    /// Classify only existing initial-blank Element handles. This metadata
    /// does not authorize access; every caller still validates the real owner.
    pub(super) fn frame_concrete_html_interface(&self, handle: u32) -> Option<&'static str> {
        let (index, offset) = frame_handle(handle)?;
        if !matches!(offset, 4..=6) { return None; }
        let frame = self.state.blank_frames.get(index)?;
        let node = (offset - 3) as usize;
        let item = frame.document.nodes.get(node)?;
        if item.namespace != crate::html::Namespace::Html
            || !matches!(item.kind, NodeKind::Element { .. }) {
            return None;
        }
        crate::javascript::ordinary_html_interface(tag(&frame.document, node))
    }

    // Only the genuinely represented, connected initial child tree is admitted.
    // Callers retain the native owner/origin check before using this metadata.
    pub(super) fn frame_traversal_node_type(&self, handle:u32)->Option<u32> {
        let (index, offset) = frame_handle(handle)?;
        let frame = self.state.blank_frames.get(index).filter(|frame| frame.connected)?;
        let node = match offset { 1 => 0, 4..=6 => (offset - 3) as usize, _ => return None };
        let item = frame.document.nodes.get(node)?;
        if node == 0 { Some(9) }
        else { matches!(item.kind, NodeKind::Element { .. }).then_some(1) }
    }

    pub(super) fn active_frame_document(&self,handle:u32)->bool {
        frame_handle(handle).is_some_and(|(index,offset)| offset==1
            && self.state.blank_frames.get(index).is_some_and(|frame|frame.connected))
    }

    pub(super) fn frame_node_interface(&self,handle:u32)->Option<&'static str> {
        let(index,offset)=frame_handle(handle)?;let frame=self.state.blank_frames.get(index)?;
        if offset==7 {return frame.connected.then_some("History");}
        if offset==1 {return Some(if frame.connected {"Document"}else{"Node"});}
        if !matches!(offset,4..=6) {return None;}
        let node=frame.document.nodes.get((offset-3) as usize)?;
        Some(if matches!(node.kind,NodeKind::Element {..}) {
            if node.namespace==crate::html::Namespace::Html {
                self.frame_concrete_html_interface(handle).unwrap_or("HTMLElement")
            } else if node.namespace==crate::html::Namespace::Svg {"SVGElement"}
            else if crate::html::is_mathml(node) {"MathMLElement"}
            else {"Element"}
        } else {"Node"})
    }
    pub(super) fn frame_location_owner(&self,handle:u32)->Option<u32>{let(index,offset)=frame_handle(handle)?;(offset==2&&self.state.blank_frames.get(index).is_some()).then(||window(index))}
    pub(super) fn frame_ancestor_origin(&self, handle: u32) -> Option<String> {
        let (index, offset) = frame_handle(handle)?;
        (offset == 8 && self.state.blank_frames.get(index).is_some())
            .then(|| self.state.origin.as_ref().map(ToString::to_string))
            .flatten()
    }
    pub(super) fn frame_instance_window(&self, handle:u32) -> Option<u32> {
        let (index,offset)=frame_handle(handle)?;
        let frame=self.state.blank_frames.get(index)?;
        (matches!(offset,0..=2|8) || offset==7 && frame.connected
            || matches!(offset,4..=6) && (offset-3) < frame.document.nodes.len() as u32)
            .then(||window(index))
    }

    pub(super) fn frame_child_node_handle(&self,owner:u32,node:usize)->Result<u32,String> {
        let(index,offset)=frame_handle(owner).ok_or("Unknown child Window.")?;
        let frame=self.state.blank_frames.get(index).ok_or("Unknown child document.")?;
        if offset!=0||node>=frame.document.nodes.len()||node>3{return Err("Child node is outside the supported initial blank document.".into());}
        Ok(document_node(index,node))
    }

    pub(super) fn frame_node_child(&self, handle: u32, index: usize) -> Option<u32> {
        let child = *frame_node(self.state, handle)?.children.get(index)?;
        Some(document_node(frame_handle(handle)?.0, child))
    }

    pub(super) fn frame_contains_node(&self, handle: u32) -> Option<(u32, usize)> {
        let (index, offset) = frame_handle(handle)?;
        let node = match offset { 1 => 0, 4..=6 => (offset - 3) as usize, _ => return None };
        let frame = self.state.blank_frames.get(index)?;
        frame.document.nodes.get(node).map(|_| (window(index), node))
    }

    pub(super) fn contains_child_document(&self, owner: u32) -> Result<&Document, String> {
        let (index, 0) = frame_handle(owner).ok_or("Unknown child document owner.")? else {
            return Err("Expected the owning child Window.".into());
        };
        self.frame_window_access(self.state.navigation_incumbent.or(Some(WINDOW)), owner)?;
        let frame = self.state.blank_frames.get(index).ok_or("Unknown child document.")?;
        if !frame.connected {
            return Err("Retained child document teardown is unavailable.".into());
        }
        Ok(&frame.document)
    }

    pub(super) fn contains_node_identity(
        &self, handle: u32,
    ) -> Result<script_node_contains::ContainsNode, (&'static str, String)> {
        use script_node_contains::ContainsNode;
        let caller = self.state.navigation_incumbent;
        if let Some((owner, node)) = self.frame_contains_node(handle) {
            self.frame_window_access(caller.or(Some(WINDOW)), owner)
                .map_err(|message| ("SecurityError", message))?;
            self.contains_child_document(owner).map_err(|message| ("NotSupportedError", message))?;
            return Ok(ContainsNode::Child { owner, node });
        }
        if caller.is_some_and(|window| window != WINDOW) {
            self.frame_window_access(caller, WINDOW).map_err(|message| ("SecurityError", message))?;
        }
        if handle == DOCUMENT { return Ok(ContainsNode::Main(0)); }
        if self.attr_receiver(handle) { return Ok(ContainsNode::Attr); }
        if self.inert_node_type(handle).is_some(){return Ok(ContainsNode::Inert);}
        node_index(handle).filter(|&node| self.dom_accessible(node)).map(ContainsNode::Main)
            .ok_or_else(|| ("TypeError", "Node.contains requires a genuine accessible Node.".into()))
    }

    pub(super) fn frame_position_path(&mut self, handle: u32) -> Option<Result<super::script_position::PositionPath, String>> {
        let (index, offset) = frame_handle(handle)?;
        Some((|| {
            self.frame_window_access(Some(WINDOW), window(index))?;
            if !matches!(offset, 1 | 4..=6) { return Err("Invalid blank Node position handle.".into()); }
            // The immutable child document bounds every possible path. Admit
            // its scratch before allocating; no source/identity is published.
            let count=self.state.blank_frames.get(index).ok_or("Unknown blank Node context.")?.document.nodes.len();
            self.state.copies(count.checked_mul(size_of::<usize>()).ok_or("Blank Node position metadata overflow.")?)?;
            let frame = self.state.blank_frames.get(index).ok_or("Unknown blank Node context.")?;
            let mut node = if offset == 1 { 0 } else { (offset - 3) as usize };
            if node >= frame.document.nodes.len() { return Err("Invalid blank Node position index.".into()); }
            let mut work = 1usize;
            let mut steps = Vec::new();
            for _ in 0..frame.document.nodes.len() {
                work = work.saturating_add(frame.document.nodes.len()).saturating_add(frame.document.nodes.iter().map(|node| node.children.len()).sum::<usize>());
                let parent = frame.document.nodes.iter().position(|parent| parent.children.contains(&node));
                let Some(parent) = parent else {
                    if node != 0 { return Err("Disconnected blank Node metadata is unsupported.".into()); }
                    steps.reverse();
                    self.state.work(work)?;
                    return Ok(super::script_position::PositionPath { root: window(index)+1, steps, attribute: None });
                };
                let ordinal = frame.document.nodes[parent].children.iter().position(|&child| child == node).unwrap();
                steps.try_reserve(1).map_err(|_| "Unable to allocate blank Node position path.")?;
                steps.push(ordinal);
                node = parent;
            }
            Err("Cyclic blank Node position metadata.".into())
        })())
    }

    pub(super) fn frame_context(&self, handle: u32) -> Option<crate::javascript::WindowContext> {
        let (index, offset) = frame_handle(handle)?;
        (offset == 0 && index < self.state.blank_frames.len()).then(|| crate::javascript::WindowContext {
            document: window(index) + 1, location: window(index) + 2,
        })
    }

    pub(super) fn frame_window_connected(&self, window: u32) -> bool {
        frame_handle(window).and_then(|(index, _)| self.state.blank_frames.get(index)).is_some_and(|frame| frame.connected)
    }

    /// The origin of the document that a window shows or showed last.
    pub(super) fn window_origin(&self, window: u32) -> Option<&crate::url::Origin> {
        if window == WINDOW { return self.state.origin.as_ref(); }
        frame_handle(window).filter(|&(_, offset)| offset == 0)
            .and_then(|(index, _)| self.state.blank_frames.get(index)).map(|frame| &frame.origin)
    }

    pub(super) fn child_broadcast_connection(&mut self, handle: u32)
        -> Result<std::sync::Arc<std::sync::atomic::AtomicBool>, String>
    {
        let (index, _) = frame_handle(handle).filter(|&(_, offset)| offset == 0)
            .ok_or("Invalid BroadcastChannel child Window.")?;
        let frame = self.state.blank_frames.get(index).filter(|frame| frame.connected)
            .ok_or("BroadcastChannel child document retired.")?;
        if let Some(connection) = &frame.broadcast_connected {
            return Ok(connection.clone());
        }
        // Two Arc counters plus the flag and alignment, accounted for once per
        // admitted frame and retained for that frame's page lifetime.
        self.state.replace_bytes(0, 3 * size_of::<usize>())?;
        let connection = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        self.state.blank_frames[index].broadcast_connected = Some(connection.clone());
        Ok(connection)
    }

    pub(super) fn child_frame_document_active(&self, handle: u32) -> bool {
        frame_handle(handle).filter(|(_, offset)| *offset == 0)
            .and_then(|(index, _)| self.state.blank_frames.get(index))
            .is_some_and(|frame| frame.connected)
    }

    pub(super) fn window_relationship_access(&self, target: u32) -> Result<(), String> {
        let caller = self.state.navigation_incumbent.unwrap_or(WINDOW);
        if caller == WINDOW && target == WINDOW { return Ok(()); }
        self.frame_window_access(Some(caller), target)
    }

    pub(super) fn frame_window_access(&self, caller: Option<u32>, target: u32) -> Result<(), String> {
        let caller = caller.and_then(|window| self.window_origin(window));
        if caller.is_some() && caller == self.window_origin(target) { Ok(()) }
        else { Err("Foreign Window access requires a verified same-origin context.".into()) }
    }

    pub(super) fn frame_eval(&self, handle: u32) -> Option<Result<bool, String>> {
        let (index, offset) = frame_handle(handle)?;
        Some(if offset != 0 { Err("String compilation requires a Window context.".into()) }
        else { self.state.blank_frames.get(index).ok_or_else(|| "Unknown blank Window.".into())
            .map(|frame| frame.scripts_allowed && frame.policy.allows_eval().is_ok()) })
    }

    pub(super) fn frame_native_property(&self, handle: u32, name: &str) -> bool {
        // EventTarget methods belong to the child's canonical prototype chain.
        // Keep ordinary replacement/deletion observable after owner validation.
        self.frame_context(handle).is_some() && !matches!(name,"addEventListener"|"removeEventListener"|"dispatchEvent")
            && (self.owns_global_property(name)
            || matches!(name, "parent" | "top" | "frameElement" | "closed" | "length" | "origin"
                | "setTimeout" | "clearTimeout" | "fetch" | "frames" | "onmessage" | "onmessageerror"))
    }

    pub(super) fn frame_content(&self, node: usize, property: &str) -> Option<Value> {
        if tag(self.doc, node) != "iframe" || !matches!(property, "contentWindow" | "contentDocument") { return None; }
        Some(self.state.blank_frames.iter().enumerate().rev()
            .find(|(_, frame)| frame.owner == node && frame.connected)
            .filter(|(_, frame)| property != "contentDocument" || self.state.origin.as_ref() == Some(&frame.origin))
            .map_or(Value::Null, |(index, _)| Value::Host(window(index) + u32::from(property == "contentDocument"))))
    }

    pub(super) fn live_blank_frame(&self, node: usize) -> bool {
        self.state.blank_frames.iter().any(|frame| frame.owner == node && frame.connected)
    }

    pub(super) fn validate_blank_frame(&mut self, node: usize) -> Result<(), String> {
        if !self.state.dom.created.contains(&node) || !self.doc.nodes[node].children.is_empty()
            || self.doc.attr(node, "src").is_some_and(|src| !src.eq_ignore_ascii_case("about:blank"))
            || self.doc.attr(node, "srcdoc").is_some()
        { return Err("Only created initial blank iframes without child navigation, srcdoc or children are implemented.".into()); }
        if let Some(sandbox) = self.doc.attr(node, "sandbox") {
            // An opaque sandbox origin cannot borrow the parent's Window and
            // Document. Keep script-enabled sandbox combinations outside this
            // bounded child lifecycle until their full policy is represented.
            let same_origin = sandbox.split_ascii_whitespace().any(|token| token.eq_ignore_ascii_case("allow-same-origin"));
            let scripts = sandbox.split_ascii_whitespace().any(|token| token.eq_ignore_ascii_case("allow-scripts"));
            if !same_origin || scripts {
                return Err("Sandboxed initial blank frames require same-origin without scripts.".into());
            }
        }
        if self.doc.attr(node, "hidden").is_none()
            && !matches!(self.get_style(node, "display")?, Value::String(display) if display.eq_ignore_ascii_case("none"))
        { return Err("Blank iframe painting is unavailable; an authored hidden attribute or inline display:none is required.".into()); }
        Ok(())
    }

    pub(super) fn prepare_blank_frames(&mut self, nodes: &[usize], connected: bool, parent: usize) -> Result<Vec<BlankFrame>, String> {
        let owners: Vec<_> = nodes.iter().copied().filter(|&node| self.created_frame(node)).collect();
        if !connected || owners.is_empty() { return Ok(Vec::new()); }
        self.state.dynamic.policy.check_script_sandbox()?;
        if owners.len() != 1 || nodes.len() != 1 {
            return Err("Only direct insertion of one initial blank iframe is implemented.".into());
        }
        self.validate_blank_frame(owners[0])?;
        if self.state.blank_frames.len().saturating_add(owners.len()) > MAX_BLANK_FRAMES {
            return Err("Blank frame context limit reached (8 retained contexts).".into());
        }
        self.check_node_limit(owners.len() * 4)?;
        let (Some(location), Some(origin)) = (&self.state.location, &self.state.origin) else {
            return Err("Blank frames require a committed document.".into());
        };
        let base = self.state.dynamic.base.as_ref().unwrap_or(&location.source);
        let bytes = owners.len().saturating_mul(self.state.dynamic.policy.clone_work_bytes()
            .saturating_add(origin.bytes().saturating_add(base.display().len()).saturating_mul(4))
            .saturating_add(std::mem::size_of::<BlankFrame>() + 4 * std::mem::size_of::<Node>() + 64));
        // The initial blank load is dispatched before appendChild returns. A
        // retained native Event is only needed when a listener on its path
        // can observe the nonbubbling event.
        let owner = owners[0];
        let mut observable_load = self.state.listeners.iter().any(|listener|
            listener.event == "load" && listener.target == node_handle(owner));
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            self.state.work(1)?;
            observable_load |= self.state.listeners.iter().any(|listener|
                listener.event == "load" && listener.target == node_handle(node) && listener.options.capture);
            ancestor = self.doc.nodes.parent(node);
        }
        observable_load |= self.state.listeners.iter().any(|listener|
            listener.event == "load" && listener.options.capture && matches!(listener.target, WINDOW | DOCUMENT));
        if self.state.pending_blank_frame_load.is_some() {
            return Err("A previous initial blank load has not finished dispatching.".into());
        }
        if observable_load && self.state.created_event_limit_reached() {
            return Err("Constructed Event allowance exceeded for initial blank load.".into());
        }
        self.state.work(owners.len() * 4)?;
        self.state.replace_bytes(0, bytes)?;
        // A blank document has the origin and the base of its creator.
        let origin = self.state.origin.clone().unwrap();
        let base = self.state.dynamic.base.clone().unwrap_or_else(|| self.state.location.as_ref().unwrap().source.clone());
        Ok(owners.into_iter().map(|owner| {
            let scripts_allowed = self.doc.attr(owner, "sandbox").is_none_or(|sandbox|
                sandbox.split_ascii_whitespace().any(|token| token.eq_ignore_ascii_case("allow-scripts")));
            let mut document = crate::html::parse("<html><head></head><body></body></html>");
            document.mode=crate::html::DocumentMode::NoQuirks;
            document.scripting_enabled = self.doc.scripting_enabled && scripts_allowed;
            BlankFrame { clock_origin:Instant::now(),owner, connected: true, broadcast_connected: None, last_activation: None, document, origin: origin.clone(), base: base.clone(),
                policy: self.state.dynamic.policy.clone(), scripts_allowed, observable_load }
        }).collect())
    }

    pub(super) fn commit_blank_frames(&mut self, descendants: &[usize], frames: Vec<BlankFrame>) {
        let mut disconnected = false;
        for frame in &mut self.state.blank_frames {
            if frame.connected && descendants.contains(&frame.owner) {
                frame.connected = false;
                disconnected = true;
                if let Some(connection) = frame.broadcast_connected.take() {
                    connection.store(false, std::sync::atomic::Ordering::Release);
                }
            }
        }
        if disconnected {
            self.retire_blank_window_message_tasks();
            self.schedule_disconnected_session_broadcasts();
        }
        let pending_load = frames.iter().find(|frame| frame.observable_load).map(|frame| frame.owner);
        self.state.blank_frame_nodes += frames.iter().map(|frame| frame.document.nodes.len()).sum::<usize>();
        self.state.blank_frames.extend(frames);
        // Delivery is drained in the same interpreter job, before the host
        // appendChild call returns to script. Never defer or fabricate a fetch.
        if let Some(owner) = pending_load {
            debug_assert!(self.state.pending_blank_frame_load.is_none());
            self.state.pending_blank_frame_load = Some(owner);
        }
    }

    pub(super) fn begin_pending_blank_frame_load(&mut self) -> Result<Option<usize>, String> {
        let Some(owner) = self.state.pending_blank_frame_load.take() else { return Ok(None); };
        self.begin_trusted_base_event(node_handle(owner), "load").map(Some)
    }

    pub(super) fn frame_attribute_guard(&mut self, node: usize, name: &str) -> Result<(), String> {
        // A parsed placeholder or a detached element without a browsing context
        // can reflect src as data. Never retarget a live or retired context.
        if name == "src" && self.iframe_srcdoc_property(node) {
            self.charge_frame_attributes(node)?;
            self.state.work(self.state.blank_frames.len())?;
            if self.state.blank_frames.iter().any(|frame| frame.owner == node)
                || self.doc.attr(node, "srcdoc").is_some()
                || self.doc.attr(node, "sandbox").is_some()
            {
                self.state.log("The new address of a frame is stored. This frame does not load it yet.");
            }
            return Ok(());
        }
        if tag(self.doc,node)=="iframe" && name=="srcdoc" {
            let connected=self.doc.nodes.connected(node);
            let created=self.state.dom.created.contains(&node);
            let published=self.state.blank_frames.iter().any(|frame|frame.owner==node);
            if connected || !created || published {
                self.state.log("The new srcdoc text of a frame is stored. This frame does not load it yet.");
            }
        }
        Ok(())
    }

    pub(super) fn iframe_element_receiver(&self, object: u32) -> bool {
        self.class_list_element_receiver(object)
            && node_index(object).is_some_and(|node| self.iframe_srcdoc_property(node))
    }

    pub(super) fn iframe_attribute_member(&self, object: u32, property: &str) -> bool {
        matches!(property, "sandbox" | "src") && self.iframe_element_receiver(object)
    }

    pub(super) fn validate_iframe_accessor(&self, object: u32) -> Result<(), (&'static str, String)> {
        if self.iframe_element_receiver(object) {
            Ok(())
        } else if self.inert_interface(object) == Some("HTMLIFrameElement") {
            Err(("NotSupportedError", "Inert iframe accessors are not implemented.".into()))
        } else {
            Err(("TypeError", "This accessor requires a genuine native HTML iframe.".into()))
        }
    }

    fn charge_frame_attributes(&mut self, node: usize) -> Result<(), String> {
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { unreachable!() };
        self.state.work(attrs.len())?;
        self.state.copies(attrs.iter().map(|attr| attr.name.bytes()).sum())
    }

    pub(super) fn iframe_src_get(&mut self, object: u32) -> Result<Value, String> {
        self.validate_iframe_accessor(object).map_err(|(_, message)| message)?;
        let node = self.node(object)?;
        self.charge_frame_attributes(node)?;
        self.url_attribute_get(node, "src", "href")
    }

    pub(super) fn iframe_src_set(&mut self, object: u32, value: &Value) -> Result<(), String> {
        self.validate_iframe_accessor(object).map_err(|(_, message)| message)?;
        let node = self.node(object)?;
        let raw = self.url_attribute_usv(value)?;
        // Recheck the frame state in the common transaction after JS coercion.
        self.attribute(node, "src", Some(raw))
    }

    pub(super) fn iframe_srcdoc_property(&self,node:usize)->bool {
        self.doc.nodes.get(node).is_some_and(|item|item.namespace==crate::html::Namespace::Html && tag(self.doc,node)=="iframe")
    }

    pub(super) fn iframe_srcdoc_get(&mut self,node:usize)->Result<Value,String> {
        if self.doc.nodes[node].namespace==crate::html::Namespace::UnknownForeign {
            return Err("srcdoc reflection requires known HTML namespace provenance.".into());
        }
        if !self.iframe_srcdoc_property(node) {return Ok(Value::Undefined);}
        self.charge_frame_attributes(node)?;
        let text=self.doc.attr(node,"srcdoc").unwrap_or("");
        if text.len()>self.state.limits.host.string_bytes {return Err("srcdoc exceeds the host string bound.".into());}
        self.state.copies(text.len())?;
        Ok(Value::String(text.to_owned()))
    }

    pub(super) fn frame_get(&mut self, handle: u32, property: &str) -> Option<Result<Value, String>> {
        self.frame_get_with_caller(Some(WINDOW),handle,property)
    }

    pub(super) fn frame_node_base_uri(
        &mut self,
        caller: Option<u32>,
        handle: u32,
    ) -> Option<Result<Value, String>> {
        let (index, _) = frame_handle(handle)?;
        self.frame_contains_node(handle)?;
        Some((|| {
            self.frame_window_access(caller, window(index))?;
            let cost = dom_compat::url_copy_cost(
                "",
                Some(
                    &self
                        .state
                        .blank_frames
                        .get(index)
                        .ok_or("Unknown blank-frame base.")?
                        .base,
                ),
            )?;
            self.state.work(cost)?;
            self.state.copies(cost)?;
            let value = self.state.blank_frames[index].base.display();
            self.string(&value)
        })())
    }
    pub(super) fn frame_get_with_caller(&mut self, caller:Option<u32>, handle:u32, property:&str)->Option<Result<Value,String>> {
        let (index, offset) = frame_handle(handle)?;
        let result = (|| {
            self.frame_window_access(caller, window(index))?;
            if property == "childNodes" && self.frame_contains_node(handle).is_some() {
                return self.create_frame_child_list(handle);
            }
            if script_element_properties::ordinary_interface_member(property)
                && self.frame_concrete_html_interface(handle).is_some() {
                // These are inherited ordinary properties of the exact owner
                // interface. A deleted/overridden property must not reappear
                // as a fabricated immutable fact from this native getter.
                return Ok(Value::Undefined);
            }
            let frame = self.state.blank_frames.get(index).ok_or("Unknown blank-frame handle.")?;
            let value = match offset {
                0 => match property {
                    "window" | "self" | "globalThis" => Value::Host(handle),
                    "document" => Value::Host(window(index) + 1),
                    "location" => Value::Host(window(index) + 2),
                    "history" => {
                        if !frame.connected { return Err("Retained child History browsing context is retired.".into()); }
                        Value::Host(window(index) + 7)
                    },
                    "parent" | "top" => Value::Host(WINDOW),
                    "frameElement" => if frame.connected { Value::Host(node_handle(frame.owner)) } else { Value::Null },
                    "closed" => Value::Bool(!frame.connected),
                    "length" => Value::Number(0.0),
                    "origin" => Value::String(frame.origin.to_string()),
                    _ => return Err(format!("Blank child Window property {property:?} is not implemented.")),
                },
                2 => match property {
                    // An instance has no constructor's `prototype` member.
                    // Native ownership/origin was validated above; ordinary
                    // inherited lookup uses the real owner realm separately.
                    "prototype" => Value::Undefined,
                    "href" => Value::String("about:blank".into()),
                    "protocol" => Value::String("about:".into()),
                    "pathname" => Value::String("blank".into()),
                    "origin" => Value::String("null".into()),
                    "ancestorOrigins" => Value::Host(window(index) + 8),
                    "host" | "hostname" | "port" | "search" | "hash" => Value::String(String::new()),
                    _ => return Err(format!("Blank child Location property {property:?} is not implemented.")),
                },
                8 => match property {
                    "length" => Value::Number(1.0),
                    "0" => Value::String(self.state.origin.as_ref().ok_or("Parent origin is unavailable.")?.to_string()),
                    "item" | "contains" => Value::Undefined,
                    _ => return Err(format!("Blank child ancestorOrigins property {property:?} is not implemented.")),
                },
                7 => {
                    if !frame.connected { return Err("Retained child History browsing context is retired.".into()); }
                    match property {
                        "length" => Value::Number(1.0),
                        "state" => Value::Null,
                        "scrollRestoration" => Value::String("auto".into()),
                        "prototype" => Value::Undefined,
                        _ => return Err(format!("Blank child History property {property:?} is not implemented.")),
                    }
                },
                1 | 4..=6 => {
                    let node = if offset == 1 { 0 } else { (offset - 3) as usize };
                    let item = frame.document.nodes.get(node).ok_or("Invalid blank-document node.")?;
                    let parent = frame.document.nodes.iter().position(|item| item.children.contains(&node));
                    let native = |node| Value::Host(document_node(index, node));
                    let element = |name: &str| frame.document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == name)).map_or(Value::Null, native);
                    match property {
                        "localName" if node!=0=>match &item.kind {NodeKind::Element {tag,..}=>Value::String(tag.clone()),_=>Value::Undefined},
                        "namespaceURI" if node!=0=>Value::String("http://www.w3.org/1999/xhtml".into()),
                        "prefix" if node!=0=>Value::Null,
                        "localName"|"namespaceURI"|"prefix"=>Value::Undefined,
                        name if super::dom_tree::node_constant(name).is_some() =>
                            Value::Number(f64::from(super::dom_tree::node_constant(name).unwrap())),
                        "defaultView" if node == 0 => {
                            // Without its browsing context a document has no window.
                            if frame.connected { Value::Host(window(index)) } else { Value::Null }
                        },
                        "URL" | "documentURI" if node == 0 => Value::String("about:blank".into()),
                        "baseURI" => Value::String(frame.base.display()),
                        "location" if node == 0 => if frame.connected { Value::Host(window(index) + 2) } else { Value::Null },
                        "body" if node == 0 => element("body"),
                        "head" if node == 0 => element("head"),
                        "documentElement" if node == 0 => element("html"),
                        "readyState" if node == 0 => Value::String("complete".into()),
                        "contentType" if node == 0 => Value::String(frame.document.content_type.clone()),
                        "title" if node == 0 => Value::String(frame.document.title.clone()),
                        "nodeName" => Value::String(if node == 0 { "#document".into() } else { tag(&frame.document, node).to_ascii_uppercase() }),
                        "tagName" if node != 0 => Value::String(tag(&frame.document, node).to_ascii_uppercase()),
                        "tabIndex" if node != 0 => Value::Number(-1.0),
                        "nodeType" => Value::Number(if node == 0 { 9.0 } else { 1.0 }),
                        "ownerDocument" => if node == 0 { Value::Null } else { native(0) },
                        "parentNode" => parent.map_or(Value::Null, native),
                        "parentElement" => parent.filter(|&node| node != 0).map_or(Value::Null, native),
                        "firstChild" => item.children.first().copied().map_or(Value::Null, native),
                        "lastChild" => item.children.last().copied().map_or(Value::Null, native),
                        "nextSibling" | "previousSibling" => parent.and_then(|parent| {
                            let siblings = &frame.document.nodes[parent].children;
                            let at = siblings.iter().position(|&sibling| sibling == node)?;
                            if property == "nextSibling" { siblings.get(at + 1) } else { at.checked_sub(1).and_then(|at| siblings.get(at)) }
                        }).copied().map_or(Value::Null, native),
                        "isConnected" => Value::Bool(true),
                        "textContent" => if node == 0 { Value::Null } else { Value::String(String::new()) },
                        _ => return Err(format!("Read-only blank child Document/node property {property:?} is not implemented.")),
                    }
                },
                _ => return Err("Invalid blank-frame handle.".into()),
            };
            self.state.copies(if let Value::String(text) = &value { text.len() } else { 0 })?;
            Ok(value)
        })();
        Some(result)
    }

    pub(super) fn is_frame_handle(&self, handle: u32) -> bool { frame_handle(handle).is_some() }

    pub(super) fn frame_default_namespace(&mut self, handle: u32) -> Option<Result<Option<&'static str>, String>> {
        let (index, offset) = frame_handle(handle)?;
        Some((|| {
            self.frame_window_access(Some(WINDOW), window(index))?;
            if !matches!(offset, 1 | 4..=6) { return Err("Invalid blank child Node receiver.".into()); }
            let frame = self.state.blank_frames.get(index).ok_or("Unknown blank-frame handle.")?;
            let node = if offset == 1 { 0 } else { (offset - 3) as usize };
            // Blank documents are immutable and only expose Document/Elements.
            // Their existing metadata validation remains mandatory.
            let item = frame.document.nodes.get(node).ok_or("Invalid blank-document node.")?;
            let mut work = 0;
            let mut namespace = if node == 0 { None } else { Some(item.namespace) };
            if node == 0 {
                for &child in &frame.document.nodes[0].children {
                    work += 1;
                    let item = frame.document.nodes.get(child).ok_or("Invalid child namespace node.")?;
                    if matches!(item.kind, NodeKind::Element { .. }) { namespace = Some(item.namespace); break; }
                }
            }
            self.state.work(work + 1)?;
            match namespace {
                None => Ok(None),
                Some(crate::html::Namespace::Html) => Ok(Some("http://www.w3.org/1999/xhtml")),
                Some(_) => Err("Blank child namespace context is unsupported.".into()),
            }
        })())
    }

    pub(super) fn frame_node_constant_readonly(&self, handle: u32) -> bool {
        let Some((index, offset)) = frame_handle(handle) else { return false; };
        if !matches!(offset, 1 | 4..=6) { return false; }
        let Some(frame) = self.state.blank_frames.get(index) else { return false; };
        let node = if offset == 1 { 0 } else { (offset - 3) as usize };
        frame.document.nodes.get(node).is_some()
            && self.frame_window_access(Some(WINDOW), window(index)).is_ok()
    }
}

#[cfg(test)]
#[path = "script_child_native_read_tests.rs"]
mod child_native_read_tests;

#[cfg(test)]
#[path = "script_document_own_security_tests.rs"]
mod document_own_security_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn start(source: &str, policy: &crate::csp::PolicySet) -> (Document, Forms, Page, Outcome) {
        // Functional owner/realm cases must admit the real native IDL surface.
        start_with_page(source,policy,Page::with_limits(crate::javascript::limits::BROWSER))
    }
    fn start_with_page(source:&str,policy:&crate::csp::PolicySet,mut page:Page)->(Document,Forms,Page,Outcome) {
        let mut doc = crate::html::parse("<html><head></head><body><p>Original frame fixture</p></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let origin = crate::navigation::Location { url: Some(crate::url::parse("https://example.test/parent/page").unwrap().0),
            path: None, fragment: None, root: None };
        let base = crate::navigation::Location { url: Some(crate::url::parse("https://example.test/assets/").unwrap().0),
            ..origin.clone() };
        page.set_location(&origin);
        page.set_resource_base(&base);
        let result = page.start_with_policy(&mut doc, &mut forms, &[Script { node: 0, label: "Original blank-frame fixture".into(), source: source.into() }], policy);
        (doc, forms, page, result)
    }

    const CREATE: &str = "var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);var w=f.contentWindow;";

    #[test]
    fn original_child_history_read_fixture() {
        let source = format!("{CREATE}{}", r#"
var h=w.history;
if(h!==w.history||h===history||h.length!==1||h.state!==null)throw 'child History identity or initial state';
if(w.Function('return history;')()!==h||w.Function('h','return h.state;')(h)!==null)throw 'child History realm';
if(Object.getPrototypeOf(h)!==w.History.prototype||Object.getPrototypeOf(h)===History.prototype||!(h instanceof w.History))throw 'child History prototype';
if(typeof h.replaceState!=='function'||h.replaceState!==w.History.prototype.replaceState||h.replaceState===history.replaceState)throw 'child History methods';
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None });
        for expression in ["w.history;", "h.length;", "w.Function('h','return h.state;')(h);"] {
            let result=page.console_eval(&mut doc,&mut forms,expression);
            assert_eq!(result.errors,1,"{expression}: {}",page.report());
            assert!(page.report().contains("same-origin"),"{}",page.report());
        }
    }

    #[test]
    fn initial_blank_load_is_synchronous_and_captures_without_bubbling() {
        let source = r#"
var order=[];
var f=document.createElement('iframe');f.hidden=true;f.src='about:blank';f.sandbox='allow-same-origin';
function record(label){return function(e){
  if(e.target!==f)return;
  if(e.type!=='load'||e.target!==f||!e.isTrusted||e.bubbles||e.cancelable||!f.contentWindow||!f.contentDocument)throw 'load event identity';
  order.push(label+':'+e.eventPhase);
};}
window.addEventListener('load',record('window'),true);
document.addEventListener('load',record('document'),true);
document.body.addEventListener('load',record('body'),true);
f.addEventListener('load',record('target'));
document.body.addEventListener('load',record('body-bubble'));
document.body.appendChild(f);
order.push('returned');
if(order.join(',')!=='window:1,document:1,body:1,target:2,returned')throw 'synchronous load order '+order.join(',');
"#;
        let (_, _, page, outcome) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn initial_blank_load_reenters_without_aliasing_event_or_frame() {
        let source = r#"
var outer=document.createElement('iframe'), inner=document.createElement('iframe'), order=[];
outer.hidden=true;inner.hidden=true;
outer.addEventListener('load',function(e){
  if(e.target!==outer||outer.contentWindow===null)throw 'outer load';
  order.push('outer-start');
  inner.addEventListener('load',function(other){
    if(other===e||other.target!==inner||inner.contentWindow===outer.contentWindow)throw 'nested load';
    order.push('inner');
  });
  document.body.appendChild(inner);
  order.push('outer-end');
});
document.body.appendChild(outer);
order.push('returned');
if(order.join(',')!=='outer-start,inner,outer-end,returned')throw 'nested load order '+order.join(',');
"#;
        let (_, _, page, outcome) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(page.state.blank_frames.len(), 2);
    }

    #[test]
    fn sandboxed_about_blank_initial_frame_from_signed_out_startup() {
        let source = "var f=document.createElement('iframe');f.hidden=true;f.src='about:blank';f.sandbox='allow-same-origin';document.body.appendChild(f);var w=f.contentWindow;if(w===null||f.contentDocument===null)throw 'missing initial blank context';var denied=0;try{w.eval('parent.changed=1');}catch(e){denied++}try{w.Function('parent.changed=1');}catch(e){denied++}if(denied!==2||window.changed!==undefined)throw 'sandbox script permission';";
        let (doc, _, page, outcome) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(page.state.blank_frames.len(), 1);
        assert!(!page.state.blank_frames[0].document.scripting_enabled);
        assert_eq!(doc.attr(page.state.blank_frames[0].owner, "src"), Some("about:blank"));
        assert_eq!(doc.attr(page.state.blank_frames[0].owner, "sandbox"), Some("allow-same-origin"));
    }

    #[test]
    fn the_sandbox_of_a_document_takes_its_origin_and_leaves_its_address() {
        for (header, opaque) in [
            ("sandbox allow-same-origin", false),
            ("sandbox", true),
            ("sandbox allow-scripts", true),
            ("sandbox allow-same-origin, sandbox allow-scripts", true),
            ("default-src 'self'", false),
        ] {
            let mut policy = crate::csp::PolicySet::new(&crate::navigation::Location::home());
            policy.add_header(header);
            let (_, _, page, _) = start("", &policy);
            let origin = page.state.origin.clone().unwrap();
            assert_eq!(origin.is_opaque(), opaque, "{header}");
            assert_eq!(page.state.location.as_ref().unwrap().origin, "https://example.test");
        }
    }

    #[test]
    fn a_new_origin_of_the_page_ends_the_access_to_its_old_frame() {
        let (mut doc, mut forms, mut page, outcome) = start(CREATE, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let kept = page.state.origin.clone();
        assert_eq!(kept.as_ref(), Some(&page.state.blank_frames[0].origin));
        // Neither a new fragment nor a new path gives the document an origin.
        let next = crate::navigation::address("https://example.test/next#part", &crate::navigation::Location::home()).unwrap();
        page.commit_same_document_location(&mut doc, &mut forms, &next, false);
        assert_eq!(page.state.origin, kept);
        for local in [crate::navigation::Location::home(), crate::navigation::Location {
            url: None, path: Some("C:/pages/one.html".into()), root: Some("C:/pages".into()), fragment: None,
        }] {
            page.set_location(&local);
            let result = page.console_eval(&mut doc, &mut forms, "w.document;");
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(page.report().contains("same-origin"), "{}", page.report());
        }
    }

    #[test]
    fn opaque_or_navigating_sandboxed_frames_do_not_borrow_parent_origin() {
        for (src, sandbox) in [
            ("about:blank", ""),
            ("about:blank", "allow-scripts"),
            ("about:blank", "allow-scripts allow-same-origin"),
            ("https://other.test/", "allow-same-origin"),
        ] {
            let source = format!("var f=document.createElement('iframe');f.hidden=true;f.src={src:?};f.sandbox={sandbox:?};document.body.appendChild(f);");
            let (doc, _, page, outcome) = start(&source, &crate::csp::PolicySet::default());
            assert_eq!(outcome.errors, 1, "{src:?} {sandbox:?}: {}", page.report());
            assert!(page.state.blank_frames.is_empty());
            let owner = page.state.dom.created.iter().find(|&node| tag(&doc, node) == "iframe").unwrap();
            assert!(!doc.nodes.connected(owner));
        }
    }

    #[test]
    fn response_redirect_factory_uses_its_window_settings_and_immutable_location() {
        let source = format!("{CREATE}{}", r#"
var ChildResponse=w.Response, ChildHeaders=w.Headers, childRedirect=ChildResponse.redirect;
var descriptor=Object.getOwnPropertyDescriptor(Response,'redirect');
if(Response.redirect.name!=='redirect'||Response.redirect.length!==1||
   !descriptor.enumerable||!descriptor.writable||!descriptor.configurable)throw 'redirect metadata';
var marks='',marker={},input={toString:function(){marks+='u';return './next?x=1#section';}};
var status={valueOf:function(){marks+='s';return 65536+307.9;}};
var result=childRedirect.call({unrelated:true},input,status);
if(marks!=='us'||!(result instanceof ChildResponse)||!(result.headers instanceof ChildHeaders)||
   result.status!==307||result.type!=='default'||result.statusText!==''||result.url!==''||
   result.ok||result.redirected||result.body!==null||result.bodyUsed||
   result.headers.get('location')!=='https://example.test/assets/next?x=1#section')throw 'redirect metadata or conversion';
var fresh=ChildResponse.redirect('./next?x=1#section',307),copy=result.clone();
if(fresh===result||fresh.headers===result.headers||copy.headers===result.headers||
   copy.headers.get('Location')!==result.headers.get('location'))throw 'fresh immutable headers';
function redirectError(fn,name){try{fn();}catch(e){return e.name===name;}return false;}
if(!redirectError(function(){result.headers.set('location','/changed');},'TypeError')||
   !redirectError(function(){copy.headers.delete('location');},'TypeError')||
   !redirectError(function(){new (Response.redirect)('/next');},'TypeError')||
   !redirectError(function(){Response.redirect();},'TypeError'))throw 'static callable and immutable guard';
for(var code of [301,302,303,307,308]){
    if(Response.redirect('/target',code).status!==code)throw 'valid redirect status';
}
for(var bad of [200,304,399,NaN,Infinity,null]){
    if(!redirectError(function(){Response.redirect('/target',bad);},'RangeError'))throw 'invalid redirect status';
}
if(!redirectError(function(){Response.redirect('https://[',200);},'TypeError'))throw 'URL parse before status check';
var caught=false;
try{Response.redirect('https://[',{valueOf:function(){throw marker;}});}catch(e){caught=e===marker;}
if(!caught)throw 'all conversions precede the URL parser';
if(Response.redirect('/\ud800',undefined).headers.get('location')!=='https://example.test/%EF%BF%BD'||
   Response.redirect(undefined).headers.get('location')!==new URL('undefined',document.baseURI).href||
   Response.redirect('https://name:password@example.test/').headers.get('location')!=='https://name:password@example.test/')throw 'USVString, default arguments, or inert URL serialization';
document.title='redirect-factory-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "redirect-factory-ok");

        let base = crate::navigation::Location {
            url: Some(crate::url::parse("https://example.test/updated/").unwrap().0),
            path: None,
            fragment: None,
            root: None,
        };
        page.set_resource_base(&base);
        let result = page.console_eval(&mut doc, &mut forms, r#"
var childRelative=childRedirect.call(Response,'next'),parentRelative=Response.redirect.call(ChildResponse,'next');
if(childRelative.headers.get('location')!=='https://example.test/assets/next'||
   parentRelative.headers.get('location')!=='https://example.test/updated/next'||
   !(childRelative instanceof ChildResponse)||!(parentRelative instanceof Response))throw 'factory realm settings';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn fetch_constructor_new_target_preserves_brands_and_constructor_realms() {
        let source = format!("{CREATE}{}", r#"
class ExtraHeaders extends Headers {}
class ExtraRequest extends Request { constructor(url) { super(url); this.extra=1; } }
class ExtraResponse extends Response {}
var headers=new ExtraHeaders({'x-test':'one'});
var request=new ExtraRequest('/item');
var response=new ExtraResponse('body',{status:201});
if(!(headers instanceof ExtraHeaders)||headers.get('x-test')!=='one'||
   !(request instanceof ExtraRequest)||request.extra!==1||request.url!=='https://example.test/item'||
   !(response instanceof ExtraResponse)||response.status!==201||
   Object.getPrototypeOf(response.clone())!==Response.prototype)throw 'derived brands or native clone';

var foreign=w.eval('(function Target(){})'), bound=foreign.bind(null);
var foreignHeaders=w.Headers, foreignRequest=w.Request, foreignResponse=w.Response;
var h=Reflect.construct(Headers,[{'x-test':'two'}],bound);
var q=Reflect.construct(Request,['/other'],bound);
var r=Reflect.construct(Response,[null,{status:202}],bound);
if(Object.getPrototypeOf(h)!==foreignHeaders.prototype||h.get('x-test')!=='two'||
   Object.getPrototypeOf(q)!==foreignRequest.prototype||
   Object.getPrototypeOf(r)!==foreignResponse.prototype||r.status!==202||
   Object.getPrototypeOf(q.headers)!==Headers.prototype||
   Object.getPrototypeOf(q.signal)!==AbortSignal.prototype||
   Object.getPrototypeOf(r.headers)!==Headers.prototype)throw 'fallback prototype and callee realm';

function Local() {}
var child=Reflect.construct(foreignRequest,['next'],Local);
var url=Object.getOwnPropertyDescriptor(Request.prototype,'url').get;
var requestHeaders=Object.getOwnPropertyDescriptor(Request.prototype,'headers').get;
if(Object.getPrototypeOf(child)!==Local.prototype||
   url.call(child)!=='https://example.test/assets/next'||
   Object.getPrototypeOf(requestHeaders.call(child))!==foreignHeaders.prototype)throw 'borrowed constructor realm';

var marker={}, order='', alternate=Local.bind(null);
Object.defineProperty(alternate,'prototype',{get:function(){order+='p';throw marker;}});
function check(fn, expected) {
    order='';
    var same=false;
    try{fn();}catch(e){same=e===marker;}
    if(!same||order!==expected)throw 'constructor abrupt and order '+order;
}
check(function(){Reflect.construct(Headers,[{get a(){order+='h';return 'v';}}],alternate);},'hp');
check(function(){Reflect.construct(Request,[{toString:function(){order+='u';return '/item';}},
    {get method(){order+='m';return 'GET';}}],alternate);},'ump');
check(function(){Reflect.construct(Response,[null,{get status(){order+='s';return 10;}}],alternate);},'sp');
check(function(){Reflect.construct(Response,[null,{get status(){order+='s';throw marker;}}],alternate);},'s');
if(new Response(null,{status:203}).status!==203)throw 'recovery';
document.title='fetch-new-target-ok';
"#);
        let (doc, _, page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "fetch-new-target-ok");
    }

    #[test]
    fn stream_queuing_strategies_use_branded_marks_and_realm_local_size_algorithms() {
        let source = format!("{CREATE}{}", r#"
var count=new CountQueuingStrategy({highWaterMark:-0}), byte=new ByteLengthQueuingStrategy({highWaterMark:'2.5'});
var ChildCount=w.CountQueuingStrategy, ChildByte=w.ByteLengthQueuingStrategy;
var childCount=new ChildCount({highWaterMark:Infinity}), childByte=new ChildByte({highWaterMark:NaN});
var countGetter=Object.getOwnPropertyDescriptor(CountQueuingStrategy.prototype,'size').get;
var byteGetter=Object.getOwnPropertyDescriptor(ChildByte.prototype,'size').get;
if(countGetter.call(childCount)!==childCount.size||byteGetter.call(byte)!==byte.size||
   count.size===childCount.size||byte.size===childByte.size||
   count.size!==new CountQueuingStrategy({highWaterMark:0}).size)throw 'size realm identity';
if(Object.getPrototypeOf(childCount.size)!==w.Function.prototype||
   childCount.highWaterMark!==Infinity||!isNaN(childByte.highWaterMark)||
   !Object.is(count.highWaterMark,-0)||byte.highWaterMark!==2.5)throw 'realm and unrestricted numbers';
var marker={},calls=0,init=Object.create({get highWaterMark(){
    calls++;return {valueOf:function(){calls++;return -3;}};
}});
class DerivedCount extends CountQueuingStrategy {}
var derived=new DerivedCount(init);
if(!(derived instanceof DerivedCount)||derived.size!==count.size||derived.highWaterMark!==-3||calls!==2)throw 'derived and conversion';
function Other(){}
var alternate=Reflect.construct(ByteLengthQueuingStrategy,[{highWaterMark:1}],Other);
if(Object.getPrototypeOf(alternate)!==Other.prototype||byteGetter.call(alternate)!==byte.size)throw 'new target and realm';
var foreign=w.eval('(function Target(){})');foreign.prototype=0;
var fallback=Reflect.construct(ByteLengthQueuingStrategy,[{highWaterMark:1}],foreign);
if(Object.getPrototypeOf(fallback)!==ChildByte.prototype||fallback.size!==byte.size)throw 'cross-realm fallback';
var chunk={get byteLength(){if(this!==chunk)throw 'chunk receiver';return marker;}};
if(count.size.call(null)!==1||count.size.name!=='size'||count.size.length!==0||
   byte.size.length!==1||byte.size.name!=='size'||byte.size(chunk)!==marker||
   byte.size(123)!==undefined||byte.size(new Uint16Array(3))!==6)throw 'size algorithms';
Object.defineProperty(Number.prototype,'byteLength',{configurable:true,get:function(){'use strict';return this;}});
if(byte.size(17)!==17)throw 'primitive receiver';
delete Number.prototype.byteLength;
function typeError(fn){try{fn();}catch(e){return e.name==='TypeError';}return false;}
for(var ctor of [CountQueuingStrategy,ByteLengthQueuingStrategy]){
    var p=ctor.prototype, d=Object.getOwnPropertyDescriptor(p,'highWaterMark');
    var global=Object.getOwnPropertyDescriptor(window,ctor.name);
    if(ctor.length!==1||!global.writable||global.enumerable||!global.configurable||
       !d.enumerable||!d.configurable||d.set!==undefined||
       Object.prototype.toString.call(new ctor({highWaterMark:1}))!=='[object '+ctor.name+']')throw 'IDL metadata';
    for(var bad of [undefined,null,5,{}, {highWaterMark:Symbol()}, {highWaterMark:1n}]){
        if(!typeError(function(){new ctor(bad);}))throw 'required dictionary member';
    }
    if(!typeError(function(){ctor(init);})||calls!==2)throw 'call must refuse before conversion';
}
if(!typeError(function(){countGetter.call(byte);})||!typeError(function(){byteGetter.call(Object.create(ChildByte.prototype));})||
   !typeError(function(){new (count.size)();})||!typeError(function(){new (byte.size)();})||
   !typeError(function(){byte.size(null);})||!typeError(function(){byte.size();}))throw 'getter and callback refusal';
var caught=false;
try{new CountQueuingStrategy({get highWaterMark(){throw marker;}});}catch(e){caught=e===marker;}
if(!caught)throw 'dictionary abrupt identity';
caught=false;
try{byte.size({get byteLength(){throw marker;}});}catch(e){caught=e===marker;}
if(!caught||new CountQueuingStrategy({highWaterMark:8}).highWaterMark!==8)throw 'size abrupt identity and recovery';
document.title='stream-strategies-ok';
"#);
        let (doc, _, page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "stream-strategies-ok");
    }

    #[test]
    fn readable_stream_async_iterators_serialize_next_return_and_release_locks() {
        let source = format!("{CREATE}{}", r#"
var marks=[], response=new Response('R'), stream=response.body, optionReads=0;
var options={get preventCancel(){optionReads++;return false;}};
var iterator=stream.values(options), marker={};
var proto=Object.getPrototypeOf(stream), ip=Object.getPrototypeOf(iterator);
if(proto.values!==proto[Symbol.asyncIterator]||proto.values.length!==0||
   ip.next.length!==0||ip.return.length!==1||iterator[Symbol.asyncIterator]()!==iterator||
   Object.prototype.toString.call(iterator)!=='[object ReadableStream AsyncIterator]'||
   !stream.locked||optionReads!==1)throw 'async iterator surface';
var locked=false;try{stream.values(options);}catch(e){locked=e.name==='TypeError';}
if(!locked||optionReads!==2)throw 'locked iterator factory';

var first=iterator.next(), second=iterator.next(), end=iterator.return(marker);
if(!(first instanceof Promise)||!(end instanceof Promise))throw 'iterator promise realm';
first.then(function(result){
    if(result.done||result.value[0]!==82)throw 'first chunk';
    marks.push('read');
});
second.then(function(result){
    if(!result.done||result.value!==undefined||stream.locked)throw 'EOF and release';
    marks.push('eof');
});
end.then(function(result){
    if(!result.done||result.value!==marker||stream.locked)throw 'queued return value';
    return iterator.next();
}).then(function(result){
    if(!result.done||result.value!==undefined)throw 'permanent iterator completion';
    marks.push('done');
});
ip.next.call({}).then(function(){throw 'forged iterator accepted';},function(e){
    if(e.name!=='TypeError')throw e;
    marks.push('brand');
});
var preserved=new Response('P'), keep=preserved.body.values({preventCancel:1});
var kept=keep.return(17);
if(preserved.body.locked||preserved.bodyUsed)throw 'preventCancel changed stream';
kept.then(function(result){
    if(result.value!==17||!result.done)throw 'preventCancel return value';
    return preserved.body.getReader().read();
}).then(function(result){
    if(result.done||result.value[0]!==80)throw 'preserved chunk';
    marks.push('preserved');
});
var cancelled=new Response('C'), drop=cancelled.body.values();
drop.return().then(function(result){
    if(!result.done||cancelled.body.locked||!cancelled.bodyUsed)throw 'ordinary return cancel';
    marks.push('cancelled');
});
var borrowed=w.Response, foreign=new borrowed('F').body, foreignIterator=proto.values.call(foreign);
foreignIterator.next().then(function(result){
    if(result.done||result.value[0]!==70||!(result.value instanceof w.Uint8Array))throw 'borrowed byte realm';
    return foreignIterator.return();
}).then(function(){marks.push('foreign');});
var loopStream=new Response('L').body;
async function iterateLoop(){
    for await(const chunk of loopStream){
        if(chunk[0]!==76)throw 'for-await result';
        break;
    }
    if(loopStream.locked)throw 'for-await closes on break';
    marks.push('loop');
}
iterateLoop().catch(function(error){document.title=String(error);});
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert!(!page.report().contains("Unhandled"), "{}", page.report());
        // Inspect results through the page's runtime after its microtask checkpoint.
        let result = page.console_eval(&mut doc, &mut forms, r#"
if(marks.length!==8||marks.indexOf('read')>=marks.indexOf('eof')||
   marks.indexOf('eof')>=marks.indexOf('done')||
   !marks.includes('foreign')||!marks.includes('loop'))throw 'iteration completions '+marks;
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn readable_stream_async_iterator_does_not_adopt_through_public_promise_then() {
        let source = format!("{CREATE}{}", r#"
var stream=new Response('A').body, iterator=stream.values(), then=Promise.prototype.then;
var lookups=0, sequence=[], returnValue={};
Object.defineProperty(Promise.prototype,'then',{configurable:true,get:function(){
    lookups++;
    throw 'private Promise then was observed';
}});
then.call(iterator.next(),function(result){
    if(result.done||result.value[0]!==65)throw 'first chunk';
    sequence.push('next');
});
then.call(iterator.next(),function(result){
    if(!result.done||result.value!==undefined)throw 'EOF';
    sequence.push('done');
});
then.call(iterator.return(returnValue),function(result){
    if(!result.done||result.value!==returnValue)throw 'return';
    sequence.push('return');
});
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms, r#"
if(lookups||sequence.join(',')!=='next,done,return'||stream.locked)
    throw 'private continuation '+lookups+':'+sequence;
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_stream_reader_constructs_in_the_child_and_reads_from_the_parent() {
        let source = format!("{CREATE}{}", r#"
var blobStream=new Blob(['Q']).stream(), observed=[];
var ChildReader=w.ReadableStreamDefaultReader, ChildByob=w.ReadableStreamBYOBReader;
var ChildPromise=w.Promise, ChildBytes=w.Uint8Array, ChildObject=w.Object;
var reader=new ChildByob(blobStream), originalClosed=reader.closed;
var promise=reader.read(new Uint8Array(1));
if(!(reader instanceof ChildByob)||!(originalClosed instanceof ChildPromise)||
   !(promise instanceof ChildPromise))throw 'child reader and promises';
promise.then(function(result){
    if(result.done||Object.getPrototypeOf(result)!==ChildObject.prototype||
       !(result.value instanceof ChildBytes)||result.value[0]!==81)throw 'child byte result';
    reader.releaseLock();
    if(blobStream.locked||reader.closed===originalClosed||
       !(reader.closed instanceof ChildPromise))throw 'release preserves reader realm';
    observed.push('blob');
});
var response=new Response('V'), responseReader=new ChildReader(response.body);
var read=responseReader.read();
if(!(read instanceof ChildPromise))throw 'buffered Promise realm';
read.then(function(result){
    if(Object.getPrototypeOf(result)!==ChildObject.prototype||
       !(result.value instanceof ChildBytes)||result.value[0]!==86)throw 'buffered child byte result';
    observed.push('response');
});
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let ticket = page.next_fetch_body_read().expect("parent Blob read task");
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms,
            "if(observed.join()!=='response,blob')throw observed.join();");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_transform_stream_detachment_retires_a_saved_read_reject() {
        let source = format!("{CREATE}{}", r#"
            var rejectRead, stale = 0, unrelated = 0;
            var pair = new w.TransformStream({start(c){c.enqueue(17);}});
            Object.defineProperty(w.Object.prototype,'then',{configurable:true,get:function(){
                if(this.value===17) return function(resolve,reject){rejectRead=reject;};
            }});
            var read = pair.readable.getReader().read();
            function delivered(){stale++;}
            read.then(delivered,delivered);
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let detached = page.console_eval(&mut doc, &mut forms, r#"
            if(!rejectRead)throw 'missing saved reject callback';
            document.body.removeChild(f);
            rejectRead('late');
            queueMicrotask(function(){unrelated++;});
        "#);
        assert_eq!(detached.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(stale||unrelated!==1)throw [stale,unrelated].join();");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_transform_stream_same_turn_detachment_preserves_live_promise_admission() {
        for rejected in [false, true] {
            let source = format!("{CREATE}{}", r#"
                var finish, stale = 0, live = 0, queued = 0;
                var shared = new Promise(function(resolve, reject){
                    finish = REJECTED ? reject : resolve;
                });
                var hooks = {start(){return shared;},transform(){stale++;}};
                var first = new w.TransformStream(hooks), second = new w.TransformStream(hooks);
                shared.then(function(){live++;},function(){live++;});
            "#.replace("REJECTED", if rejected { "true" } else { "false" }));
            let mut limits = crate::javascript::limits::BROWSER;
            limits.test_entry_arenas = true;
            limits.capacity.promises = 64;
            let (mut doc, mut forms, mut page, outcome) = start_with_page(
                &source, &crate::csp::PolicySet::default(), Page::with_limits(limits),
            );
            assert_eq!(outcome.errors, 0, "{}", page.report());
            let detached = page.console_eval(&mut doc, &mut forms, r#"
                document.body.removeChild(f);
                for(var i=0;i<63;i++)queueMicrotask(function(){queued++;});
                finish(42);
            "#);
            assert_eq!(detached.errors, 0, "{}", page.report());
            let checked = page.console_eval(&mut doc, &mut forms,
                "if(stale||live!==1||queued!==63)throw [stale,live,queued].join();");
            assert_eq!(checked.errors, 0, "{}", page.report());
        }
    }

    #[test]
    fn native_transform_stream_document_connection_is_shared_and_retires_with_its_frame() {
        use std::sync::{Arc, atomic::Ordering};

        let source = format!("{CREATE}var ChildTransform=w.TransformStream;new TransformStream();");
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert!(page.state.blank_frames[0].broadcast_connected.is_none());

        // Refusing the host-owned signal must leave no published child state.
        let retained = page.state.retained;
        let allowance = page.state.retained_limit;
        page.state.retained_limit = retained;
        let refused = page.console_eval(&mut doc, &mut forms, "new ChildTransform();");
        assert_eq!(refused.errors, 1, "{}", page.report());
        assert!(page.report().contains("DOM retained text/attribute growth limit reached"));
        assert_eq!(page.state.retained, retained);
        assert!(page.state.blank_frames[0].broadcast_connected.is_none());
        page.state.retained_limit = allowance;

        let created = page.console_eval(&mut doc, &mut forms, "var first=new ChildTransform();");
        assert_eq!(created.errors, 0, "{}", page.report());
        assert_eq!(page.state.retained, retained + 3 * size_of::<usize>());
        let connection = page.state.blank_frames[0].broadcast_connected.as_ref().unwrap().clone();
        assert!(connection.load(Ordering::Acquire));
        let second = page.console_eval(&mut doc, &mut forms, "var second=new ChildTransform();");
        assert_eq!(second.errors, 0, "{}", page.report());
        assert_eq!(page.state.retained, retained + 3 * size_of::<usize>());
        assert!(Arc::ptr_eq(&connection, page.state.blank_frames[0].broadcast_connected.as_ref().unwrap()));

        let detached = page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);");
        assert_eq!(detached.errors, 0, "{}", page.report());
        assert!(!connection.load(Ordering::Acquire));
        assert!(page.state.blank_frames[0].broadcast_connected.is_none());
        let replacement = page.console_eval(&mut doc, &mut forms,
            "document.body.appendChild(f);var replacement=new f.contentWindow.TransformStream();");
        assert_eq!(replacement.errors, 0, "{}", page.report());
        let next = page.state.blank_frames.last().unwrap().broadcast_connected.as_ref().unwrap();
        assert!(next.load(Ordering::Acquire));
        assert!(!Arc::ptr_eq(&connection, next));
        assert!(!connection.load(Ordering::Acquire));
    }

    #[test]
    fn native_transform_stream_retirement_preserves_observable_then_results() {
        for wrapped_then in [false, true] {
            for rejected in [false, true] {
                let source = format!("{CREATE}{}", r#"
                    var finish, independent=0, stale=0;
                    var shared=new Promise(function(resolve,reject){finish=REJECTED?reject:resolve;});
                    if(WRAPPED){
                        var nativeThen=Promise.prototype.then;
                        shared.then=function(yes,no){
                            var result=nativeThen.call(this,yes,no);
                            result.then(function(){independent++;});
                            return result;
                        };
                    }else{
                        function Species(executor){
                            var result=new Promise(executor);
                            result.then(function(){independent++;});
                            return result;
                        }
                        shared.constructor={};
                        shared.constructor[Symbol.species]=Species;
                    }
                    var pair=new w.TransformStream({start(){return shared;},transform(){stale++;}});
                "#.replace("WRAPPED", if wrapped_then { "true" } else { "false" })
                    .replace("REJECTED", if rejected { "true" } else { "false" }));
                let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
                assert_eq!(outcome.errors, 0, "{}", page.report());
                let detached = page.console_eval(&mut doc, &mut forms,
                    "document.body.removeChild(f);finish(42);");
                assert_eq!(detached.errors, 0, "{}", page.report());
                let checked = page.console_eval(&mut doc, &mut forms,
                    "if(stale||independent!==1)throw [stale,independent].join();");
                assert_eq!(checked.errors, 0, "{}", page.report());
            }
        }
    }

    #[test]
    fn native_transform_stream_retirement_keeps_unrelated_shared_promise_observers() {
        let source = format!("{CREATE}{}", r#"
            var resolveStart, stale = 0, unrelated = 0;
            var shared = new w.Promise(function(resolve){resolveStart=resolve;});
            shared.then(function(){unrelated++;});
            var hooks = {start(){return shared;},transform(){stale++;}};
            var first = new w.TransformStream(hooks), second = new w.TransformStream(hooks);
            first.readable.getReader().read().then(function(){stale++;});
            first.writable.getWriter().write(1).then(function(){stale++;});
            second.readable.getReader().read().then(function(){stale++;});
            second.writable.getWriter().write(2).then(function(){stale++;});
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let detached = page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);");
        assert_eq!(detached.errors, 0, "{}", page.report());
        let resolved = page.console_eval(&mut doc, &mut forms, "resolveStart();");
        assert_eq!(resolved.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(stale||unrelated!==1)throw [stale,unrelated].join();");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_transform_stream_detachment_suppresses_queued_thenable_invocation() {
        let source = format!("{CREATE}{}", r#"
            var stale = 0, unrelated = 0;
            var pair = new w.TransformStream({start(){return {then(resolve){stale++;resolve();}};}});
            queueMicrotask(function(){unrelated++;});
            document.body.removeChild(f);
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(stale||unrelated!==1)throw [stale,unrelated].join();");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_transform_stream_retirement_stops_publications_during_a_then_getter() {
        let source = format!("{CREATE}{}", r#"
            var pair = new w.TransformStream(), stale = 0, getter = 0;
            var reader = pair.readable.getReader(), writer = pair.writable.getWriter();
            function delivered(){stale++;}
            writer.write(17).then(delivered, delivered);
            Object.defineProperty(w.Object.prototype,'then',{configurable:true,get:function(){
                if(this.value===17){getter++;document.body.removeChild(f);}
            }});
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let delivered = page.console_eval(&mut doc, &mut forms, r#"
            reader.read().then(delivered, delivered);
            reader.read().then(delivered, delivered);
        "#);
        assert_eq!(delivered.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(stale||getter!==1)throw [stale,getter].join();");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_transform_stream_detachment_retires_a_pending_author_promise() {
        let source = format!("{CREATE}{}", r#"
            var finish, callbacks = 0, unrelated = 0, controller;
            var pair = new w.TransformStream({transform(value,c){
                controller = c;
                return new Promise(function(resolve){finish=resolve;});
            }});
            if (Object.getPrototypeOf(pair.readable) !== w.ReadableStream.prototype ||
                Object.getPrototypeOf(pair.writable) !== w.WritableStream.prototype) throw 'wrong owner';
            var writer = pair.writable.getWriter(), reader = pair.readable.getReader();
            function delivered(){callbacks++;}
            reader.read().then(delivered, delivered);
            writer.write(1).then(delivered, delivered);
            writer.write(2).then(delivered, delivered);
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let detached = page.console_eval(&mut doc, &mut forms, r#"
            if (!finish) throw 'missing pending transform';
            document.body.removeChild(f);
            finish();
            queueMicrotask(function(){unrelated++;});
        "#);
        assert_eq!(detached.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if (callbacks || unrelated!==1) throw 'transform work survived detachment';");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn readable_stream_tee_retires_when_the_branch_realm_is_removed() {
        let source = format!("{CREATE}{}", r#"
            var received = [], upstream = new ReadableStream();
            var branches = w.ReadableStream.prototype.tee.call(upstream);
            if (!upstream.locked || Object.getPrototypeOf(branches[0]) !== w.ReadableStream.prototype)
                throw 'wrong branch owner';
            branches[0].getReader().read().then(function(){received.push('read');},function(){received.push('error');});
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let removed = page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);");
        assert_eq!(removed.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(upstream.locked||received.length)throw 'removed branch realm retained tee authority';");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn readable_stream_tee_rechecks_detachment_between_branch_publications() {
        for command in ["sourceController.enqueue(chunk);", "sourceController.close();"] {
            let source = format!("{CREATE}{}", r#"
                var sourceController, chunk = {}, sibling = 0, detached = false, records = 0;
                var upstream = new ReadableStream({start:function(c){sourceController = c;}});
                var branches = w.ReadableStream.prototype.tee.call(upstream);
                var first = branches[0].getReader(), second = branches[1].getReader();
                first.read();
                first.read().then(function(){sibling++;},function(){sibling++;});
                second.read().then(function(){sibling++;},function(){sibling++;});
                var childPrototype = w.Object.prototype;
                Object.defineProperty(childPrototype, 'then', {configurable:true,get:function(){
                    if (this.done || this.value === chunk) {
                        records++;
                        if (detached) return;
                        document.body.removeChild(f);
                        detached = true;
                    }
                }});
            "#);
            let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
            assert_eq!(outcome.errors, 0, "{}", page.report());
            let delivered = page.console_eval(&mut doc, &mut forms, command);
            assert_eq!(delivered.errors, 0, "{}", page.report());
            let checked = page.console_eval(&mut doc, &mut forms,
                "if(!detached||upstream.locked||sibling||records!==1)throw 'tee published after synchronous detachment';");
            assert_eq!(checked.errors, 0, "{command}: {}", page.report());
        }
    }

    #[test]
    fn readable_stream_tee_suppresses_private_cancel_rejection_after_detachment() {
        let source = format!("{CREATE}{}", r#"
            var rejectSource, rejected = 0, delivered = 0;
            window.addEventListener('unhandledrejection', function(event) {
                rejected++;
                event.preventDefault();
            });
            var upstream = new ReadableStream({cancel:function(){
                document.body.removeChild(f);
                return new Promise(function(resolve, reject){rejectSource = reject;});
            }});
            var branches = w.ReadableStream.prototype.tee.call(upstream);
            function delivery(){delivered++;}
            branches[0].cancel('left').then(delivery, delivery);
            branches[1].cancel('right').then(delivery, delivery);
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let rejected = page.console_eval(&mut doc, &mut forms, "rejectSource('private cancel failed');");
        assert_eq!(rejected.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(upstream.locked||rejected||delivered)throw [upstream.locked,rejected,delivered].join();");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn readable_stream_tee_retires_nested_native_consumers_on_source_detachment() {
        let source = format!("{CREATE}{}", r#"
            var upstream = new w.ReadableStream();
            var outer = ReadableStream.prototype.tee.call(upstream);
            var left = outer[0].tee(), right = outer[1].tee();
            var sink = new WritableStream(), calls = 0;
            function delivered(){calls++;}
            left[0].pipeTo(sink).then(delivered, delivered);
            right[0].values().next().then(delivered, delivered);
            left[1].getReader().read().then(delivered, delivered);
            if(!outer[0].locked||!outer[1].locked||!left[0].locked||!right[0].locked||!sink.locked)
                throw 'missing native consumers';
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let removed = page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);");
        assert_eq!(removed.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(outer[0].locked||outer[1].locked||left[0].locked||right[0].locked||sink.locked||calls)throw 'native consumer survived detachment';");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn readable_stream_tee_retires_already_queued_iterator_reads_without_stopping_other_microtasks() {
        let source = format!("{CREATE}{}", r#"
            var controller, stale = 0, unrelated = 0;
            var upstream = new w.ReadableStream({start(c){controller = c; c.enqueue('buffered');}});
            var branch = ReadableStream.prototype.tee.call(upstream)[0];
            var iterator = branch.values();
            function delivered(){stale++;}
        "#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let detached = page.console_eval(&mut doc, &mut forms, r#"
            iterator.next().then(delivered, delivered);
            iterator.next().then(delivered, delivered);
            queueMicrotask(function(){unrelated++;});
            document.body.removeChild(f);
        "#);
        assert_eq!(detached.errors, 0, "{}", page.report());
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(branch.locked||stale||unrelated!==1)throw 'queued iterator work survived tee retirement';");
        assert_eq!(checked.errors, 0, "{}", page.report());
    }

    #[test]
    fn fetch_response_relevant_realm_clone_binary_results_and_borrowed_promises_are_real() {
        let source=format!("{CREATE}{}",r#"
var child=new w.Response('native'),copy=Response.prototype.clone.call(child),count=0;
if(Object.getPrototypeOf(copy)!==w.Response.prototype||Object.getPrototypeOf(copy.headers)!==w.Headers.prototype||child.headers===copy.headers)throw 'clone relevant realm';
var p=Response.prototype.arrayBuffer.call(child);if(Object.getPrototypeOf(p)!==Promise.prototype)throw 'callee Promise realm';p.then(function(buffer){if(Object.getPrototypeOf(buffer)!==w.ArrayBuffer.prototype||new w.Uint8Array(buffer)[0]!==110)throw 'response binary relevant realm';count++;});
copy.text().then(function(text){if(text!=='native')throw 'native copied bytes';count++;});
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(count!==2)throw 'actual native body results';").errors,0,"{}",page.report());
    }

    #[test]
    fn fetch_response_blob_borrowed_callee_promise_and_receiver_blob_realms() {
        let source=format!("{CREATE}{}",r#"
var child=new w.Response(null,{headers:{'Content-Type':'text/plain'}}), count=0;
var childBlob=w.Blob, childPromise=w.Promise, parentPromise=Promise;
var borrowed=Response.prototype.blob, ownChild=w.Response.prototype.blob;
var parent=new Response();
var p=borrowed.call(child), q=ownChild.call(parent);
if(Object.getPrototypeOf(p)!==parentPromise.prototype||Object.getPrototypeOf(q)!==childPromise.prototype)throw 'promise realm';
p.then(function(blob){if(Object.getPrototypeOf(blob)!==childBlob.prototype||blob.type!=='text/plain')throw 'child Blob realm';count++;});
q.then(function(blob){if(Object.getPrototypeOf(blob)!==Blob.prototype||blob.type!=='')throw 'parent Blob realm';count++;});
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(count!==2)throw 'native Blob settlement realm';").errors,0,"{}",page.report());
    }


    #[test]
    fn fetch_body_read_does_not_revive_a_removed_receiver_realm() {
        let source = format!("{CREATE}{}", r#"
var RootPromise=Promise, ChildBlob=w.Blob, ChildFormData=w.FormData, phases=[];
var headers={'Content-Type':'application/x-www-form-urlencoded'};
var childResponse=new w.Response('child');
var childForm=new w.Response('name=child',{headers:headers});
var childRequest=new w.Request('http://child.test/item',{method:'POST',body:'name=retired',headers:headers});
var pending=Response.prototype.blob.call(childResponse);
var pendingForm=Response.prototype.formData.call(childForm);
var pendingRequest=Request.prototype.formData.call(childRequest);
if(Object.getPrototypeOf(pending)!==RootPromise.prototype||
   Object.getPrototypeOf(pendingForm)!==RootPromise.prototype||
   Object.getPrototypeOf(pendingRequest)!==RootPromise.prototype) throw 'native Promise realm';
pending.then(function(blob){
    if(Object.getPrototypeOf(blob)!==ChildBlob.prototype) throw 'receiver Blob realm';
    phases.push('live child');
});
pendingForm.then(function(data){
    if(Object.getPrototypeOf(data)!==ChildFormData.prototype||data.get('name')!=='child')throw 'receiver FormData realm';
    phases.push('child form');
});
pendingRequest.then(function(){phases.push('retired child');},function(){phases.push('retired failure');});
Promise.resolve().then(function(){phases.push('microtask');});
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let first = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, first).unwrap().errors, 0, "{}", page.report());
        let form = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, form).unwrap().errors, 0, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms,
            "if(phases.join(',')!=='microtask,live child,child form') throw phases.join(','); f.remove();");
        assert_eq!(result.errors, 0, "{}", page.report());
        let second = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, second).unwrap().errors, 0);
        let result = page.console_eval(&mut doc, &mut forms,
            "if(phases.join(',')!=='microtask,live child,child form') throw phases.join(',');");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn fetch_headers_native_values_have_independent_child_realm_roots_and_saved_methods() {
        let source=format!("{CREATE}{}",r#"
var main=new Headers({x:'main'}),child=new w.Headers({x:'child'}),get=w.Headers.prototype.get;
if(Headers===w.Headers||Headers.prototype===w.Headers.prototype||Object.getPrototypeOf(child)!==w.Headers.prototype||get.call(main,'x')!=='main'||Headers.prototype.get.call(child,'x')!=='child')throw 'real realm values';
var iter=child.entries();if(Object.getPrototypeOf(iter.next())!==w.Object.prototype||Object.getPrototypeOf(child.getSetCookie())!==w.Array.prototype||Object.getPrototypeOf(iter.next)!==w.Function.prototype)throw 'native iterator result realm';
var copy=new w.Headers(main);main.set('x','changed');if(copy.get('x')!=='main')throw 'independent cross realm copy';
"#);
        let (_,_,page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
    }

    #[test]
    fn html_reflector_child_realm_saved_accessors_revalidate_origin_and_refuse_child_writes() {
        let source=format!("{CREATE}{}",r#"
var root=document.documentElement,childRoot=w.document.documentElement,calls=0;
var get=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'hidden').get,set=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'hidden').set;
var childGet=w.Object.getOwnPropertyDescriptor(w.HTMLElement.prototype,'hidden').get;
if(get===childGet||Object.getPrototypeOf(childGet)!==w.Function.prototype||childGet.call(root)!==false||get.call(childRoot)!==false)throw 'real realm accessors';
var caught=false;try{set.call(childRoot,{toString:function(){calls++;return '';}});}catch(e){caught=e.name==='NotSupportedError';}if(!caught||calls!==0)throw 'child write refusal before conversion';
var read=w.Function('n','return n.hidden;');root.hidden=true;if(read(root)!==true||childGet.call(root)!==true)throw 'same origin HTML read';
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location{url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        for denied in ["read(root);","childGet.call(root);","get.call(childRoot);","set.call(childRoot,{toString:function(){calls++;return '';}});"] {
            assert_eq!(page.console_eval(&mut doc,&mut forms,denied).errors,1,"{denied}: {}",page.report());
        }
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(calls!==0||root.hidden!==true)throw 'denied access changed state';root.hidden=false;").errors,0,"{}",page.report());
    }

    #[test]
    fn global_is_finite_is_an_ordinary_per_realm_window_function() {
        let source = format!("{CREATE}{}", r#"
var main=isFinite, child=w.isFinite;
var d=Object.getOwnPropertyDescriptor(window,'isFinite'),cd=w.Object.getOwnPropertyDescriptor(w,'isFinite');
if(d.value!==main||d.enumerable||!d.writable||!d.configurable||
   cd.value!==child||cd.enumerable||!cd.writable||!cd.configurable)throw 'global descriptors';
if(main!==window.isFinite||main===Number.isFinite||main===child||
   child.name!=='isFinite'||child.length!==1||Object.hasOwn(child,'prototype')||
   Object.getPrototypeOf(main)!==Function.prototype||Object.getPrototypeOf(child)!==w.Function.prototype)
    throw 'stable native identity and realm';
var caught=false;
try{new main();}catch(e){caught=e instanceof TypeError;}
if(!caught)throw 'nonconstructible global function';
caught=false;
try{child(Symbol());}catch(e){caught=Object.getPrototypeOf(e)===w.TypeError.prototype;}
if(!caught)throw 'conversion exception realm';
window.isFinite=17;
if(isFinite!==17||!child('4')||!main('7'))throw 'replace and retained callable';
if(!delete window.isFinite||typeof isFinite!=='undefined'||'isFinite' in window||
   Object.getOwnPropertyDescriptor(window,'isFinite')!==undefined||w.isFinite!==child)
    throw 'deletion and child independence';
Object.defineProperty(window,'isFinite',d);
if(isFinite!==main||Number.isFinite('7')||!isFinite('7'))throw 'restored ordinary binding';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        page.set_location(&crate::navigation::Location {
            url: Some(crate::url::parse("https://other.test/").unwrap().0),
            path: None, fragment: None, root: None,
        });
        let denied = page.console_eval(&mut doc, &mut forms, "w.isFinite;");
        assert_eq!(denied.errors, 1, "{}", page.report());
    }

    #[test]
    fn animation_saved_natives_keep_supported_targets_and_foreign_origin_checks() {
        let source=format!("{CREATE}{}",r#"
var frame=requestAnimationFrame,cancel=cancelAnimationFrame,effects=0,refused=0;
var callback=function(){},pending=frame(callback),argument={valueOf:function(){effects++;return pending;}};
for(var action of [function(){frame.call(w,callback);},function(){frame.apply(w,[callback]);},function(){frame.bind(w)(callback);},function(){cancel.call(w,argument);},function(){cancel.apply(w,[argument]);},function(){cancel.bind(w)(argument);}]){
 try{action();}catch(e){if(e.name!=='NotSupportedError')throw e;refused++;}
}
if(refused!==6||effects!==0||typeof w.requestAnimationFrame!=='undefined'||typeof w.cancelAnimationFrame!=='undefined')throw 'child target boundary';
var foreign=w.Function('fn','arg','return fn.call(undefined,arg);');
var same=foreign(frame,callback);foreign(cancel,{valueOf:function(){effects++;return same;}});
if(effects!==1)throw 'same origin owner fallback';
var boundForeign=foreign.bind(null,cancel);effects=0;
"#);
        let(mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());assert_eq!(page.state.animation_frames.len(),1);
        let pending=page.state.animation_frames.front().unwrap().id;let next=page.state.next_animation_frame;
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,root:None,fragment:None});
        for action in ["foreign(cancel,argument);","foreign.apply(null,[cancel,argument]);","boundForeign(argument);"] {
            let outcome=page.console_eval(&mut doc,&mut forms,action);assert_eq!(outcome.errors,1,"{action}: {}",page.report());
            let outcome=page.console_eval(&mut doc,&mut forms,"if(effects!==0)throw 'forbidden conversion';");assert_eq!(outcome.errors,0,"{}",page.report());
            assert_eq!(page.state.animation_frames.len(),1);assert_eq!(page.state.animation_frames.front().unwrap().id,pending);assert_eq!(page.state.next_animation_frame,next);
        }
    }

    #[test]
    fn base_node_interfaces_keep_owner_suffixes_and_foreign_polyfills_guarded() {
        let source=format!("{CREATE}{}",r#"
var RootNode=Node,RootElement=Element,ChildNode=w.Node,ChildElement=w.Element,childBody=w.document.body,root=document.createElement('div'),text=document.createTextNode('x'),attr=document.createAttribute('data-x'),effects=0;
if(ChildNode===Node||ChildElement===Element||Object.getPrototypeOf(w.HTMLElement)!==ChildElement||Object.getPrototypeOf(ChildElement)!==ChildNode||Object.getPrototypeOf(ChildNode)!==w.EventTarget)throw 'child constructors';
if(!(childBody instanceof w.HTMLElement)||!(childBody instanceof ChildNode)||childBody instanceof RootNode||!(w.document instanceof ChildNode)||w.document instanceof RootNode||w.location instanceof ChildNode||!(root instanceof RootElement)||root instanceof ChildElement)throw 'owner suffixes';
if(!ChildNode.prototype.isPrototypeOf(childBody)||!ChildElement.prototype.isPrototypeOf(childBody)||ChildElement.ELEMENT_NODE!==1||Object.getPrototypeOf(ChildNode.prototype)!==w.EventTarget.prototype)throw 'child prototype suffix';
Object.defineProperty(Element.prototype,'polyfillOwner',{configurable:true,get:function(){effects++;return this;}});var read=w.Function('x','return x.polyfillOwner;'),isNode=w.Function('x','C','return x instanceof C;'),hasBase=w.Function('p','x','return p.isPrototypeOf(x);'),construct=w.Function('C','a','return new C(a);');
if(read(root)!==root||effects!==1||!isNode(text,RootNode)||!hasBase(RootNode.prototype,attr))throw 'same-origin use';
var argument={toString:function(){effects++;return 'unused';}};
document.title='node-interface-owners-ok';
"#);
        let(mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());assert_eq!(outcome.errors,0,"{}",page.report());assert_eq!(doc.title,"node-interface-owners-ok");
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,root:None,fragment:None});let allocations=page.runtime.window_allocation_state_for_test();
        for operation in ["read(root);","isNode(text,RootNode);","hasBase(RootNode.prototype,attr);","ChildNode.prototype.isPrototypeOf(childBody);","childBody instanceof ChildElement;","construct(RootElement,argument);"] {
            let out=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(out.errors,1,"{operation}: {}",page.report());assert!(page.report().contains("same-origin"),"{operation}: {}",page.report());assert_eq!(page.runtime.window_allocation_state_for_test(),allocations,"{operation}");
        }
        let out=page.console_eval(&mut doc,&mut forms,"if(effects!==1)throw 'foreign getter/conversion';");assert_eq!(out.errors,0,"{}",page.report());
    }
    #[test]
    fn native_window_interface_preserves_global_identity_realm_and_access_guards() {
        let source = format!("{CREATE}{}", r#"
var Main = Window, Child = w.Window, P = Main.prototype, CP = Child.prototype;
var N = Object.getPrototypeOf(P), CN = Object.getPrototypeOf(CP), tag = Symbol.toStringTag;
if (typeof Main !== 'function' || Main.name !== 'Window' || Main.length !== 0 ||
    Object.getPrototypeOf(Main) !== EventTarget || Object.getPrototypeOf(Child) !== w.EventTarget ||
    Main === Child || P === CP || N === CN || N[tag] !== 'WindowProperties' ||
    Object.getPrototypeOf(N) !== EventTarget.prototype || Object.getPrototypeOf(CN) !== w.EventTarget.prototype)
    throw 'real independent interface ancestry';
if (window.constructor !== Main || Object.getPrototypeOf(window) !== P || Object.getPrototypeOf(w) !== CP ||
    !(window instanceof Main) || !(window instanceof EventTarget) || !(w instanceof Child) ||
    w instanceof Main || window instanceof Child || !CP.isPrototypeOf(w)) throw 'native Window identities';
if (window[tag] !== 'Window' || w.Function('return window[Symbol.toStringTag];')() !== 'Window' ||
    window.document !== document ||
    window.self !== window || window.globalThis !== window) throw 'global host identity';
var rejected = 0;
try { new Main(); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
try { Main(); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
try { Object.setPrototypeOf(P, Object.prototype); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
try { Object.setPrototypeOf(N, Object.prototype); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
try { Object.defineProperty(N,'item',{value:1}); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
try { Object.preventExtensions(N); } catch(e) { if(e instanceof TypeError) rejected++; else throw e; }
if (rejected !== 6 || !Object.isExtensible(N) || delete N[tag] || delete N.absent) throw 'protected interfaces';
var marker = {}, reads=0;
Object.defineProperty(P,'localProbe',{configurable:true,get:function(){reads++;return this===window?marker:null;}});
if (window.localProbe !== marker || Object.hasOwn(window,'localProbe') || reads !== 1) throw 'ordinary guarded prototype lookup';
delete P.localProbe;
window.Window = 17;
if (Object.getPrototypeOf(window) !== P || !(window instanceof Main) || window.constructor !== Main) throw 'saved identity';
window.Window = Main;
document.title = 'verified-window-interface';
"#);
        let (mut doc, mut forms, mut page, out) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(out.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "verified-window-interface");
        page.set_location(&crate::navigation::Location {
            url: Some(crate::url::parse("https://other.test/").unwrap().0),
            path: None, root: None, fragment: None,
        });
        let allocations = page.runtime.window_allocation_state_for_test();
        for operation in ["Object.getPrototypeOf(w);", "w.Window;", "w instanceof Child;", "CP.isPrototypeOf(w);"] {
            let out = page.console_eval(&mut doc, &mut forms, operation);
            assert_eq!(out.errors, 1, "{operation}: {}", page.report());
            assert!(page.report().contains("same-origin"), "{operation}: {}", page.report());
            assert_eq!(page.runtime.window_allocation_state_for_test(), allocations);
        }
    }

    #[test]
    fn standalone_event_target_realms_and_saved_foreign_capabilities_are_guarded() {
        let source=format!("{CREATE}{}",r#"
var ChildTarget=w.EventTarget,RootTarget=EventTarget,child=new ChildTarget(),root=new EventTarget(),bound=ChildTarget.bind(null),rootBound=RootTarget.bind(null),effects=0;
if(ChildTarget===EventTarget||Object.getPrototypeOf(ChildTarget)!==w.Function.prototype||Object.getPrototypeOf(child)!==ChildTarget.prototype||Object.getPrototypeOf(root)!==EventTarget.prototype)throw 'owner prototypes';
if(!(child instanceof ChildTarget)||child instanceof EventTarget||!(root instanceof EventTarget)||root instanceof ChildTarget||!(new bound() instanceof ChildTarget)||!ChildTarget.prototype.isPrototypeOf(child))throw 'owner instanceof';
if(child.addEventListener!==ChildTarget.prototype.addEventListener||Object.getPrototypeOf(child.addEventListener)!==w.Function.prototype)throw 'method owner';
var e=document.createEvent('Event');e.initEvent('x',false,false);child.addEventListener('x',function(ev){if(this!==child||ev.target!==child)throw 'child dispatch';effects++;});if(!child.dispatchEvent(e)||effects!==1)throw 'real child listener';
var read=w.Function('x','return x.addEventListener;'),inspect=w.Function('x','return Object.getPrototypeOf(x);'),inherit=w.Function('p','x','return p.isPrototypeOf(x);'),instance=w.Function('x','C','return x instanceof C;'),construct=w.Function('C','a','return new C(a);'),constructBound=w.Function('C','return new C();');
if(read(root)!==root.addEventListener||inspect(root)!==EventTarget.prototype||!inherit(EventTarget.prototype,root)||!instance(root,EventTarget)||!(construct(RootTarget,{toString:function(){throw 'unused';}}) instanceof RootTarget))throw 'same-origin borrowing';
var add=child.addEventListener,arg={toString:function(){effects++;return 'x';}},options={get capture(){effects++;return false;}},callback=function(){},invoke=function(){add.call(child,arg,callback,options);};
var rootDiv=document.body,addRoot=EventTarget.prototype.addEventListener,boundRoot=addRoot.bind(rootDiv),callRoot=w.Function('add','target','arg','cb','options','return add.call(target,arg,cb,options);'),applyRoot=w.Function('add','target','args','return add.apply(target,args);'),invokeBoundRoot=w.Function('fn','args','return fn.apply(null,args);'),rootArgs=[arg,callback,options];
callRoot(addRoot,rootDiv,'local-before',callback,false);
applyRoot(addRoot,rootDiv,['local-before',callback,false]);invokeBoundRoot(boundRoot,['local-before',callback,false]);
var mouse=document.createEvent('MouseEvent');mouse.initMouseEvent('before',false,false,null,0,0,0,0,0,false,false,false,false,0,child);if(mouse.relatedTarget!==child)throw 'related target identity';
document.title='event-target-realms-ok';
"#);
        let(mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());assert_eq!(outcome.errors,0,"{}",page.report());assert_eq!(doc.title,"event-target-realms-ok");
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,root:None,fragment:None});
        let allocations=page.runtime.window_allocation_state_for_test();let targets=page.state.standalone_targets.len();let listeners=page.state.listeners.len();let retained=page.state.retained;
        for operation in ["new ChildTarget();","new bound();","construct(RootTarget,arg);","constructBound(rootBound);","read(root);","inspect(root);","inherit(RootTarget.prototype,root);","instance(root,RootTarget);","Object.getPrototypeOf(child);","ChildTarget.prototype.isPrototypeOf(child);","invoke();","callRoot(addRoot,rootDiv,arg,callback,options);","applyRoot(addRoot,rootDiv,rootArgs);","invokeBoundRoot(boundRoot,rootArgs);","mouse.initMouseEvent('after',false,false,null,0,0,0,0,0,false,false,false,false,0,child);"] {
            let out=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(out.errors,1,"{operation}: {}",page.report());assert!(page.report().contains("same-origin"),"{operation}: {}",page.report());assert_eq!(page.runtime.window_allocation_state_for_test(),allocations,"{operation}");assert_eq!(page.state.standalone_targets.len(),targets);assert_eq!(page.state.listeners.len(),listeners);assert_eq!(page.state.retained,retained);
        }
        let out=page.console_eval(&mut doc,&mut forms,"if(effects!==1||mouse.type!=='before')throw 'foreign effects';");assert_eq!(out.errors,0,"{}",page.report());
    }

    #[test]
    fn performance_mark_options_clone_once_and_publish_only_valid_marks() {
        let source = r#"
var trace='', shared={count:3}, data={left:shared,right:shared};
data.self=data;
var options={
 get detail(){trace+='d';return data;},
 get startTime(){trace+='s';return {valueOf:function(){trace+='n';return 42.5;}};},
 get unused(){throw 'irrelevant';}
};
var later=performance.mark('later',options);
if(trace!=='dsn'||later.startTime!==42.5||later.duration!==0)throw 'conversion';
shared.count=8;
if(later.detail===data||later.detail.self!==later.detail||
   later.detail.left!==later.detail.right||later.detail.left.count!==3)throw 'clone';
var early=performance.mark('early',{startTime:0,detail:'ok'});
var same=performance.mark('same',{startTime:0,detail:false});
var values=performance.getEntriesByType('mark');
if(values[0]!==early||values[1]!==same||values[2]!==later||
   early.detail!=='ok'||same.detail!==false)throw 'order';
var automatic=performance.mark('auto',{});
if(automatic.detail!==null||automatic.startTime>performance.now())throw 'defaults';
var errors=0;
try{performance.mark('a',{startTime:-1});}catch(e){if(e.name==='TypeError')errors++;}
try{performance.mark('b',{startTime:NaN});}catch(e){if(e.name==='TypeError')errors++;}
try{performance.mark('c',{detail:function(){}});}catch(e){if(e.name==='DataCloneError')errors++;}
try{performance.mark('responseEnd',{});}catch(e){if(e.name==='SyntaxError')errors++;}
try{performance.mark('d',1);}catch(e){if(e.name==='TypeError')errors++;}
try{performance.mark('responseEnd',{startTime:Infinity});}catch(e){if(e.name==='TypeError')errors++;}
if(errors!==6||performance.getEntriesByType('mark').length!==4)throw 'failed mark leaked';
var hit=0, inner, token={};
var outer=performance.mark('outer',{startTime:7,detail:{
 get nested(){hit++;inner=performance.mark('inner',{startTime:7});return 42;}
}});
var list=performance.getEntriesByType('mark');
if(hit!==1||outer.detail.nested!==42||list.indexOf(inner)+1!==list.indexOf(outer))throw 'reentrant';
try{performance.mark('abort',{detail:{get value(){throw token;}}});throw 'not thrown';}
catch(e){if(e!==token)throw 'getter exception';}
if(performance.getEntriesByType('mark').length!==list.length)throw 'partial clone';
"#;
        let (_, _, page, outcome) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn performance_marks_and_entry_lists_are_document_local_snapshots() {
        let source = r#"
if(performance.navigation!==undefined||performance.getEntriesByType('navigation').length)throw 'no measurement';
var conversions=0;
var first=performance.mark({toString:function(){conversions++;return 'ready';}});
var list=performance.getEntriesByType('mark');
var second=performance.mark('ready');
if(!Array.isArray(list)||list.length!==1||list[0]!==first||first===second||conversions!==1)throw 'snapshot';
if(first.name!=='ready'||first.entryType!=='mark'||first.startTime<0||first.startTime>second.startTime||
   second.startTime>performance.now()||second.duration!==0||second.detail!==null)throw 'mark data';
list[0]=null;
var next=performance.getEntriesByType('mark');
if(next.length!==2||next[0]!==first||next[1]!==second||performance.getEntriesByType('other').length)throw 'list mutation';
"#;
        let (_, _, page, outcome) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let (_, _, page, outcome) = start("if(performance.getEntriesByType('mark').length)throw 'leak';",
            &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn navigation_timing_is_measured_readonly_stable_and_owner_guarded() {
        let(mut doc,mut forms,mut page,outcome)=start("if(performance.timing!==undefined||('timing' in performance))throw 'fabricated measurement';",&crate::csp::PolicySet::default());assert_eq!(outcome.errors,0,"{}",page.report());
        let trace=crate::network_trace::Trace::default();let ticket=trace.begin("GET","https://example.test/parent/page","document");ticket.phase(crate::network_trace::PhaseKind::Send);ticket.received(1);ticket.response(200);let timing=ticket.document_timing().unwrap();ticket.complete(200,Some(1),Some(1),"");page.set_navigation_timing(Some(timing));
        let source=format!("{CREATE}{}",r#"
var savedTiming=performance.timing,savedPerformance=performance,stamp=savedTiming.responseStart;
var legacyNav=performance.navigation,navList=performance.getEntriesByType('navigation'),navEntry=navList[0];
if(legacyNav.type!==0||legacyNav!==performance.navigation||!Array.isArray(navList)||navList.length!==1||
   navEntry!==performance.getEntriesByType('navigation')[0]||navEntry.type!=='navigate'||navEntry.entryType!=='navigation'||
   navEntry.startTime!==0||navEntry.responseStart!==stamp-savedTiming.navigationStart||
   navEntry.responseEnd!==savedTiming.responseEnd-savedTiming.navigationStart)throw 'navigation snapshot';
legacyNav.type=1;navEntry.type='reload';
if(performance.navigation.type!==0||navEntry.type!=='navigate')throw 'timing mutation';
if(savedTiming!==performance.timing||!('responseStart' in savedTiming)||('redirectStart' in savedTiming)||stamp<=0||Math.floor(stamp)!==stamp||savedTiming.navigationStart>savedTiming.requestStart||savedTiming.requestStart>stamp||stamp>savedTiming.responseEnd)throw 'measured timing';
if(typeof savedTiming.extraMember!=='undefined'||savedTiming.redirectStart!==undefined||
    'extraMember' in savedTiming)throw 'unknown timing';
var measured=[];
for(var field in savedTiming) {
 if(typeof savedTiming[field]!=='number'||savedTiming[field]<=0)throw 'unmeasured';
 measured.push(field);
}
if(measured.join(',')!=='navigationStart,requestStart,responseStart,responseEnd'||
   Object.keys(savedTiming).length!==0)throw 'timing names';
savedTiming.responseStart=17;performance.timing=17;if(savedTiming.responseStart!==stamp||performance.timing!==savedTiming)throw 'readonly timing';
var strictErrors=0;try{(function(){'use strict';savedTiming.responseStart=17;})();}catch(e){if(e.name==='TypeError')strictErrors++;}if(strictErrors!==1)throw 'strict readonly';
var childEnumerate=w.Function('t','for(var key in t)return key;');
if(childEnumerate(savedTiming)!=='navigationStart')throw 'same-origin keys';
var childRead=w.Function('t','return t.responseStart;'),childPerformance=w.Function('p','return p.timing.responseStart;');
if(childRead(savedTiming)!==stamp||childPerformance(savedPerformance)!==stamp)throw 'same-origin timing';
"#);
        let outcome=page.console_eval(&mut doc,&mut forms,&source);assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://example.test/same-document#hash").unwrap().0),path:None,root:None,fragment:None});
        let outcome=page.console_eval(&mut doc,&mut forms,"if(performance.timing!==savedTiming||savedTiming.responseStart!==stamp)throw 'history replaced timing';");assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,root:None,fragment:None});let allocations=page.runtime.window_allocation_state_for_test();
        for operation in ["childRead(savedTiming);","childRead(navEntry);","childEnumerate(legacyNav);","childPerformance(savedPerformance);","childEnumerate(savedTiming);"] {let outcome=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(outcome.errors,1,"{}",page.report());assert!(page.report().contains("same-origin"));assert_eq!(page.runtime.window_allocation_state_for_test(),allocations);}
        let outcome=page.console_eval(&mut doc,&mut forms,"if(savedTiming.responseStart!==stamp)throw 'foreign read mutated timing';");assert_eq!(outcome.errors,0,"{}",page.report());
    }

    #[test]
    fn namespaced_creation_child_first_method_read_keeps_main_owner_prototype() {
        let source=format!("{CREATE}{}",r#"
var rootDocument=document,read=w.Function('doc','return doc.createElementNS;');
var first=read(rootDocument);
if(Object.getPrototypeOf(first)!==Function.prototype||Object.getPrototypeOf(first)===w.Function.prototype||first!==document.createElementNS||first.length!==2)throw 'method owner realm';
if(first.call(rootDocument,'http://www.w3.org/1999/xhtml','div').ownerDocument!==document)throw 'real factory';
document.title='creation-owner-ok';
"#);
        let(doc,_,page,result)=start(&source,&crate::csp::PolicySet::default());assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.title,"creation-owner-ok");
    }

    #[test]
    fn namespaced_creation_saved_child_callers_guard_main_document_before_coercion() {
        let source=format!("{CREATE}{}",r#"
var ns='http://www.w3.org/1999/xhtml',factory=document.createElementNS,rootDocument=document,bound=factory.bind(document),effects=0;
var argument={toString:function(){effects++;return ns;}};
var argumentsList=[argument,'div'];
var call=w.Function('factory','doc','args','return factory.call(doc,args[0],args[1]);');
var apply=w.Function('factory','doc','args','return factory.apply(doc,args);');
var invokeBound=w.Function('bound','args','return bound.apply(null,args);');
if(call(factory,rootDocument,argumentsList).ownerDocument!==document||apply(factory,rootDocument,argumentsList).ownerDocument!==document||invokeBound(bound,argumentsList).ownerDocument!==document||effects!==3)throw 'same-origin creation';
"#);
        let(mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());assert_eq!(result.errors,0,"{}",page.report());let nodes=doc.nodes.len();
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,root:None,fragment:None});let allocations=page.runtime.window_allocation_state_for_test();
        for operation in ["call(factory,rootDocument,argumentsList);","apply(factory,rootDocument,argumentsList);","invokeBound(bound,argumentsList);"] {
            let result=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(result.errors,1,"{}",page.report());assert!(page.report().contains("same-origin"));assert_eq!(doc.nodes.len(),nodes);assert_eq!(page.runtime.window_allocation_state_for_test(),allocations);
        }
        let result=page.console_eval(&mut doc,&mut forms,"if(effects!==3)throw 'denied conversion ran';");assert_eq!(result.errors,0,"{}",page.report());
    }

    #[test]
    fn location_instance_prototype_lookup_uses_fresh_real_owner_and_getter_receiver() {
        let source=format!("{CREATE}{}",r#"
var rootLocation=location,childLocation=w.location;
// These precede every child intrinsic read, including Object and Function.
if(childLocation.prototype!==undefined||('prototype' in childLocation)||location.prototype!==undefined||('prototype' in location))throw 'fresh instance absence';
Object.prototype.prototype=17;
w.eval('Object.prototype.prototype=29;');
if(location.prototype!==17||childLocation.prototype!==29||!('prototype' in location)||!('prototype' in childLocation))throw 'owner realm tail';
delete Object.prototype.prototype;w.eval('delete Object.prototype.prototype;');
var rootReads=0;
Object.defineProperty(Object.prototype,'prototype',{get:function(){if(this!==rootLocation)throw 'root receiver';rootReads++;return 31;},configurable:true});
w.eval("var childReads=0;Object.defineProperty(Object.prototype,'prototype',{get:function(){if(this!==location)throw 'child receiver';childReads++;return 37;},configurable:true});");
if(!('prototype' in location)||!('prototype' in childLocation)||rootReads!==0||w.childReads!==0)throw 'presence invoked getter';
if(location.prototype!==31||childLocation.prototype!==37||rootReads!==1||w.childReads!==1)throw 'real getter';
delete Object.prototype.prototype;w.eval('delete Object.prototype.prototype;');
if(location.prototype!==undefined||childLocation.prototype!==undefined||('prototype' in location)||('prototype' in childLocation))throw 'tail deletion';
if(location.href!=='https://example.test/parent/page'||childLocation.href!=='about:blank')throw 'lookup navigated';
document.title='location-owner-ok';
"#);
        let(doc,_,page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(doc.title,"location-owner-ok");
        assert!(page.state.navigation.is_none());
    }

    #[test]
    fn location_inherited_member_calls_read_before_arguments_and_keep_receiver() {
        for expression in ["location.prototype(argument())","location['prototype'](argument())","location?.prototype(argument())","location.prototype?.(argument())","childLocation.prototype(argument())","childLocation?.prototype(argument())","childLocation.prototype?.(argument())"] {
            let source=format!("{CREATE}{}var expected={};if({expression}!==19||order!=='getargcall')throw 'call lookup order';",r#"
var childLocation=w.location,order='';
function argument(){order+='arg';return 17;}
function getter(){if(this!==expected)throw 'getter receiver';order+='get';return function(n){if(this!==expected)throw 'call receiver';order+='call';return n+2;};}
Object.defineProperty(Object.prototype,'prototype',{get:getter,configurable:true});
Object.defineProperty(w.Object.prototype,'prototype',{get:getter,configurable:true});
"#,if expression.starts_with("childLocation") {"childLocation"}else{"location"});
            let(mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
            assert_eq!(outcome.errors,0,"{expression}: {}",page.report());
            let outcome=page.console_eval(&mut doc,&mut forms,"delete Object.prototype.prototype;delete w.Object.prototype.prototype;order='';if(location.prototype?.(argument())!==undefined||childLocation.prototype?.(argument())!==undefined||order!=='')throw 'absent optional call effects';");
            assert_eq!(outcome.errors,0,"{}",page.report());
            assert!(page.state.navigation.is_none());
        }
    }

    #[test]
    fn location_saved_receivers_validate_origin_before_lookup_or_allocation() {
        let source=format!("{CREATE}{}",r#"
var savedRootLocation=location,savedChildLocation=w.location;
var readLocation=w.Function('l','return l.prototype;'),hasLocation=w.Function('l',"return 'prototype' in l;");
var rootReads=0;
Object.defineProperty(Object.prototype,'prototype',{get:function(){rootReads++;return 1;},configurable:true});
w.eval("Object.defineProperty(Object.prototype,'prototype',{get:function(){throw 'foreign getter ran';},configurable:true});");
"#);
        let(mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        let before=page.runtime.window_allocation_state_for_test();
        for operation in ["savedChildLocation.prototype;","'prototype' in savedChildLocation;","readLocation(savedRootLocation);","hasLocation(savedRootLocation);"] {
            let outcome=page.console_eval(&mut doc,&mut forms,operation);
            assert_eq!(outcome.errors,1,"{operation}: {}",page.report());
            assert!(page.report().contains("same-origin"),"{}",page.report());
            assert_eq!(page.runtime.window_allocation_state_for_test(),before);
            assert!(page.state.navigation.is_none());
        }
        let outcome=page.console_eval(&mut doc,&mut forms,"if(rootReads!==0)throw 'foreign lookup effects';delete Object.prototype.prototype;");
        assert_eq!(outcome.errors,0,"{}",page.report());

        // A never-initialized child must also deny before allocating its roots.
        let(mut doc,mut forms,mut page,outcome)=start(&format!("{CREATE}var saved=w.location;"),&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        let before=page.runtime.window_allocation_state_for_test();
        for operation in ["saved.prototype;","'prototype' in saved;"] {
            let outcome=page.console_eval(&mut doc,&mut forms,operation);
            assert_eq!(outcome.errors,1,"{}",page.report());
            assert!(page.report().contains("same-origin"),"{}",page.report());
            assert_eq!(page.runtime.window_allocation_state_for_test(),before);
        }
    }

    #[test]
    fn location_lookup_does_not_expand_other_keys_or_mutation_authority() {
        let(mut doc,mut forms,mut page,outcome)=start(&format!("{CREATE}var childLocation=w.location;Object.prototype.valueOf=function(){{throw 'unsafe inherited conversion';}};if(location.valueOf!==undefined||('valueOf' in location))throw 'broadened Location tail';"),&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        for operation in ["childLocation.constructor;","location.constructor;","childLocation.valueOf;","location.arbitraryAbsentKey;","location.prototype=3;","childLocation.prototype=3;","Object.defineProperty(location,'prototype',{value:3});","Object.defineProperty(childLocation,'prototype',{value:3});","childLocation.href='/unexpected';"] {
            let outcome=page.console_eval(&mut doc,&mut forms,operation);
            assert_eq!(outcome.errors,1,"{operation}: {}",page.report());
            assert!(page.state.navigation.is_none());
        }
        let outcome=page.console_eval(&mut doc,&mut forms,"if(location.prototype!==undefined||childLocation.prototype!==undefined||location.href!=='https://example.test/parent/page'||childLocation.href!=='about:blank')throw 'denied mutation changed receiver';");
        assert_eq!(outcome.errors,0,"{}",page.report());
        let mut bridge=Bridge {doc:&mut doc,forms:&mut forms,state:&mut page.state};
        for handle in [window(0)+3,window(0)+8,window(MAX_BLANK_FRAMES-1)+2] {
            assert_eq!(bridge.location_instance_owner(handle),None);
            assert!(!bridge.ordinary_lookup_tail_property(handle,"prototype"));
            assert!(bridge.get(handle,"prototype").is_err());
        }
        bridge.state.location=None;
        assert_eq!(bridge.location_instance_owner(LOCATION),None);
        assert!(!bridge.ordinary_lookup_tail_property(LOCATION,"prototype"));
        assert!(bridge.get(LOCATION,"prototype").is_err());
    }

    #[test]
    fn animation_absence_checks_keep_saved_foreign_element_readers_guarded() {
        let source=format!("{CREATE}var element=document.documentElement,read=w.Function('element','return element.animate;'),has=w.Function('element','return \"animate\" in element;');if(read(element)!==undefined||has(element))throw 'same origin absence';");
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());assert_eq!(outcome.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        let nodes=doc.nodes.len();let frames=page.state.blank_frames.len();let commits=page.state.dom_commits;
        for operation in ["read(element);","has(element);"] {
            let outcome=page.console_eval(&mut doc,&mut forms,operation);assert_eq!(outcome.errors,1,"{operation}: {}",page.report());assert_eq!(doc.nodes.len(),nodes);assert_eq!(page.state.blank_frames.len(),frames);assert_eq!(page.state.dom_commits,commits);
        }
    }

    #[test]
    fn history_replace_state_uses_canonical_main_method_and_checks_saved_child_callers() {
        let source = format!("{CREATE}{}", r#"
var historyRead=w.Function('h','return h.state;'),lengthRead=w.Function('h','return h.length;'),methodRead=w.Function('h','return h.replaceState;');
var method=methodRead(history),childMethod=w.history.replaceState;
if(Object.getPrototypeOf(method)!==Function.prototype||Object.getPrototypeOf(method)===w.Function.prototype||method.length!==2||method!==history.replaceState)throw 'History method owner';
var forward=w.Function('f','h','url','return f.call(h,null,"",url);'),coercions=0,url={toString:function(){coercions++;return '/next';}};
document.title='history-owner-ready';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        page.set_history_context(HistoryData::Null, false, 7);
        let outcome = page.console_eval(&mut doc, &mut forms, "if(historyRead(history)!==null||lengthRead(history)!==7)throw 'same-origin state/count';forward(method,history,url);if(coercions!==1)throw 'conversion';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, "childMethod.bind(history)(null,'','/borrowed');");
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert!(page.state.history.active.as_ref().unwrap().borrow().current().unwrap().location.display().ends_with("/borrowed"));
        let pending = page.state.history.active.as_ref().unwrap().borrow().current().unwrap().location.clone();
        for source in ["if(w.history===history||w.history.length!==1||w.history.state!==null)throw 'child history';", "if(w.Function('return history;')()!==w.history)throw 'child History realm';"] {
            let outcome = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(outcome.errors, 0, "{}", page.report());
            assert_eq!(page.state.history.active.as_ref().unwrap().borrow().current().unwrap().location, pending);
        }
        page.set_location(&crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None });
        for source in ["historyRead(history);", "lengthRead(history);", "methodRead(history);", "forward(method,history,url);", "childMethod.call(history,null,'','/denied');"] {
            let outcome = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(outcome.errors, 1, "{}", page.report());
            assert!(page.report().contains("same-origin"), "{}", page.report());
            assert_eq!(page.state.history.active.as_ref().unwrap().borrow().current().unwrap().location, pending);
        }
        let outcome = page.console_eval(&mut doc, &mut forms, "if(coercions!==1||history.state!==null)throw 'denied caller changed state';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn domrect_snapshots_use_element_owner_realm_and_validate_saved_foreign_calls() {
        let source = format!("{CREATE}{}", r#"
var p=document.createElement('div'),read=w.Function('node','return node.getBoundingClientRect();');
var snapshot=read(p),original=DOMRect;
var child=new w.DOMRect(1,2,3,4);if(!(child instanceof w.DOMRect)||child instanceof DOMRect||child.width!==3||Object.getPrototypeOf(child)!==w.DOMRect.prototype)throw 'cross-realm constructor metadata';
if(!(snapshot instanceof DOMRect)||snapshot instanceof w.DOMRect||Object.getPrototypeOf(snapshot)!==DOMRect.prototype||snapshot.width!==0)throw 'snapshot owner realm';
var native=p.getBoundingClientRect,forward=w.Function('method','node','return method.call(node);');
if(!(forward(native,p) instanceof original))throw 'saved method owner realm';
document.title='domrect-owner-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "domrect-owner-ok");
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        for source in ["read(p);", "forward(native,p);"] {
            let outcome = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(outcome.errors, 1, "{}", page.report());
            assert!(page.report().contains("same-origin"), "{}", page.report());
        }
        let outcome = page.console_eval(&mut doc, &mut forms, "if(snapshot.width!==0||!(p.getBoundingClientRect() instanceof original))throw 'restore after denied owner';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn named_map_native_fields_and_saved_forwarders_validate_original_script_owner() {
        let source = format!("{CREATE}{}", r#"
var p=document.createElement('div');p.id='probe';var map=p.attributes,attr=p.getAttributeNode('id');
var read=w.Function('m','return m.length;'),indexRead=w.Function('m','return m[0].value;'),present=w.Function('m','return "0" in m;');
var own=w.Function('m','return Object.getOwnPropertyDescriptor(m,"0").value;');
var converted=0,arg={toString:function(){converted++;return 'id';}},use=w.Function('m','arg','return m.getNamedItem(arg);');
var saved=map.item,bound=saved.bind(map,0),forward=w.Function('f','m','return f.call(m,0);'),boundRead=w.Function('f','return f();');
var applyRead=w.Function('f','m','return Function.prototype.call.apply(f,[m,0]);');
if(read(map)!==1||indexRead(map)!=='probe'||!present(map)||own(map)!==attr||use(map,arg)!==attr||converted!==1||forward(saved,map)!==attr||boundRead(bound)!==attr||applyRead(saved,map)!==attr)throw 'same-origin native Map';
document.title='named-map-owner-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "named-map-owner-ok");
        let before = page.state.attributes.len();
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        for source in ["read(map);", "indexRead(map);", "present(map);", "own(map);", "use(map,arg);", "forward(saved,map);", "boundRead(bound);", "applyRead(saved,map);"] {
            let outcome = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(outcome.errors, 1, "{source}: {}", page.report());
            assert!(page.report().contains("same-origin"), "{source}: {}", page.report());
            assert_eq!(page.state.attributes.len(), before);
        }
        let outcome = page.console_eval(&mut doc, &mut forms, "if(converted!==1||map.length!==1||map[0]!==attr||attr.value!=='probe')throw 'denied read changed state';document.title='named-map-owner-restored';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "named-map-owner-restored");
    }

    #[test]
    fn element_inline_style_property_checks_saved_accessor_and_shadow_owner_realms() {
        let source = format!("{CREATE}{}", r#"
var root=document.documentElement,native=root.style,expected={},reads=0;
var get=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'style').get;
var childGet=w.Object.getOwnPropertyDescriptor(w.HTMLElement.prototype,'style').get;
if(get===childGet||Object.getPrototypeOf(childGet)!==w.Function.prototype||
   childGet.call(root)!==native)throw 'independent accessor and main receiver';
Object.defineProperty(root,'style',{get:function(){reads++;return expected;},configurable:true});
var read=w.Function('node','return node.style;');
if(read(root)!==expected||reads!==1||childGet.call(root)!==native)throw 'shadow and original across realms';
var childRoot=w.document.documentElement,caught=false;
try{get.call(childRoot);}catch(e){caught=e.name==='NotSupportedError';}
if(!caught||reads!==1)throw 'child node cannot alias the main native declaration';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        page.set_location(&crate::navigation::Location {
            url: Some(crate::url::parse("https://other.test/").unwrap().0),
            path: None, fragment: None, root: None,
        });
        for denied in ["read(root);", "childGet.call(root);", "get.call(childRoot);"] {
            let outcome = page.console_eval(&mut doc, &mut forms, denied);
            assert_eq!(outcome.errors, 1, "{denied}: {}", page.report());
        }
        let outcome = page.console_eval(&mut doc, &mut forms,
            "if(reads!==1||!delete root.style||root.style!==native)throw 'denied calls changed the main declaration';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn native_element_expandos_validate_owner_across_child_callee_realms() {
        let source=format!("{CREATE}{}",r#"
var p=document.createElement('div');p.customProbe=11;
var html=w.document.documentElement;if(html.localName!=='html'||html.prefix!==null||html.namespaceURI!==p.namespaceURI||'localName' in w.document)throw 'real child Element naming';
var read=w.Function('node','return node.customProbe;');if(read(p)!==11)throw 'parked owner store';
var define=w.Function('node','Object.defineProperty(node,"fromChildProbe",{value:17,enumerable:true});return Object.keys(node);');
var keys=define(p);if(Object.getPrototypeOf(keys)!==w.Array.prototype||p.fromChildProbe!==17)throw 'result realm/native receiver';
document.title='expando-realm-ok';
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(doc.title,"expando-realm-ok");
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        let outcome=page.console_eval(&mut doc,&mut forms,"read(p);");
        assert_eq!(outcome.errors,1,"{}",page.report());
    }

    #[test]
    fn srcdoc_reflection_cannot_insert_a_fake_document_or_navigate_a_retained_context() {
        for source in [
            "var f=document.createElement('iframe');f.hidden=true;f.srcdoc='';document.body.appendChild(f);",
            "var f=document.createElement('iframe');f.hidden=true;f.srcdoc='<script>parent.changed=1</script>';document.body.appendChild(f);",
        ] {
            let (doc,_,page,outcome)=start(source,&crate::csp::PolicySet::default());
            assert_eq!(outcome.errors,1,"{}",page.report());
            assert!(page.state.blank_frames.is_empty());
            let f=page.state.dom.created.iter().find(|&node|tag(&doc,node)=="iframe").unwrap();
            assert!(!doc.nodes.connected(f));
        }
        for write in [
            "f.srcdoc='changed';",
            "f.parentNode.removeChild(f);f.srcdoc='changed';",
            "f.setAttribute('srcdoc','changed');",
        ] {
            let (mut doc,mut forms,mut page,outcome)=start(CREATE,&crate::csp::PolicySet::default());
            assert_eq!(outcome.errors,0,"{}",page.report());
            let outcome=page.console_eval(&mut doc,&mut forms,write);
            assert_eq!(outcome.errors,0,"{}",page.report());
            assert_eq!(page.state.blank_frames.len(),1);
            assert_eq!(doc.attr(page.state.blank_frames[0].owner,"srcdoc"),Some("changed"));
            assert!(!page.has_host_tasks());
        }
        let (mut doc,mut forms,mut page,outcome)=start("var f=document.createElement('iframe');f.hidden=true;",&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        let outcome=page.console_eval(&mut doc,&mut forms,"var calls=0;f.srcdoc={toString:function(){calls++;document.body.appendChild(f);return 'changed';}};");
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(page.state.blank_frames.len(),1);
        assert_eq!(doc.attr(page.state.blank_frames[0].owner,"srcdoc"),Some("changed"));
        let outcome=page.console_eval(&mut doc,&mut forms,"if(calls!==1||f.contentWindow===null)throw 'callback effects';");
        // Coercion connected the frame once. The stored text did not create a
        // second context.
        assert_eq!(outcome.errors,0,"{}",page.report());
    }

    #[test]
    fn html_element_prototype_keeps_the_original_native_origin() {
        let source=format!("{CREATE}{}",r#"
var element=document.createElement('original-card');
var canonical=Object.getPrototypeOf(element), wrap=Object.create(canonical, { flag: { value: 17 } });
var setFromChild=w.Function('receiver','proto','return Object.setPrototypeOf(receiver,proto);');
var readFromChild=w.Function('receiver','return Object.getPrototypeOf(receiver);');
if(setFromChild(element,wrap)!==element||readFromChild(element)!==wrap||element.flag!==17)
    throw 'same-origin overlay';
"#);
        let (mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::Location {
            url:Some(crate::url::parse("https://other.test/").unwrap().0),
            path:None,fragment:None,root:None,
        });
        for source in ["setFromChild(element,canonical);", "readFromChild(element);"] {
            let result=page.console_eval(&mut doc,&mut forms,source);
            assert_eq!(result.errors,1,"{}",page.report());
            assert!(page.report().contains("same-origin"),"{}",page.report());
        }
        let result=page.console_eval(&mut doc,&mut forms,"if(Object.getPrototypeOf(element)!==wrap||element.flag!==17)throw 'foreign write changed prototype';");
        assert_eq!(result.errors,0,"{}",page.report());
    }

    #[test]
    fn native_instanceof_blank_objects_keep_owner_realm_and_origin_validation() {
        let source=format!("{CREATE}{}",r#"
var childObject=w.Object,childArray=w.Array,foreignDocument=w.document;
if(!(foreignDocument instanceof childObject)||foreignDocument instanceof Object||foreignDocument instanceof childArray||document instanceof childObject)throw 'owner realm';
function Alias(){};Alias.prototype=childObject.prototype;if(!(foreignDocument instanceof Alias))throw 'foreign prototype identity';
var bound=childObject.bind(null);if(!(foreignDocument instanceof bound))throw 'bound target';
var check=w.Function('value','return value instanceof Object;');
if(check(document)!==false||check(foreignDocument)!==true)throw 'parked main/current child roots';
document.title='native-child-instanceof-ok';
"#);
        let (mut doc,mut forms,mut page,outcome)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(doc.title,"native-child-instanceof-ok");
        {
            let bridge=Bridge {doc:&mut doc,forms:&mut forms,state:&mut page.state};
            assert_eq!(bridge.instance_ancestry(window(0)+7).and_then(|a|a.constructor),Some((window(0),"History")));
            // The list of ancestor origins is an object of the child realm.
            assert_eq!(bridge.instance_ancestry(window(0)+8).map(|a|a.window),Some(window(0)));
            for handle in [window(0)+3,window(0)+9,window(1)+1,node_handle(bridge.doc.nodes.len()+99)] {
                assert!(bridge.instance_ancestry(handle).is_none());
            }
        }
        page.set_location(&crate::navigation::Location {url:Some(crate::url::parse("https://other.test/").unwrap().0),path:None,fragment:None,root:None});
        let result=page.console_eval(&mut doc,&mut forms,"foreignDocument instanceof childObject;");
        assert_eq!(result.errors,1,"{}",page.report());
        assert!(page.report().contains("same-origin"));
    }

    #[test]
    fn node_position_blank_documents_have_real_ancestry_and_disconnected_roots() {
        let source = format!("{CREATE}{}", r#"
var d=w.document,html=d.documentElement,head=d.head,body=d.body;
if(d.compareDocumentPosition(html)!==20||html.compareDocumentPosition(d)!==10||head.compareDocumentPosition(body)!==4||body.compareDocumentPosition(head)!==2)throw 'blank physical tree';
if(d.compareDocumentPosition(d)!==0||document.compareDocumentPosition.call(d,body)!==20)throw 'identity/borrowing';
var position=document.compareDocumentPosition(d),reverse=d.compareDocumentPosition(document);
if((position!==35&&position!==37)||(position^reverse)!==6||document.compareDocumentPosition(body)!==position)throw 'separate documents';
var second=document.createElement('iframe');second.hidden=true;document.body.appendChild(second);
var secondBody=second.contentDocument.body,a=body.compareDocumentPosition(secondBody),b=secondBody.compareDocumentPosition(body);
if((a!==35&&a!==37)||(a^b)!==6||body.compareDocumentPosition(secondBody)!==a)throw 'separate child contexts';
var saved=d.compareDocumentPosition;document.title='child-position-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "child-position-ok");
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        for handle in [window(0)+3, window(0)+7, window(MAX_BLANK_FRAMES-1)+6] {
            assert!(bridge.method(handle, "compareDocumentPosition").is_none());
            assert!(bridge.call(handle, "compareDocumentPosition", &[Value::Host(DOCUMENT)]).is_err());
        }
        page.set_location(&crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None });
        let outcome = page.console_eval(&mut doc, &mut forms, "saved.call(d,body);");
        assert_eq!(outcome.errors, 1, "{}", page.report());
    }

    #[test]
    fn active_child_window_keys_use_real_realm_names_flags_order_and_prototypes() {
        let source = format!("{CREATE}{}", r#"
var parentSecret=17;
w.eval("var child_z=1;window.child_a=2;let child_lexical=3;const child_const=4;");
var keys=w.Object.keys(w),all=w.Object.getOwnPropertyNames(w);
if(Object.getPrototypeOf(keys)!==w.Array.prototype||Object.getPrototypeOf(all)!==w.Array.prototype)throw 'result realm';
for(var name of ['window','self','document','location','parent','top','frameElement','closed','length','origin']){if(keys.indexOf(name)<0)throw 'native own names';}
if(keys.indexOf('globalThis')>=0||all.indexOf('globalThis')<0||keys.indexOf('Object')>=0||all.indexOf('Object')<0)throw 'native/intrinsic attributes';
for(var name of ['parentSecret','child_lexical','child_const','setTimeout']){if(all.indexOf(name)>=0)throw 'unavailable/lexical/foreign names';}
if(keys.indexOf('child_z')<0||keys.indexOf('child_a')<keys.indexOf('child_z')||all.indexOf('URL')>all.indexOf('child_z'))throw 'creation order';
var inherited=w.Function("Object.prototype.child_inherited=1;Object.defineProperty(this,'child_hidden',{value:2,enumerable:false});Object.prototype.child_hidden=3;var names=[];for(var name in this){if(name.indexOf('child_')===0)names.push(name);}delete Object.prototype.child_inherited;delete Object.prototype.child_hidden;return names;")();
if(inherited.join(',')!=='child_z,child_a,child_inherited')throw 'inherited names/shadowing';
w.eval('delete window.URL;');if(w.Object.getOwnPropertyNames(w).indexOf('URL')>=0)throw 'deleted intrinsic resurrected';
if(parentSecret!==17||typeof child_z!=='undefined')throw 'realm leakage';document.title='child-window-keys-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "child-window-keys-ok");
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        assert!(bridge.window_properties(window(0)+1).is_err());
        bridge.state.host_work = 0;
        assert!(bridge.window_properties(window(0)).is_err());
        page.set_location(&crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None });
        let outcome = page.console_eval(&mut doc, &mut forms, "w.Object.keys(w);");
        assert_eq!(outcome.errors, 1, "{}", page.report());
    }

    #[test]
    fn saved_child_window_key_builtins_validate_origin_before_deferred_allocation() {
        let source = format!("{CREATE}var savedKeys=w.Object.keys,savedHasOwn=w.Object.hasOwn;");
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let before = page.runtime.window_allocation_state_for_test();
        page.set_location(&crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None });
        for source in ["savedKeys(w);", "savedHasOwn(w,'Uint8Array');"] {
            let outcome = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(outcome.errors, 1, "{}", page.report());
            assert_eq!(page.runtime.window_allocation_state_for_test(), before);
        }
    }

    #[test]
    fn tab_index_child_getter_keeps_actual_node_and_origin_validation() {
        let source = format!("{CREATE}for(var n of [w.document.documentElement,w.document.head,w.document.body]){{if(!('tabIndex' in n)||n.tabIndex!==-1)throw 'child tabIndex';}}var saved=w.document.body;");
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        for handle in [window(0)+3, window(0)+7, window(MAX_BLANK_FRAMES-1)+6] {
            assert!(bridge.get(handle, "tabIndex").is_err());
        }
        let location = crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None };
        page.set_location(&location);
        let outcome = page.console_eval(&mut doc, &mut forms, "saved.tabIndex;");
        assert_eq!(outcome.errors, 1, "{}", page.report());
    }

    #[test]
    fn default_namespace_blank_nodes_borrow_and_keep_origin_and_handle_boundaries() {
        let source = format!("{CREATE}{}", r#"
var saved=w.document,method=saved.isDefaultNamespace,uri='http://www.w3.org/1999/xhtml';
for(var n of [saved,saved.documentElement,saved.head,saved.body]){
if(!('isDefaultNamespace' in n)||!n.isDefaultNamespace(uri)||n.isDefaultNamespace(null)||!document.isDefaultNamespace.call(n,uri))throw 'child namespace';}
if(!method.call(document,uri)||!method.call(document.createTextNode('x'),null))throw 'borrowed child method';
var bad=false,calls=0;try{method.call(w,{toString:function(){calls++;return uri;}});}catch(e){bad=e.name==='TypeError';}
if(!bad||calls!==0)throw 'Window brand';document.title='child-namespace-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "child-namespace-ok");
        {
            let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
            for handle in [window(0), window(0)+3, window(0)+7, window(MAX_BLANK_FRAMES-1)+1] {
                assert!(bridge.method(handle, "isDefaultNamespace").is_none());
                assert!(bridge.call(handle, "isDefaultNamespace", &[Value::Null]).is_err());
            }
        }
        let location = crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None };
        page.set_location(&location);
        for source in ["saved.isDefaultNamespace(null);", "'isDefaultNamespace' in saved;", "method.call(saved,null);"] {
            let result = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(result.errors, 1, "{source}: {}", page.report());
        }
    }

    #[test]
    fn real_blank_frame_identity_topology_inheritance_and_foreign_calls() {
        let source = format!("{CREATE}{}", r#"
var d=f.contentDocument;
if(w===window||d===document||w.document!==d||d.defaultView!==w||w.window!==w||w.self!==w||w.globalThis!==w)throw 'context identity';
if(w.parent!==window||w.top!==window||w.frameElement!==f||w.closed||w.length!==0)throw 'context links';
if(d.URL!=='about:blank'||d.documentURI!=='about:blank'||w.location.href!=='about:blank'||d.baseURI!=='https://example.test/assets/'||w.origin!=='https://example.test')throw 'inherited metadata';
if(d.nodeType!==9||d.nodeName!=='#document'||d.parentNode!==null||d.ownerDocument!==null)throw 'document root';
if(d.documentElement.tagName!=='HTML'||d.documentElement.parentNode!==d||d.documentElement.firstChild!==d.head||d.documentElement.lastChild!==d.body||d.head.nextSibling!==d.body||d.body.previousSibling!==d.head||d.body.ownerDocument!==d||d.body.firstChild!==null||d.body.textContent!=='')throw 'actual child tree';
if(w.Array===Array||w.Array.prototype===Array.prototype||Object.getPrototypeOf(w.Array(1))!==w.Array.prototype||Object.getPrototypeOf(w?.Array(1))!==w.Array.prototype)throw 'child intrinsics';
if(w.Function('return this;')()!==w||w.Function('return parent.Array;')()!==Array)throw 'child function globals';
Array.prototype.parentMutation=7;if(w.Array.prototype.parentMutation!==undefined)throw 'prototype alias';
w.eval('var childOnly=23;');if(w.childOnly!==23||typeof childOnly!=='undefined')throw 'global alias';
if(w.Function('return Symbol.iterator;')()!==Symbol.iterator)throw 'shared symbol';
document.title='blank-frame-ok';
"#);
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "blank-frame-ok");
        assert_eq!(page.state.blank_frames.len(), 1);
        assert_eq!(page.state.blank_frame_nodes, 4);
        assert_eq!(page.state.blank_frames[0].document.nodes.len(), 4);
        assert!(page.state.dynamic.pending.is_empty());
        assert!(!page.state.images.has_changes());
    }

    #[test]
    fn node_constants_on_real_child_nodes_keep_readonly_and_origin_checks() {
        let source = format!("{CREATE}{}", r#"
var nodes=[w.document,w.document.documentElement,w.document.head,w.document.body],effects=0;
for(var node of nodes){if(!('DOCUMENT_TYPE_NODE' in node)||node.DOCUMENT_TYPE_NODE!==10||node.DOCUMENT_POSITION_FOLLOWING!==4)throw 'child constants';
node.DOCUMENT_TYPE_NODE=(effects++,0);if(node.DOCUMENT_TYPE_NODE!==10)throw 'readonly';
var caught=false;try{(function(){'use strict';node.DOCUMENT_TYPE_NODE=0;})();}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'strict readonly';}
if(effects!==4||w.document.nodeType!==w.document.DOCUMENT_NODE||w.document.body.nodeType!==w.document.body.ELEMENT_NODE)throw 'child type';
var saved=w.document;document.title='child-node-constants-ok';
"#);
        let (mut doc, mut forms, mut page, outcome) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "child-node-constants-ok");
        let location = crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0), path: None, fragment: None, root: None };
        page.set_location(&location);
        for operation in ["saved.DOCUMENT_TYPE_NODE;", "'DOCUMENT_TYPE_NODE' in saved;", "saved.DOCUMENT_TYPE_NODE=0;"] {
            let outcome = page.console_eval(&mut doc, &mut forms, operation);
            assert_eq!(outcome.errors, 1, "{operation}: {}", page.report());
        }
    }

    #[test]
    fn node_constants_reject_missing_child_and_reserved_frame_offsets() {
        let (mut doc, mut forms, mut page, outcome) = start(CREATE, &crate::csp::PolicySet::default());
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        for handle in [window(0) + 3, window(0) + 7, window(MAX_BLANK_FRAMES - 1) + 1] {
            assert!(bridge.get(handle, "DOCUMENT_TYPE_NODE").is_err());
            assert!(bridge.has(handle, "DOCUMENT_TYPE_NODE").is_err());
            assert!(!bridge.readonly_property(handle, "DOCUMENT_TYPE_NODE"));
            assert!(bridge.set(handle, "DOCUMENT_TYPE_NODE", Value::Number(0.0)).is_err());
        }
    }

    #[test]
    fn blank_frame_csp_is_an_independent_inherited_snapshot() {
        let mut policy = crate::csp::PolicySet::default();
        policy.add_header("script-src 'unsafe-inline'");
        let source = format!("{CREATE}var blocked=0;try{{w.Function('return 1;');}}catch(e){{if(Object.getPrototypeOf(e)===w.EvalError.prototype)blocked++;}}try{{w.eval('1;');}}catch(e){{if(Object.getPrototypeOf(e)===w.EvalError.prototype)blocked++;}}if(blocked!==2)throw 'inherited CSP';");
        let (mut doc, mut forms, mut page, result) = start(&source, &policy);
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(page.state.blank_frames[0].policy, policy);
        page.state.dynamic.policy = crate::csp::PolicySet::default();
        page.state.eval_allowed = true;
        let result = page.console_eval(&mut doc, &mut forms, "try{w.Function('return 1;');throw 'missing denial';}catch(e){if(Object.getPrototypeOf(e)!==w.EvalError.prototype)throw e;}");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn blank_frame_removal_and_reinsertion_keep_old_identity_without_aliasing() {
        let source = format!("{CREATE}{}", r#"
var old=w,oldDoc=f.contentDocument,oldArray=w.Array;
document.body.removeChild(f);
if(f.contentWindow!==null||f.contentDocument!==null||!old.closed||old.frameElement!==null)throw 'removal';
document.body.appendChild(f);
var fresh=f.contentWindow;
if(fresh===old||f.contentDocument===oldDoc||fresh.Array===oldArray||fresh.closed||!old.closed)throw 'reinsert identity';
if(old.Function('return Array;')()!==oldArray||fresh.Function('return Array;')()!==fresh.Array)throw 'retained realm';
document.title='lifecycle-ok';
"#);
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "lifecycle-ok");
        assert_eq!(page.state.blank_frames.len(), 2);
        assert!(!page.state.blank_frames[0].connected && page.state.blank_frames[1].connected);
    }

    #[test]
    fn first_use_foreign_window_observations_reject_without_parent_effects() {
        for operation in ["w[Symbol('x')]", "Symbol('x') in w", "delete w[Symbol('x')]",
            "Object.getOwnPropertySymbols(w)", "Object.getOwnPropertyDescriptor(w,Symbol('x'))",
            "Object.getOwnPropertyDescriptor(w,'Array')", "Object.defineProperty(w,'x',{value:1})",
            "Object.defineProperties(w,{})", "Object.keys(w)", "Object.hasOwn(w,'Array')",
            "Object.prototype.hasOwnProperty.call(w,Symbol('x'))", "Object.prototype.propertyIsEnumerable.call(w,'Array')",
            "w.parentOnly=7", "delete w.Array", "'Array' in w", "w.location.href='https://other.test/'",
            "f.contentDocument.body.textContent='changed'"] {
            let (mut doc, mut forms, mut page, result) = start(&format!("var parentOnly=3;{CREATE}"), &crate::csp::PolicySet::default());
            assert_eq!(result.errors, 0, "{}", page.report());
            let result = page.console_eval(&mut doc, &mut forms, operation);
            assert_eq!(result.errors, 1, "unexpected success for {operation}: {}", page.report());
            let result = page.console_eval(&mut doc, &mut forms, "if(parentOnly!==3||f.parentNode!==document.body||f.contentDocument.body.firstChild!==null)throw 'partial effect';");
            assert_eq!(result.errors, 0, "{operation}: {}", page.report());
        }
    }

    #[test]
    fn blank_window_member_resolution_and_optional_calls_keep_order() {
        let source = format!("{CREATE}{}", r#"
var effects=0;
if(w.missing?.(++effects)!==undefined||effects!==0)throw 'optional skip';
try{w?.missing(++effects);}catch(e){if(Object.getPrototypeOf(e)!==TypeError.prototype)throw e;}
if(effects!==1)throw 'argument before callability';
document.title='call-order-ok';
"#);
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "call-order-ok");
        let (mut doc, mut forms, mut page, result) = start(CREATE, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms, "var effects=0;w.fetch(++effects);");
        assert_eq!(result.errors, 1, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms, "if(effects!==0)throw 'lookup must precede arguments';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn blank_frame_creation_quota_failure_is_atomic_and_contexts_are_bounded() {
        let (mut doc, mut forms, mut page, result) = start("var f=document.createElement('iframe');f.hidden=true;", &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        page.state.retained_limit = page.state.retained;
        let result = page.console_eval(&mut doc, &mut forms, "document.body.appendChild(f);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.state.blank_frames.is_empty());
        assert_eq!(page.state.blank_frame_nodes, 0);
        let result = page.console_eval(&mut doc, &mut forms, "if(f.parentNode!==null||f.contentWindow!==null)throw 'partial insertion';");
        assert_eq!(result.errors, 0, "{}", page.report());

        let source = "var count=0;for(var i=0;i<9;i++){var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);count++;document.body.removeChild(f);}";
        let (mut doc, mut forms, mut page, result) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.report().contains("8 retained contexts"));
        assert_eq!(page.state.blank_frames.len(), MAX_BLANK_FRAMES);
        assert_eq!(page.state.blank_frame_nodes, 32);
        let result = page.console_eval(&mut doc, &mut forms, "if(count!==8||f.parentNode!==null||f.contentWindow!==null)throw 'bounded atomic insertion';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn visible_frames_reject_before_connection() {
        let source = "var f=document.createElement('iframe');document.body.appendChild(f);";
        let (mut doc, mut forms, mut page, result) = start(source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.state.blank_frames.is_empty());
        let result = page.console_eval(&mut doc, &mut forms, "if(f.parentNode!==null||f.contentWindow!==null)throw 'partial insertion';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn namespace_collection_in_child_realm_reads_actual_descendants_and_retains_owner_guards() {
        let source = format!("{CREATE}{}", r#"
var html='http://www.w3.org/1999/xhtml',childDoc=f.contentDocument,all=childDoc.getElementsByTagNameNS(html,'*');
var childRoot=childDoc.documentElement,scoped=childRoot.getElementsByTagNameNS('*','body');
if(Object.getPrototypeOf(all)!==w.HTMLCollection.prototype||all.length!==3||all[0]!==childRoot||
   all.item(1)!==childDoc.head||all.item(2)!==childDoc.body||scoped.length!==1||scoped[0]!==childDoc.body)throw 'real child collection';
if(childDoc.getElementsByTagName('BODY')[0]!==childDoc.body||childRoot.getElementsByClassName('absent').length)throw 'child collection family';
var keyReads=0, keyArg={toString:function(){keyReads++;return html;}};
var mainQuery=Document.prototype.getElementsByTagNameNS;
var borrowed=w.Function('method','target','key','return method.call(target,key,"body");');
if(borrowed(mainQuery,document,keyArg)[0]!==document.body||keyReads!==1)throw 'same-origin borrowed collection';
"#);
        let (mut doc, mut forms, mut page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        let other = crate::navigation::address("https://other.test/", &crate::navigation::Location::home()).unwrap();
        page.set_location(&other);
        let count = page.state.dom.collections.len();
        for read in ["all.length;", "borrowed(mainQuery,document,keyArg);"] {
            let result = page.console_eval(&mut doc, &mut forms, read);
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(page.report().contains("same-origin"), "{}", page.report());
            assert_eq!(page.state.dom.collections.len(), count);
        }
        assert_eq!(page.console_eval(&mut doc, &mut forms, "if(keyReads!==1)throw 'denied conversion';").errors, 0);
        let original = crate::navigation::address("https://example.test/parent/page", &crate::navigation::Location::home()).unwrap();
        page.set_location(&original);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);").errors, 0);
        for read in ["all.length;", "scoped.item(0);", "mainQuery.call(childDoc,html,'body');"] {
            let result = page.console_eval(&mut doc, &mut forms, read);
            assert_eq!(result.errors, 1, "{read}: {}", page.report());
            assert_eq!(page.state.dom.collections.len(), count);
        }
        let result = page.console_eval(&mut doc, &mut forms, "document.body.appendChild(f);var fresh=f.contentDocument;if(fresh===childDoc||fresh.getElementsByTagNameNS(html,'body')[0]!==fresh.body)throw 'fresh child owner';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }


    #[test]
    fn top_level_window_relationships_global_identity_descriptors_and_replacement() {
        let source = format!("{CREATE}{}", r#"
var parent;if(self!==window||self.parent!==window||window.top!==window||opener!==null||frameElement!==null)throw 'top-level relationships';
var pd=Object.getOwnPropertyDescriptor(window,'parent'), td=Object.getOwnPropertyDescriptor(window,'top');
var od=Object.getOwnPropertyDescriptor(window,'opener'), fd=Object.getOwnPropertyDescriptor(window,'frameElement');
if(!pd.enumerable||!pd.configurable||pd.set.length!==1||pd.get.length!==0||td.configurable||td.set!==undefined||!td.enumerable||!fd.configurable||fd.set!==undefined)throw 'Window descriptors';
if(pd.get.call(w)!==window||td.get.call(w)!==window||fd.get.call(w)!==f||od.get.call(w)!==null)throw 'child receiver topology';
var bad=false;try{pd.get.call(document);}catch(e){bad=e instanceof TypeError;}if(!bad)throw 'Window brand';
var marker={};parent=marker;if(window.parent!==marker||pd.get.call(window)!==window||!Object.getOwnPropertyDescriptor(window,'parent').writable)throw 'replaceable parent';
if(delete window.top||window.top!==window)throw 'unforgeable top';
opener=null;if(Object.getOwnPropertyDescriptor(window,'opener').get!==od.get)throw 'null disown';
window.opener=marker;if(opener!==marker||od.get.call(window)!==null)throw 'opener replacement';
delete window.parent;if('parent' in window)throw 'deleted replacement';
Object.defineProperty(window,'parent',pd);if(parent!==window)throw 'restored parent';
"#);
        let (_, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn the_origin_of_a_window_is_a_replaceable_text() {
        let source = format!("{CREATE}{}", r#"
if(origin!=='https://example.test'||window.origin!==origin||w.origin!==origin)throw 'origins '+[window.origin,w.origin];
var d=Object.getOwnPropertyDescriptor(window,'origin');
if(!d.enumerable||!d.configurable||d.get.length!==0||d.set.length!==1)throw 'descriptor';
if(d.get.call(w)!==origin||d.get.call(window)!==origin)throw 'receivers';
var refused=false;try{d.get.call(document);}catch(e){refused=e instanceof TypeError;}if(!refused)throw 'brand';
origin='mine';
if(window.origin!=='mine'||!Object.getOwnPropertyDescriptor(window,'origin').writable||d.get.call(window)!=='https://example.test')
    throw 'replacement';
"#);
        let (_, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn top_level_window_relationships_saved_child_caller_respects_origin() {
        let source = format!("{CREATE}{}", r#"
var d=Object.getOwnPropertyDescriptor(window,'parent');
var read=w.Function('get','target','return get.call(target);');
if(read(d.get,window)!==window)throw 'same origin caller';
"#);
        let (mut doc, mut forms, mut page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        page.set_location(&crate::navigation::address("https://other.test/", &crate::navigation::Location::home()).unwrap());
        let result = page.console_eval(&mut doc, &mut forms, "read(d.get,window);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.report().contains("same-origin"), "{}", page.report());
    }



    #[test]
    fn adjacent_insertion_saved_caller_and_initial_child_refuse_before_conversion() {
        let source=format!("{CREATE}{}",r#"
var root=document.createElement('div'),whereReads=0,textReads=0;
var where={toString:function(){whereReads++;return 'beforeend';}}, text={toString:function(){textReads++;return 'safe';}};
var put=w.Function('root','where','value','return Element.prototype.insertAdjacentText.call(root,where,value);');
put(root,where,text);if(root.firstChild.data!=='safe')throw 'same origin insertion';
var body=w.document.body;
"#);
        let (mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"Element.prototype.insertAdjacentText.call(body,where,text);").errors,1);
        page.set_location(&crate::navigation::address("https://other.test/",&crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"put(root,where,text);").errors,1);
        assert!(page.report().contains("same-origin"),"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(whereReads!==1||textReads!==1||root.childNodes.length!==1)throw 'denied conversion or tree edit';").errors,0);
    }

    #[test]
    fn native_node_value_child_document_noop_and_saved_origin_before_conversion() {
        let source = format!("{CREATE}{}", r#"
var d=Object.getOwnPropertyDescriptor(Node.prototype,'nodeValue'),cd=f.contentDocument,reads=0;
var input={toString:function(){reads++;return 'noop';}}, put=w.Function('set','target','value','set.call(target,value);');
if(d.get.call(cd)!==null||cd.documentElement.nodeValue!==null)throw 'initial child roots';
var childPredicate=w.Node.prototype.hasChildNodes;if(!childPredicate.call(cd)||!cd.documentElement.hasChildNodes()||cd.body.hasChildNodes())throw 'actual child predicate';
put(d.set,document,input);d.set.call(cd.body,input);
var list=cd.childNodes,root=cd.documentElement;
if(reads!==2||cd.body.childNodes.length||list!==cd.childNodes||Object.getPrototypeOf(list)!==w.NodeList.prototype||list.length!==1||list.item(0)!==root||root.childNodes[0]!==cd.head||root.childNodes[1]!==cd.body)throw 'native child noop and current child nodes';
"#);
        let (mut doc, mut forms, mut page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        page.set_location(&crate::navigation::address("https://other.test/", &crate::navigation::Location::home()).unwrap());
        for denied in ["d.get.call(cd);", "put(d.set,document,input);", "d.set.call(cd,input);", "list.length;", "childPredicate.call(document);", "Node.prototype.hasChildNodes.call(cd);"] {
            let result = page.console_eval(&mut doc, &mut forms, denied);
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(page.report().contains("same-origin"), "{}", page.report());
        }
        assert_eq!(page.console_eval(&mut doc, &mut forms, "if(reads!==2)throw 'late denial';").errors, 0);
        page.set_location(&crate::navigation::address("https://example.test/parent/page", &crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);").errors, 0);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "d.get.call(cd);").errors, 1);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "d.set.call(cd,input);").errors, 1);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "list.item(0);").errors, 1);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "if(reads!==2)throw 'detached conversion';").errors, 0);
    }


    #[test]
    fn native_node_value_child_list_storage_refusal_has_no_partial_identity() {
        let source = format!("{CREATE}var cd=f.contentDocument;");
        let (mut doc, mut forms, mut page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        let before = (page.state.node_lists.len(), page.state.dom.inert_child_lists.len(), page.state.retained);
        let limit = page.state.retained_limit;
        page.state.retained_limit = page.state.retained;
        let result = page.console_eval(&mut doc, &mut forms, "cd.childNodes;");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert_eq!((page.state.node_lists.len(), page.state.dom.inert_child_lists.len(), page.state.retained), before);
        page.state.retained_limit = limit;
        let result = page.console_eval(&mut doc, &mut forms, "var children=cd.childNodes;if(children!==cd.childNodes||children[0]!==cd.documentElement)throw 'child list recovery';");
        assert_eq!(result.errors, 0, "{}", page.report());
    }


    #[test]
    fn document_factory_validation_borrowed_method_uses_captured_exception_realm() {
        let source=format!("{CREATE}{}",r#"
var method=w.DOMImplementation.prototype.createDocumentType, ChildDOM=w.DOMException,rootDOM=DOMException, matched=false;
try{method.call(document.implementation,'bad>','','');}catch(e){
 matched=Object.getPrototypeOf(e)===ChildDOM.prototype&&e instanceof ChildDOM&&!(e instanceof rootDOM)&&e.code===ChildDOM.INVALID_CHARACTER_ERR;
}
if(!matched)throw 'exception realm for borrowed doctype factory';
var uses=0,name={toString:function(){uses++;return 'safe';}};
var fromChild=w.Function('method','impl','name','return method.call(impl,name,"","");');
if(fromChild(method,document.implementation,name).name!=='safe'||uses!==1)throw 'same origin recovery';
"#);
        let (mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::address("https://other.test/",&crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"fromChild(method,document.implementation,name);").errors,1);
        assert!(page.report().contains("same-origin"),"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(uses!==1)throw 'denied conversion';").errors,0);
    }


    #[test]
    fn html_head_title_element_child_realm_ownership_and_before_conversion_access() {
        let source=format!("{CREATE}{}",r#"
if(Object.getPrototypeOf(w.document.head)!==w.HTMLHeadElement.prototype||w.document.head instanceof HTMLHeadElement)throw 'genuine child head';
var native=document.createElement('title'),set=Object.getOwnPropertyDescriptor(w.HTMLTitleElement.prototype,'text').set, effects=0;
var assign=w.Function('set','target','value','return set.call(target,value);'), value={toString:function(){effects++;return 'actual';}};
assign(set,native,value);if(native.text!=='actual'||effects!==1)throw 'same origin title';
"#);
        let (mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::address("https://other.test/",&crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"assign(set,native,value);").errors,1);
        assert!(page.report().contains("same-origin"),"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(effects!==1||native.text!=='actual')throw 'denied conversion';").errors,0);
    }


    #[test]
    fn document_location_and_inert_anchor_child_location_identity_origin_and_teardown() {
        let source=format!("{CREATE}{}",r#"
var cd=w.document,childLocation=cd.location,sd=Object.getOwnPropertyDescriptor(cd,'location'),md=Object.getOwnPropertyDescriptor(document,'location');
if(childLocation!==w.location||childLocation===window.location||sd.get===md.get||sd.configurable||sd.get.call(cd)!==w.location||md.get.call(cd)!==w.location)throw 'actual child Location';
var owner=document.implementation.createHTMLDocument('inert'),anchor=owner.createElement('a'),reads=0;
var set=w.Function('node','value','return Object.getOwnPropertyDescriptor(HTMLAnchorElement.prototype,"href").set.call(node,value);');
var value={toString:function(){reads++;return 'https://example.test/ok';}};
set(anchor,value);if(reads!==1||anchor.href!=='https://example.test/ok')throw 'same origin anchor';
"#);
        let(mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        page.set_location(&crate::navigation::address("https://other.test/", &crate::navigation::Location::home()).unwrap());
        for denied in ["md.get.call(cd);","set(anchor,value);","Object.getOwnPropertyDescriptor(cd,'location');"] {
            assert_eq!(page.console_eval(&mut doc,&mut forms,denied).errors,1,"{denied}: {}",page.report());
        }
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(reads!==1)throw 'denied conversion';").errors,0);
        page.set_location(&crate::navigation::address("https://example.test/parent/page", &crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"document.body.removeChild(f);").errors,0);
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(md.get.call(cd)!==null||sd.get.call(cd)!==null||cd.location!==null)throw 'retired location';").errors,0,"{}",page.report());
    }


    #[test]
    fn native_child_remove_captured_caller_keeps_origin_and_immutable_child_boundaries() {
        let source=format!("{CREATE}{}",r#"
var remove=w.Element.prototype.remove, invoke=w.Function('remove','node','return remove.call(node);');
var a=document.createElement('i');document.body.appendChild(a);
invoke(remove,a);if(a.parentNode!==null)throw 'same origin removal';document.body.appendChild(a);
"#);
        let(mut doc,mut forms,mut page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"remove.call(w.document.body);").errors,1);
        page.set_location(&crate::navigation::address("https://other.test/",&crate::navigation::Location::home()).unwrap());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"invoke(remove,a);").errors,1);
        assert!(page.report().contains("same-origin"),"{}",page.report());
        assert_eq!(page.console_eval(&mut doc,&mut forms,"if(a.parentNode!==document.body)throw 'denied removal';").errors,0);
    }

    #[test]
    fn frame_collection_and_nodelist_handles_are_disjoint() {
        let source = format!("var tags=document.getElementsByTagName('p'),list=document.querySelectorAll('p');{CREATE}{}", r#"
if(tags.length!==1||list.length!==1||tags[0]!==list[0]||tags[0].tagName!=='P')throw 'collection collision';
if(w===tags||w===list||w.document===tags||f.contentDocument.body.tagName!=='BODY')throw 'frame collision';
document.title='disjoint-ok';
"#);
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "disjoint-ok");
    }

    #[test]
    fn shared_child_node_reservation_blocks_image_and_text_growth() {
        for operation in ["new Image();", "target.textContent='new text';"] {
            let (mut doc, mut forms, mut page, result) = start(&format!("{CREATE}var target=document.createElement('span');document.body.appendChild(target);"), &crate::csp::PolicySet::default());
            assert_eq!(result.errors, 0, "{}", page.report());
            let nodes = doc.nodes.len();
            let frames = page.state.blank_frame_nodes;
            page.state.node_limit = nodes + frames;
            let result = page.console_eval(&mut doc, &mut forms, operation);
            assert_eq!(result.errors, 1, "{operation}: {}", page.report());
            assert!(page.report().contains("appended-node limit"), "{}", page.report());
            assert_eq!(doc.nodes.len(), nodes);
            assert_eq!(page.state.blank_frame_nodes, frames);
            assert_eq!(page.state.blank_frames.len(), 1);
        }
    }

    #[test]
    fn trusted_location_change_does_not_expose_retained_child_documents() {
        let (mut doc, mut forms, mut page, result) = start(&format!("{CREATE}var saved=f.contentDocument;"), &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        let location = crate::navigation::Location { url: Some(crate::url::parse("https://other.test/").unwrap().0),
            path: None, fragment: None, root: None };
        page.set_location(&location);
        let result = page.console_eval(&mut doc, &mut forms, "if(f.contentDocument!==null)throw 'foreign document';");
        assert_eq!(result.errors, 0, "{}", page.report());
        for operation in ["saved.body", "w.Array", "w.location.href"] {
            let result = page.console_eval(&mut doc, &mut forms, operation);
            assert_eq!(result.errors, 1, "{operation}: {}", page.report());
        }
    }

    #[test]
    fn deferred_families_keep_canonical_methods_and_global_mutation_semantics() {
        let source = format!("{CREATE}{}", r#"
var check=w.Function("var canonical=Array.prototype.toString;Object.defineProperty(Array.prototype,'toString',{get:function(){throw 'late getter';},configurable:true});if(Uint8Array.prototype.toString!==canonical)throw 'canonical method';if((0).constructor.EPSILON!==2.220446049250313e-16||(0).constructor.isInteger(2)!==true)throw 'eager Number aliases';if(Object.getOwnPropertyDescriptor(this,'URL').value!==URL)throw 'lazy descriptor';delete this.URL;if(typeof URL!=='undefined')throw 'deleted intrinsic resurrected';var TextEncoder=17;if(TextEncoder!==17)throw 'global override';return new Uint8Array([3])[0];");
if(check()!==3)throw 'deferred families';
document.title='deferred-ok';
"#);
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "deferred-ok");
    }

    #[test]
    fn first_deferred_access_in_nested_foreign_calls_is_bounded_on_one_mib() {
        std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
            use crate::javascript::limits::{Capacities, Limits, CAPACITY_REGRESSION};
            // The interfaces of three realms alone hold about a thousand functions.
            let limits = Limits { capacity: Capacities { functions: 1536, ..CAPACITY_REGRESSION.capacity }, ..CAPACITY_REGRESSION };
            let source = format!("{CREATE}var child=w.Function('n','parent','if(n>0)return parent(n-1);return new Uint8Array([42])[0];');function parent(n){{return child(n,parent);}}if(parent(3)!==42)throw 'nested deferred allocation';");
            let (mut doc, mut forms, mut page, result) = start_with_page(&source, &crate::csp::PolicySet::default(), Page::with_limits(limits));
            assert_eq!(result.errors, 0, "{}", page.report());
            // Unused methods stay deferred, so a second child with its real
            // URL fits below the finite function count of this fixture.
            let result = page.console_eval(&mut doc, &mut forms, "document.body.removeChild(f);document.body.appendChild(f);var other=f.contentWindow;other.Function('return new URL(\"https://example.test/\");')();");
            assert_eq!(result.errors, 0, "{}", page.report());
            let result = page.console_eval(&mut doc, &mut forms, "if(other.Function('return new URL(\"https://example.test/\").href;')()!=='https://example.test/')throw 'second child URL';");
            assert_eq!(result.errors, 0, "{}", page.report());
            // An intentional fresh-identity workload still exhausts the same
            // aggregate function count of the fixture.
            let result = page.console_eval(&mut doc, &mut forms, "for(var i=0;i<1100;i++){(function(){return 1;})();}");
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(page.report().contains("limit"), "{}", page.report());
            let result = page.console_eval(&mut doc, &mut forms, "if(6*7!==42||parent(1)!==42)throw 'caller recovery';");
            assert_eq!(result.errors, 0, "{}", page.report());
        }).unwrap().join().unwrap();
    }

    #[test]
    fn deferred_replace_child_preserves_descriptor_identity_and_owner() {
        let source=format!("{CREATE}{}",r#"
var d=Object.getOwnPropertyDescriptor(Node.prototype,'replaceChild'),m=d.value;
if(typeof m!=='function'||m.name!=='replaceChild'||m.length!==2||!d.writable||!d.enumerable||!d.configurable||m!==Node.prototype.replaceChild)throw 'replace metadata';
if(w.Node.prototype.replaceChild===m||w.Node.prototype.replaceChild!==w.Node.prototype.replaceChild)throw 'replace realm identity';
var parent=document.createElement('div'),old=document.createElement('i'),next=document.createElement('b');parent.appendChild(old);
if(m.call(parent,next,old)!==old||parent.firstChild!==next||old.parentNode!==null)throw 'replace native operation';
var caught=false;try{m.call({},next,next);}catch(e){caught=true;}if(!caught)throw 'replace receiver brand';
document.title='replace-deferred-ok';
"#);
        let (doc,_,page,result)=start(&source,&crate::csp::PolicySet::default());
        assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.title,"replace-deferred-ok");
    }

    #[test]
    fn deferred_constructor_global_function_overrides_preserve_sibling_intrinsics() {
        for (name, sibling) in [("URL", "URLSearchParams"), ("Uint8Array", "DataView"), ("TextEncoder", "TextDecoder")] {
            let source = format!("{CREATE}var original={name};w.eval('function {name}(){{return 17;}}');if(w.{name}()!==17||typeof w.{sibling}!=='function'||{name}!==original)throw 'global function override';document.title='override-ok';");
            let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
            assert_eq!(result.errors, 0, "{name}: {}", page.report());
            assert_eq!(doc.title, "override-ok");
        }
    }

    #[test]
    fn inherited_sandbox_and_policy_limit_reject_before_frame_publication() {
        for header in ["sandbox allow-scripts allow-same-origin", &"x".repeat(65 * 1024)] {
            let mut policy = crate::csp::PolicySet::default();
            policy.add_header(header);
            let (mut doc, mut forms, mut page, result) = start(CREATE, &policy);
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(page.state.blank_frames.is_empty());
            let result = page.runtime.execute("if(f.parentNode!==null||f.contentWindow!==null)throw 'partial policy insertion';", &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state });
            assert!(result.is_ok(), "{result:?}");
        }
    }

    #[test]
    fn a_document_without_its_browsing_context_has_no_window_and_no_location() {
        let source = format!("{CREATE}var oldDoc=f.contentDocument;if(oldDoc.defaultView!==f.contentWindow||oldDoc.location.href!=='about:blank')throw 'connected';document.body.removeChild(f);if(oldDoc.defaultView!==null||oldDoc.location!==null)throw 'disconnected';var refused='';try{{oldDoc.location='/other';}}catch(error){{refused=error.name;}}if(refused!=='TypeError')throw 'assignment '+refused;document.title='retired';");
        let (doc, _, page, result) = start(&source, &crate::csp::PolicySet::default());
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "retired");
    }
}

#[cfg(test)]
#[path="script_owned_name_frame_tests.rs"]
mod owned_name_frame_tests;

#[cfg(test)]
#[path="script_child_attribute_list_presence_tests.rs"]
mod child_attribute_list_presence_tests;

#[cfg(test)]
#[path="script_child_attribute_names_tests.rs"]
mod child_attribute_names_tests;

#[cfg(test)]
#[path="script_child_namespace_read_tests.rs"]
mod child_namespace_read_tests;

#[cfg(test)]
#[path="script_child_qualified_read_tests.rs"]
mod child_qualified_read_tests;

#[cfg(test)]
#[path = "script_iframe_src_tests.rs"]
mod iframe_src_tests;
