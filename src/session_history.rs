//! Native same-document session entries. No interpreter identities or IO.
//! All data and replacement vector backing are admitted before publication.
use crate::{http::Request, navigation::Location};
use std::mem::size_of;
use std::{cell::RefCell, rc::Rc};
#[derive(Clone)]
pub(crate) struct Shared(Rc<Authority>);

struct Authority {
    stack: Option<RefCell<Stack>>,
    on_release: Option<Box<dyn FnOnce(Stack)>>,
}

impl Drop for Authority {
    fn drop(&mut self) {
        if let (Some(return_stack), Some(stack)) = (self.on_release.take(), self.stack.take()) {
            return_stack(stack.into_inner());
        }
    }
}

impl Shared {
    /// Only the App and its retiring inline realm may own the initial handoff.
    pub(crate) fn transferable_after(&self, retiring: Option<&Shared>) -> bool {
        let realm_owns_stack = retiring.is_some_and(|other| Rc::ptr_eq(&self.0, &other.0));
        self.0.on_release.is_none()
            && Rc::strong_count(&self.0) == 1 + usize::from(realm_owns_stack)
    }

    pub(crate) fn from_stack(stack: Stack) -> Self {
        Self(Rc::new(Authority { stack: Some(RefCell::new(stack)), on_release: None }))
    }

    /// The last document or tab handle returns the sole stack to its designated owner.
    pub(crate) fn from_stack_with_return(stack: Stack, on_release: impl FnOnce(Stack) + 'static) -> Self {
        Self(Rc::new(Authority {
            stack: Some(RefCell::new(stack)),
            on_release: Some(Box::new(on_release)),
        }))
    }

    /// A live realm or a designated return destination keeps its ownership intact.
    pub(crate) fn try_into_stack(self) -> Result<Stack, Self> {
        if self.0.on_release.is_some() { return Err(self); }
        let mut owner = Rc::try_unwrap(self.0).map_err(Self)?;
        Ok(owner.stack.take().expect("a live history authority owns its stack").into_inner())
    }
    pub(crate) fn len(&self) -> usize {
        self.borrow().len()
    }
}
impl std::ops::Deref for Shared {
    type Target = RefCell<Stack>;
    fn deref(&self) -> &Self::Target {
        self.0.stack.as_ref().expect("a live history authority owns its stack")
    }
}
pub(crate) const BYTE_ALLOWANCE: usize = crate::javascript::limits::BROWSER.host.retained_bytes;

#[derive(Clone, Debug, Default)]
pub enum Data {
    #[default]
    Null,
    Undefined,
    Bool(bool),
    Number(f64),
    String(String),
    StringUnits(Vec<u16>),
    BigInt(std::sync::Arc<str>),
    Graph(std::sync::Arc<StateGraph>),
}

/// Realm-independent history data. References address owned graph slots,
/// so shared references and cycles require no retained interpreter handles.
#[derive(Debug)]
pub struct StateGraph {
    pub(crate) nodes: Vec<StateNode>,
    pub(crate) root: usize,
    payload_bytes: usize,
}

#[derive(Debug)]
pub(crate) struct StateNode {
    pub(crate) kind: StateNodeKind,
    pub(crate) properties: Vec<(StateText, StateValue)>,
}

#[derive(Debug)]
pub(crate) struct StateDomException {
    pub(crate) name: crate::dom_string::DomString,
    pub(crate) message: crate::dom_string::DomString,
}

#[derive(Debug)]
pub(crate) enum StateNodeKind {
    Ordinary,
    Array(usize),
    Date(f64),
    BooleanObject(bool),
    NumberObject(f64),
    BigIntObject(std::sync::Arc<str>),
    StringObject(String),
    StringUnitsObject(Vec<u16>),
    RegExp(Box<crate::javascript::regexp::Regex>),
    Error { name: &'static str, message: Option<StateText> },
    ArrayBuffer(Vec<u8>),
    Blob(Box<crate::javascript::blob_api::Data>),
    // Only synchronous structuredClone supplies receiver identities for these slots.
    TransferredArrayBuffer(usize),
    TypedArray { buffer: usize, offset: usize, length: usize, kind: crate::javascript::binary_data::Kind },
    DataView { buffer: usize, offset: usize, length: usize },
    DomException(Box<StateDomException>),
    DomRect { coordinates: Box<[f64; 4]>, mutable: bool, shape: crate::javascript::Shape },
    DomMatrix(Box<crate::javascript::Matrix>),
    /// The slots of its points.
    DomQuad([usize; 4]),
    // The native ImageData implementation stores RGBA8 sRGB only.
    ImageData { view: usize, width: u32, height: u32 },
    // Map stores alternating key/value slots. Set stores one slot per entry.
    Collection { map: bool, entries: Vec<StateValue> },
}

impl StateNodeKind {
    pub(crate) fn payload_bytes(&self) -> usize {
        match self {
            Self::BigIntObject(text) => text.len(),
            Self::StringObject(text) => text.capacity(),
            Self::StringUnitsObject(units) => units.capacity().saturating_mul(size_of::<u16>()),
            Self::RegExp(matcher) => size_of::<crate::javascript::regexp::Regex>().saturating_add(matcher.retained_bytes),
            Self::Error { message, .. } => message.as_ref().map_or(0, StateText::payload_bytes),
            Self::ArrayBuffer(bytes) => bytes.capacity(),
            Self::Blob(snapshot) => snapshot.snapshot_payload_bytes(),
            Self::DomException(data) => size_of::<StateDomException>()
                .saturating_add(data.name.capacity())
                .saturating_add(data.message.capacity()),
            Self::DomRect { .. } => size_of::<[f64; 4]>(),
            Self::DomMatrix(_) => size_of::<crate::javascript::Matrix>(),
            Self::Collection { entries, .. } => entries.iter().fold(
                entries.capacity().saturating_mul(size_of::<StateValue>()),
                |bytes, value| bytes.saturating_add(value.payload_bytes()),
            ),
            _ => 0,
        }
    }
}

#[derive(Debug)]
pub(crate) enum StateText {
    String(String),
    StringUnits(Vec<u16>),
}

impl StateText {
    fn payload_bytes(&self) -> usize {
        match self {
            Self::String(text) => text.capacity(),
            Self::StringUnits(units) => units.capacity().saturating_mul(size_of::<u16>()),
        }
    }
}

#[derive(Debug)]
pub(crate) enum StateValue {
    Null,
    Undefined,
    Bool(bool),
    Number(f64),
    String(String),
    StringUnits(Vec<u16>),
    BigInt(std::sync::Arc<str>),
    Reference(usize),
    TransferredPort(usize),
}

impl StateValue {
    fn payload_bytes(&self) -> usize {
        match self {
            Self::String(text) => text.capacity(),
            Self::StringUnits(text) => text.capacity().saturating_mul(size_of::<u16>()),
            Self::BigInt(text) => text.len(),
            _ => 0,
        }
    }
}

impl StateGraph {
    pub(crate) fn from_nodes(nodes: Vec<StateNode>, root: usize) -> Self {
        let mut bytes = size_of::<Self>()
            .saturating_add(2 * size_of::<usize>())
            .saturating_add(nodes.capacity().saturating_mul(size_of::<StateNode>()));
        for node in &nodes {
            bytes = bytes.saturating_add(node.kind.payload_bytes()).saturating_add(
                node.properties.capacity().saturating_mul(size_of::<(StateText, StateValue)>()),
            );
            for (key, value) in &node.properties {
                bytes = bytes.saturating_add(key.payload_bytes()).saturating_add(value.payload_bytes());
            }
        }
        Self { nodes, root, payload_bytes: bytes }
    }

    pub(crate) fn payload_bytes(&self) -> usize { self.payload_bytes }
}
impl Data {
    pub(crate) fn try_copy(&self) -> Result<Self, String> {
        Ok(match self {
            Self::String(text) => Self::String(copy_text(text)?),
            Self::StringUnits(units) => {
                let mut next = Vec::new();
                next.try_reserve_exact(units.len())
                    .map_err(|_| "Could not reserve session state code units.")?;
                next.extend_from_slice(units);
                Self::StringUnits(next)
            }
            _ => self.clone(),
        })
    }
    pub(crate) fn payload_bytes(&self) -> usize {
        match self {
            Self::String(text) => text.capacity(),
            Self::StringUnits(units) => units.capacity().saturating_mul(2),
            Self::BigInt(text) => text.len(),
            Self::Graph(graph) => graph.payload_bytes(),
            _ => 0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScrollRestoration {
    #[default]
    Auto,
    Manual,
}

impl ScrollRestoration {
    pub(crate) fn restore_viewport(self, scroll: i32) -> Option<i32> {
        (self == Self::Auto).then_some(scroll)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub scroll_restoration: ScrollRestoration,
    pub location: Location,
    pub scroll: i32,
    pub request: Request,
    pub document: u64,
    pub data: Data,
}
impl Entry {
    pub(crate) fn restored_scroll(&self) -> Option<i32> {
        self.scroll_restoration.restore_viewport(self.scroll)
    }

    pub(crate) fn payload_bytes(&self) -> Result<usize, String> {
        let request = match &self.request {
            Request::Get => 0,
            Request::Script {..}=>return Err("Script subresource requests cannot be stored as session navigation.".into()),
            Request::FormPost { body, origin, .. } => {
                let url = origin.as_ref().map_or(0, |url| {
                    url.host
                        .capacity()
                        .saturating_add(url.path.capacity())
                        .saturating_add(url.query.as_ref().map_or(0, String::capacity))
                });
                body.capacity()
                    .checked_add(url)
                    .ok_or("Session request payload overflow.")?
            }
        };
        self.location
            .payload_bytes()
            .checked_add(request)
            .and_then(|bytes| bytes.checked_add(self.data.payload_bytes()))
            .ok_or_else(|| "Session entry payload overflow.".into())
    }
}

fn copy_text(text: &str) -> Result<String, String> {
    let mut next = String::new();
    next.try_reserve_exact(text.len())
        .map_err(|_| "Could not reserve session request text.")?;
    next.push_str(text);
    Ok(next)
}
pub(crate) fn request_copy_work(request: &Request) -> Result<usize, String> {
    match request {
        Request::Get => Ok(0),
        Request::Script {..}=>Err("Script subresource requests cannot be copied into session navigation.".into()),
        Request::FormPost { body, origin, .. } => {
            let text = origin.as_ref().map_or(0, |url| {
                url.host
                    .len()
                    .saturating_add(url.path.len())
                    .saturating_add(url.query.as_ref().map_or(0, String::len))
            });
            body.len()
                .checked_add(text)
                .ok_or_else(|| "Session request copying overflow.".into())
        }
    }
}
pub(crate) fn copy_request(request: &Request) -> Result<Request, String> {
    Ok(match request {
        Request::Get => Request::Get,
        Request::Script {..}=>return Err("Script subresource requests cannot be replayed as session navigation.".into()),
        Request::FormPost { body, origin, encoding } => {
            let mut next = Vec::new();
            next.try_reserve_exact(body.len())
                .map_err(|_| "Could not reserve session POST data.")?;
            next.extend_from_slice(body);
            let origin = origin
                .as_ref()
                .map(|url| {
                    Ok::<_, String>(crate::url::HttpUrl {
                        secure: url.secure,
                        host: copy_text(&url.host)?,
                        port: url.port,
                        path: copy_text(&url.path)?,
                        query: url.query.as_ref().map(|text| copy_text(text)).transpose()?,
                    })
                })
                .transpose()?;
            Request::FormPost { body: next, origin, encoding: *encoding }
        }
    })
}

pub(crate) struct Stack {
    /// The last handover to a page thread, or zero. Only the window counts them.
    handover: u64,
    entries: Vec<Entry>,
    index: usize,
    payload: usize,
    limit: usize,
    revision: u64,
    // The last structural revision that selected or rewrote the active slot.
    // Scroll updates still invalidate prepared operations through `revision`.
    active_entry_revision: u64,
    /// The entries that the copy of the window does not have like this yet.
    #[cfg(test)]
    news: history_bytes::News,
}

/// Per-tab chrome state. POST bytes, script state and locations stay in the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TraversalView {
    scroll_restoration: ScrollRestoration,
    document: u64,
    revision: u64,
    active_entry_revision: u64,
    pending: Option<u64>,
    index: usize,
    len: usize,
}
#[cfg(test)]
crate::wire::wire!(struct TraversalView { scroll_restoration, document, revision, active_entry_revision, pending, index, len });

#[derive(Debug)]
pub(crate) struct HistoryPresentation {
    pub(crate) address: String,
    pub(crate) controls: TraversalView,
    url: Option<crate::url::HttpUrl>,
    fragment: Option<String>,
}
#[cfg(test)]
crate::wire::wire!(struct HistoryPresentation { address, controls, url, fragment });

impl HistoryPresentation {
    pub(crate) fn update_location(&self, location: &mut Location) -> bool {
        match (&self.url, &location.url) {
            (Some(next), Some(old)) if next.same_origin(old) => location.url = self.url.clone(),
            (None, None) => {},
            _ => return false,
        }
        location.fragment.clone_from(&self.fragment);
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Traversal {
    observed: TraversalView,
    target: usize,
}
#[cfg(test)]
crate::wire::wire!(struct Traversal { observed, target });

/// Trusted navigation data for the owning tab. Script history.state stays in the stack.
pub(crate) struct TraversalTarget {
    pub(crate) selection: Traversal,
    pub(crate) index: usize,
    pub(crate) location: Location,
    pub(crate) request: Request,
    pub(crate) restored_scroll: Option<i32>,
    scroll: i32,
    document: u64,
}
#[cfg(test)]
crate::wire::wire!(struct TraversalTarget { selection, index, location, request, restored_scroll, scroll, document });

impl std::fmt::Debug for TraversalTarget {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("TraversalTarget")
            .field("index", &self.index)
            .field("document", &self.document)
            .finish_non_exhaustive()
    }
}

impl TraversalTarget {
    pub(crate) fn is_same_document(&self, document: u64, active: &Location) -> bool {
        self.document == document && match (&self.location.url, &active.url) {
            (Some(target), Some(current)) => target.same_origin(current),
            (None, None) => self.location.path == active.path && self.location.root == active.root,
            _ => false,
        }
    }
}

impl TraversalView {
    #[cfg(test)]
    pub(crate) fn len(self) -> usize { self.len }
    pub(crate) fn revision(self) -> u64 { self.revision }
    pub(crate) fn active_entry_revision(self) -> u64 { self.active_entry_revision }
    pub(crate) fn index(self) -> usize { self.index }
    pub(crate) fn scroll_restoration(self) -> ScrollRestoration {
        self.scroll_restoration
    }
    pub(crate) fn select(self, delta: isize) -> Option<Traversal> {
        let target = self.index.checked_add_signed(delta)?;
        (target < self.len).then_some(Traversal { observed: self, target })
    }
}

impl Traversal {
    pub(crate) fn resolve(self, current: TraversalView) -> Option<usize> {
        (self.observed == current).then_some(self.target)
    }
}

pub(crate) struct Change {
    revision: u64,
    next_revision: u64,
    keep: usize,
    replace: bool,
    index: usize,
    entry: Entry,
    replacement: Option<Vec<Entry>>,
    payload: usize,
    movement: usize,
    prior_scroll: Option<(usize, i32)>,
    prior_mode: Option<ScrollRestoration>,
}
impl Change {
    pub(crate) fn movement_bytes(&self) -> usize {
        self.movement
    }
    pub(crate) fn preserve_retiring_mode(mut self, mode: ScrollRestoration, reload: bool) -> Self {
        self.prior_mode = Some(mode);
        if reload {
            self.entry.scroll_restoration = mode;
        }
        self
    }

    pub(crate) fn preserve_scroll(mut self, index: usize, scroll: i32) -> Self {
        self.prior_scroll = Some((index, scroll));
        self
    }
}
impl Stack {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            handover: 0,
            entries: Vec::new(),
            index: 0,
            payload: 0,
            limit,
            revision: 0,
            active_entry_revision: 0,
            #[cfg(test)]
            news: Default::default(),
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
    pub(crate) fn handover(&self) -> u64 { self.handover }
    pub(crate) fn hand_over(&mut self, number: u64) { self.handover = number; }
    pub(crate) fn index(&self) -> usize {
        self.index
    }
    pub(crate) fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }
    pub(crate) fn current(&self) -> Option<&Entry> {
        self.entry(self.index)
    }

    pub(crate) fn presentation(&self, document: u64) -> Option<HistoryPresentation> {
        let entry = self.current().filter(|entry| entry.document == document)?;
        Some(HistoryPresentation {
            address: entry.location.display(),
            controls: self.traversal_view(document, None, None),
            url: entry.location.url.clone(),
            fragment: entry.location.fragment.clone(),
        })
    }

    pub(crate) fn traversal_target(
        &self,
        selection: Traversal,
        current: TraversalView,
    ) -> Result<Option<TraversalTarget>, String> {
        if self.revision != current.revision {
            return Ok(None);
        }
        let Some(index) = selection.resolve(current) else { return Ok(None) };
        let Some(entry) = self.entry(index) else { return Ok(None) };
        Ok(Some(TraversalTarget {
            selection,
            index,
            location: entry.location.clone(),
            request: copy_request(&entry.request)?,
            restored_scroll: entry.restored_scroll(),
            scroll: entry.scroll,
            document: entry.document,
        }))
    }

    pub(crate) fn scroll_after_popstate(&self, target: &TraversalTarget) -> Option<i32> {
        // replaceState can rewrite the visited slot in place. A synchronous
        // push only appends after that slot, so use the traversal destination
        // even if the listener has made its new entry active.
        self.entry(target.index)
            .filter(|entry| entry.document == target.document)
            .and_then(|entry| entry.scroll_restoration.restore_viewport(target.scroll))
    }

    pub(crate) fn traversal_view(
        &self,
        document: u64,
        pending: Option<u64>,
        pending_index: Option<usize>,
    ) -> TraversalView {
        TraversalView {
            scroll_restoration: self.current().map(|entry| entry.scroll_restoration).unwrap_or_default(),
            document,
            revision: self.revision,
            active_entry_revision: self.active_entry_revision,
            pending,
            index: pending_index.unwrap_or(self.index),
            len: self.len(),
        }
    }
    #[cfg(test)]
    pub(crate) fn storage_bytes(&self) -> usize {
        self.entries.capacity() * size_of::<Entry>() + self.payload
    }
    #[cfg(test)]
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }
    #[cfg(test)]
    pub(crate) fn set_limit_for_test(&mut self, limit: usize) {
        self.limit = limit;
    }
    pub(crate) fn prepare(&self, entry: Entry, replace: bool) -> Result<Change, String> {
        self.prepare_at(entry, replace, self.index)
    }
    pub(crate) fn prepare_at(
        &self,
        entry: Entry,
        replace: bool,
        index: usize,
    ) -> Result<Change, String> {
        if !self.entries.is_empty() && index >= self.entries.len() {
            return Err("Session target index is outside the entry list.".into());
        }
        if replace && self.entries.is_empty() {
            return Err("Session replacement requires an active entry.".into());
        }
        let keep = if replace {
            self.entries.len()
        } else if self.entries.is_empty() {
            0
        } else {
            index + 1
        };
        let removed = self.entries[keep..]
            .iter()
            .try_fold(0usize, |bytes, entry| {
                bytes
                    .checked_add(entry.payload_bytes()?)
                    .ok_or_else(|| "Session branch payload overflow.".to_string())
            })?;
        let replaced = if replace {
            self.entries[index].payload_bytes()?
        } else {
            0
        };
        let incoming = entry.payload_bytes()?;
        let payload = self
            .payload
            .checked_sub(removed)
            .and_then(|bytes| bytes.checked_sub(replaced))
            .and_then(|bytes| bytes.checked_add(incoming))
            .ok_or("Session payload accounting overflow.")?;
        let available = self
            .limit
            .checked_sub(payload)
            .ok_or("Session retained entry payload allowance exhausted.")?;
        let required = keep
            .checked_add(usize::from(!replace))
            .ok_or("Session entry count overflow.")?;
        let slot = size_of::<Entry>();
        let before = self.entries.capacity();
        let replacement = if required > before {
            let growth = before
                .max(4)
                .max(required - before)
                .min((available / slot).saturating_sub(before));
            let capacity = before
                .checked_add(growth)
                .filter(|&capacity| capacity >= required && capacity <= available / slot)
                .ok_or("Session retained entry backing allowance exhausted.")?;
            let mut entries = Vec::new();
            entries
                .try_reserve_exact(capacity)
                .map_err(|_| "Could not reserve session entry backing.")?;
            if entries.capacity() > available / slot {
                return Err("Session allocated backing exceeds retained allowance.".into());
            }
            Some(entries)
        } else {
            if before > available / slot {
                return Err("Session retained entry backing allowance exhausted.".into());
            }
            None
        };
        let movement = if replacement.is_some() {
            self.entries
                .len()
                .checked_mul(slot)
                .ok_or("Session entry movement overflow.")?
        } else {
            0
        };
        let next_revision = self
            .revision
            .checked_add(1)
            .ok_or("Session revision identity exhausted.")?;
        Ok(Change {
            revision: self.revision,
            next_revision,
            keep,
            replace,
            index: if replace { index } else { keep },
            entry,
            replacement,
            payload,
            movement,
            prior_scroll: None,
            prior_mode: None,
        })
    }
    /// For the copy of the window, when the page is in another process.
    fn has_changed(&mut self, _index: usize) {
        #[cfg(test)]
        self.news.add(_index);
    }

    pub(crate) fn commit(&mut self, mut change: Change) -> Result<(), String> {
        if self.revision != change.revision {
            return Err("Session entry preparation became stale.".into());
        }
        if let Some(mut entries) = change.replacement.take() {
            entries.append(&mut self.entries);
            self.entries = entries;
        }
        if let Some((index, scroll)) = change.prior_scroll {
            if let Some(entry) = self.entries.get_mut(index) {
                entry.scroll = scroll;
                self.has_changed(index);
            }
        }
        if let Some(mode) = change.prior_mode {
            self.entries[self.index].scroll_restoration = mode;
            self.has_changed(self.index);
        }
        self.has_changed(change.index);
        self.entries.truncate(change.keep);
        if change.replace {
            self.entries[change.index] = change.entry;
        } else {
            self.entries.push(change.entry);
        }
        self.index = change.index;
        self.payload = change.payload;
        self.revision = change.next_revision;
        self.active_entry_revision = self.revision;
        Ok(())
    }
    pub(crate) fn shared(entry: Entry) -> Result<Shared, String> {
        let mut stack = Self::new(BYTE_ALLOWANCE);
        stack.update(entry, false)?;
        Ok(Shared::from_stack(stack))
    }
    pub(crate) fn set_scroll_restoration(&mut self, mode: ScrollRestoration) -> Result<(), String> {
        let current = self.current().ok_or("History has no active session entry.")?;
        if current.scroll_restoration == mode {
            return Ok(());
        }
        let next = self.revision.checked_add(1).ok_or("Session revision identity exhausted.")?;
        self.entries[self.index].scroll_restoration = mode;
        self.has_changed(self.index);
        self.revision = next;
        Ok(())
    }

    pub(crate) fn set_scroll(&mut self, scroll: i32) -> Result<(), String> {
        if self.current().is_none_or(|entry| entry.scroll == scroll) {
            return Ok(());
        }
        let next = self
            .revision
            .checked_add(1)
            .ok_or("Session revision identity exhausted.")?;
        self.entries[self.index].scroll = scroll;
        self.has_changed(self.index);
        self.revision = next;
        Ok(())
    }
    pub(crate) fn retag_document(
        &mut self,
        previous: u64,
        next: u64,
        current: &Location,
    ) -> Result<(), String> {
        let revision = self
            .revision
            .checked_add(1)
            .ok_or("Session revision identity exhausted.")?;
        for index in 0..self.entries.len() {
            let entry = &mut self.entries[index];
            let compatible = match (&entry.location.url, &current.url) {
                (Some(a), Some(b)) => a.same_origin(b),
                (None, None) => {
                    entry.location.path == current.path && entry.location.root == current.root
                }
                _ => false,
            };
            if entry.document == previous && compatible {
                entry.document = next;
                self.has_changed(index);
            }
        }
        self.revision = revision;
        Ok(())
    }
    pub(crate) fn update(&mut self, entry: Entry, replace: bool) -> Result<(), String> {
        let change = self.prepare(entry, replace)?;
        self.commit(change)
    }
    pub(crate) fn traverse(&mut self, index: usize) -> Result<(), String> {
        self.traverse_with_scroll(index, None)
    }

    pub(crate) fn traverse_with_scroll(&mut self, index: usize, leaving: Option<i32>) -> Result<(), String> {
        if index >= self.entries.len() {
            return Err("Session traversal index is outside the entry list.".into());
        }
        let next = self
            .revision
            .checked_add(1)
            .ok_or("Session revision identity exhausted.")?;
        if let Some(scroll) = leaving {
            self.entries[self.index].scroll = scroll;
            self.has_changed(self.index);
        }
        if self.index != index { self.active_entry_revision = next; }
        self.index = index;
        self.revision = next;
        Ok(())
    }
}

#[cfg(test)]
#[path = "session_state_bytes.rs"]
mod bytes;
#[cfg(test)]
#[path = "session_history_bytes.rs"]
mod history_bytes;

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(index: usize) -> Entry {
        let location = crate::navigation::address(
            &format!("https://session-entry.test/path?q={index}"),
            &Location::home(),
        )
        .unwrap();
        Entry {
            scroll_restoration: Default::default(),
            location,
            scroll: index as i32,
            request: Request::Get,
            document: 7,
            data: Data::String(format!("state-{index}")),
        }
    }
    #[test]
    fn traversal_selection_requires_the_displayed_document_stack_and_pending_request() {
        let mut history = Stack::new(BYTE_ALLOWANCE);
        for index in 0..3 {
            history.update(entry(index), false).unwrap();
        }
        let shown = history.traversal_view(7, None, None);
        let back = shown.select(-1).unwrap();
        assert_eq!(back.resolve(shown), Some(1));
        assert!(shown.select(1).is_none());
        let loading_back = history.traversal_view(7, Some(11), Some(1));
        let forward = loading_back.select(1).unwrap();
        assert_eq!(forward.resolve(loading_back), Some(2));
        assert!(back.resolve(loading_back).is_none());
        assert!(forward.resolve(history.traversal_view(7, Some(12), Some(1))).is_none());
        assert!(back.resolve(history.traversal_view(8, None, None)).is_none());
        history.update(entry(3), true).unwrap();
        let changed = history.traversal_view(7, None, None);
        assert!(back.resolve(changed).is_none());
        assert_eq!(changed.select(-1).unwrap().resolve(changed), Some(1));
        assert!(changed.active_entry_revision() > shown.active_entry_revision());
        history.traverse(1).unwrap();
        let visited = history.traversal_view(7, None, None);
        assert!(visited.active_entry_revision() > changed.active_entry_revision());
        history.traverse(2).unwrap();
        assert!(history.traversal_view(7, None, None).active_entry_revision() > visited.active_entry_revision());
    }

    #[test]
    fn session_entries_exceed_former_count_then_truncate_only_the_forward_branch() {
        let mut stack = Stack::new(crate::javascript::limits::BROWSER.host.retained_bytes);
        for index in 0..300 {
            stack.update(entry(index), false).unwrap();
        }
        assert_eq!((stack.len(), stack.index()), (300, 299));
        assert_eq!(
            stack
                .entry(128)
                .unwrap()
                .location
                .url
                .as_ref()
                .unwrap()
                .query
                .as_deref(),
            Some("q=128")
        );
        assert_eq!(stack.current().unwrap().scroll, 299);
        assert_eq!(stack.current().unwrap().document, 7);
        stack.traverse(100).unwrap();
        stack.update(entry(400), false).unwrap();
        assert_eq!((stack.len(), stack.index()), (102, 101));
        assert_eq!(
            stack
                .entry(100)
                .unwrap()
                .location
                .url
                .as_ref()
                .unwrap()
                .query
                .as_deref(),
            Some("q=100")
        );
        stack.update(entry(500), true).unwrap();
        assert_eq!((stack.len(), stack.index()), (102, 101));
        assert_eq!(
            stack
                .current()
                .unwrap()
                .location
                .url
                .as_ref()
                .unwrap()
                .query
                .as_deref(),
            Some("q=500")
        );
        let payload = stack
            .entries
            .iter()
            .map(|entry| entry.payload_bytes().unwrap())
            .sum::<usize>();
        assert_eq!(
            stack.storage_bytes(),
            stack.entries.capacity() * size_of::<Entry>() + payload
        );
    }
    #[test]
    fn session_entry_exact_backing_and_payload_refusal_preserve_entries_and_recover() {
        let first = entry(0);
        let need = first.payload_bytes().unwrap() + size_of::<Entry>();
        let mut stack = Stack::new(need - 1);
        assert!(stack.update(first, false).is_err());
        assert_eq!((stack.len(), stack.storage_bytes()), (0, 0));
        stack.limit = need;
        stack.update(entry(0), false).unwrap();
        assert_eq!(stack.storage_bytes(), need);
        assert_eq!(stack.entries.capacity(), 1);
        let before = stack.storage_bytes();
        let location = stack.current().unwrap().location.clone();
        assert!(stack.update(entry(1), false).is_err());
        assert_eq!(stack.storage_bytes(), before);
        assert_eq!(stack.current().unwrap().location, location);
        let mut larger = entry(2);
        larger.data = Data::String("large".repeat(500));
        assert!(stack.update(larger, true).is_err());
        assert_eq!(stack.current().unwrap().location, location);
        stack.limit = crate::javascript::limits::BROWSER.host.retained_bytes;
        stack.update(entry(3), false).unwrap();
        assert_eq!((stack.len(), stack.index()), (2, 1));
    }
    #[test]
    fn session_entry_stale_plan_and_post_payload_capacity_never_publish_partial_state() {
        let mut stack = Stack::new(crate::javascript::limits::BROWSER.host.retained_bytes);
        stack.update(entry(0), false).unwrap();
        let mut post = entry(1);
        let mut body = Vec::with_capacity(80);
        body.extend_from_slice(b"q=a");
        post.request = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body,
            origin: post.location.url.clone(),
        };
        let payload = post.payload_bytes().unwrap();
        let staged = stack.prepare(post, false).unwrap();
        assert!(staged.movement_bytes() == 0 || staged.movement_bytes() >= size_of::<Entry>());
        stack.update(entry(2), false).unwrap();
        let before = stack.storage_bytes();
        let current = stack.current().unwrap().location.clone();
        assert!(stack.commit(staged).is_err());
        assert_eq!(stack.storage_bytes(), before);
        assert_eq!(stack.current().unwrap().location, current);
        assert!(payload >= 80);
        assert_eq!(stack.len(), 2);
    }
    #[test]
    fn session_entry_metadata_invalidates_prepared_changes_and_partial_growth_fits_actual_allowance(
    ) {
        let mut stack = Stack::new(BYTE_ALLOWANCE);
        for index in 0..4 {
            stack.update(entry(index), false).unwrap();
        }
        let next = entry(4);
        let total = stack.payload + next.payload_bytes().unwrap() + 6 * size_of::<Entry>();
        stack.limit = total;
        stack.update(next, false).unwrap();
        assert_eq!(stack.entries.capacity(), 6);
        assert_eq!(stack.storage_bytes(), total);
        let stale = stack.prepare(entry(5), true).unwrap();
        let active_entry = stack.traversal_view(7, None, None).active_entry_revision();
        stack.set_scroll(123).unwrap();
        assert_eq!(stack.traversal_view(7, None, None).active_entry_revision(), active_entry);
        assert!(stack.commit(stale).is_err());
        assert_eq!(stack.current().unwrap().scroll, 123);
        let stale = stack.prepare(entry(5), true).unwrap();
        let location = stack.current().unwrap().location.clone();
        stack.retag_document(7, 8, &location).unwrap();
        assert!(stack.commit(stale).is_err());
        assert_eq!(stack.current().unwrap().document, 8);
    }
}

#[cfg(test)]
#[test]
fn script_subresource_requests_are_never_copied_or_replayed_as_navigation() {
    let origin=crate::url::parse("https://owned-script.test/source").unwrap().0;
    let request=Request::Script {origin:origin.origin(),origin_header:crate::http::ScriptOriginHeader::Owner,request:crate::http::ScriptRequest {method:crate::http::ScriptMethod::Post,headers:Vec::new(),body:b"original body".to_vec()}};
    assert!(request_copy_work(&request).is_err());
    assert!(copy_request(&request).is_err());
}
