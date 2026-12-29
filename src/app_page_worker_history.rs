//! Native navigation commits to the tab's single stack before the new realm starts.
use super::NavigationKind;
use super::page_worker::PageKey;
use crate::http::Request;
use crate::navigation::Location;
use crate::session_history::{copy_request, Change, Data, Entry, HistoryPresentation, ScrollRestoration, Shared, Stack, Traversal, TraversalTarget, TraversalView};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(crate) enum Navigation {
    New,
    Replace,
    Reload,
    Traverse(Traversal),
}

/// Issued by the owner after the requested action and history revision match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingNavigation {
    pub(crate) page_key: PageKey,
    request: u64,
}
#[cfg(test)]
crate::wire::wire!(struct PendingNavigation { page_key, request });

impl PendingNavigation {
    pub(crate) fn request(self) -> u64 { self.request }
}

#[derive(Clone, Copy)]
struct Pending {
    token: PendingNavigation,
    kind: NavigationKind,
    preimage: TraversalView,
}

struct NavigationState {
    shared: Shared,
    last_request: Cell<u64>,
    pending: Cell<Option<Pending>>,
}

#[derive(Clone)]
pub(super) struct WorkerHistory(Rc<NavigationState>);

impl WorkerHistory {
    pub(super) fn new(shared: Shared) -> Self {
        Self(Rc::new(NavigationState { shared, last_request: Cell::new(0), pending: Cell::new(None) }))
    }

    /// Tells the window what has changed, so that it can go on without the page.
    #[cfg(test)]
    pub(super) fn tell(&self, window: &crate::loader::page_process::lines::Speaker) {
        let mut stack = self.0.shared.borrow_mut();
        if stack.has_news() { window.write(|out| stack.write_news(out)); }
    }

    fn controls(&self, stack: &Stack, page_key: PageKey) -> TraversalView {
        let pending = self.0.pending.get().filter(|p| p.token.page_key == page_key);
        let index = pending.and_then(|p| match p.kind {
            NavigationKind::History(index, _) => Some(index),
            _ => None,
        });
        stack.traversal_view(page_key.document, pending.map(|p| p.token.request), index)
    }

    pub(super) fn presentation(&self, page_key: PageKey) -> Option<HistoryPresentation> {
        let stack = self.0.shared.borrow();
        let mut view = stack.presentation(page_key.document)?;
        view.controls = self.controls(&stack, page_key);
        Some(view)
    }

    pub(super) fn active_entry_revision(&self, page_key: PageKey, location: &Location) -> Option<u64> {
        let stack = self.0.shared.borrow();
        stack.current().filter(|entry| entry.document == page_key.document && &entry.location == location)
            .map(|_| self.controls(&stack, page_key).active_entry_revision())
    }

    pub(super) fn scroll_after_popstate(&self, target: &TraversalTarget) -> Option<i32> {
        self.0.shared.borrow().scroll_after_popstate(target)
    }

    pub(super) fn select_delta(
        &self, page_key: PageKey, delta: i32,
    ) -> Result<Option<(TraversalTarget, TraversalView, bool)>, String> {
        let stack = self.0.shared.borrow();
        let Some(current) = stack.current().filter(|entry| entry.document == page_key.document) else { return Ok(None) };
        let controls = self.controls(&stack, page_key);
        let Some(selection) = controls.select(delta as isize) else { return Ok(None) };
        Ok(stack.traversal_target(selection, controls)?.map(|target| {
            let same_document = target.is_same_document(page_key.document, &current.location);
            (target, controls, same_document)
        }))
    }

    pub(super) fn select(&self, page_key: PageKey, selection: Traversal) -> Result<Option<TraversalTarget>, String> {
        let stack = self.0.shared.borrow();
        if !stack.current().is_some_and(|entry| entry.document == page_key.document) { return Ok(None); }
        stack.traversal_target(selection, self.controls(&stack, page_key))
    }

    pub(super) fn traverse_same_document(
        &self, page_key: PageKey, selection: Traversal, leaving_scroll: i32,
    ) -> Result<Option<(TraversalTarget, TraversalView, bool)>, String> {
        let mut stack = self.0.shared.borrow_mut();
        let Some(current) = stack.current().filter(|entry| entry.document == page_key.document) else { return Ok(None) };
        let Some(target) = stack.traversal_target(selection, self.controls(&stack, page_key))? else { return Ok(None) };
        if !target.is_same_document(page_key.document, &current.location) { return Ok(None); }
        let changed = stack.index() != target.index;
        stack.traverse_with_scroll(target.index, Some(leaving_scroll))?;
        self.0.pending.set(None);
        Ok(Some((target, self.controls(&stack, page_key), changed)))
    }

    pub(super) fn fragment(
        &self, page_key: PageKey, observed: TraversalView, location: Location, replace: bool, scroll: i32,
    ) -> Result<Option<(TraversalTarget, TraversalView, bool)>, String> {
        let mut stack = self.0.shared.borrow_mut();
        if self.controls(&stack, page_key) != observed { return Ok(None); }
        let Some(entry) = stack.current().filter(|entry| entry.document == page_key.document) else { return Ok(None) };
        if entry.location.url != location.url || entry.location.path != location.path || entry.location.root != location.root {
            return Ok(None);
        }
        let changed = entry.location != location;
        if !changed {
            stack.set_scroll(scroll)?;
        } else {
            let entry = Entry { scroll_restoration: entry.scroll_restoration, location, scroll, document: page_key.document, request: copy_request(&entry.request)?, data: Data::Null };
            let change = stack.prepare(entry, replace)?.preserve_scroll(stack.index(), scroll);
            stack.commit(change)?;
        }
        self.0.pending.set(None);
        let controls = self.controls(&stack, page_key);
        let selected = controls.select(0).ok_or("The current history entry has closed.")?;
        Ok(stack.traversal_target(selected, controls)?.map(|target| (target, controls, changed)))
    }

    /// Whether the page may move to this address itself. The window saw the
    /// history as it is now.
    pub(super) fn admits_move(&self, page_key: PageKey, observed: TraversalView, location: &Location) -> bool {
        let stack = self.0.shared.borrow();
        let admitted = self.controls(&stack, page_key) == observed && stack.current().is_some_and(|entry| entry.document == page_key.document
            && entry.location.url == location.url && entry.location.path == location.path && entry.location.root == location.root);
        if admitted { self.0.pending.set(None); }
        admitted
    }

    /// The entry that the page has just made.
    pub(super) fn entered(&self, page_key: PageKey) -> Result<Option<(TraversalTarget, TraversalView)>, String> {
        let stack = self.0.shared.borrow();
        let controls = self.controls(&stack, page_key);
        let Some(selected) = controls.select(0) else { return Ok(None) };
        Ok(stack.traversal_target(selected, controls)?.map(|target| (target, controls)))
    }

    pub(super) fn begin(&self, page_key: PageKey, request: u64, action: Navigation) -> Result<(PendingNavigation, TraversalView), String> {
        if request <= self.0.last_request.get() { return Err("The navigation request is stale.".into()); }
        let stack = self.0.shared.borrow();
        let current = stack.current().filter(|entry| entry.document == page_key.document)
            .ok_or("The source document no longer owns this history.")?;
        let kind = match action {
            Navigation::New => NavigationKind::New,
            Navigation::Replace => NavigationKind::ScriptReplace(None),
            Navigation::Reload => NavigationKind::Reload { viewport: current.scroll, mode: current.scroll_restoration },
            Navigation::Traverse(selection) => {
                let index = selection.resolve(self.controls(&stack, page_key)).ok_or("The history selection is stale.")?;
                let entry = stack.entry(index).ok_or("The history destination has closed.")?;
                NavigationKind::History(index, entry.restored_scroll())
            }
        };
        let token = PendingNavigation { page_key, request };
        let preimage = stack.traversal_view(page_key.document, None, None);
        self.0.pending.set(Some(Pending { token, kind, preimage }));
        self.0.last_request.set(request);
        Ok((token, self.controls(&stack, page_key)))
    }

    pub(super) fn cancel(&self, token: PendingNavigation) -> bool {
        if !self.0.pending.get().is_some_and(|p| p.token == token) { return false; }
        self.0.pending.set(None);
        true
    }

    pub(super) fn commit(
        &self,
        token: PendingNavigation,
        next: PageKey,
        location: &Location,
        request: &Request,
        redirected: bool,
        prior_scroll: i32,
        retire: impl FnOnce(ScrollRestoration) -> ScrollRestoration,
    ) -> Result<CommittedDocument, String> {
        let p = self.0.pending.get().filter(|p| p.token == token)
            .ok_or("The loader completion belongs to a retired navigation.")?;
        if token.page_key.tab != next.tab || token.page_key.document >= next.document {
            return Err("The new document does not belong to this tab's navigation.".into());
        }
        let stack = self.0.shared.borrow();
        if p.preimage != stack.traversal_view(token.page_key.document, None, None) {
            return Err("Session history changed before document commit.".into());
        }
        if !redirected {
            let selected = match p.kind {
                NavigationKind::History(index, _) => stack.entry(index),
                NavigationKind::Reload { .. } => stack.current(),
                _ => None,
            };
            if selected.is_some_and(|entry| &entry.location != location || &entry.request != request) {
                return Err("The completed navigation does not match its history destination and request.".into());
            }
        }
        let current = stack.current().ok_or("The retiring document has no active history entry.")?;
        let mode = current.scroll_restoration;
        let change = prepare_document(
            &stack, p.kind, location, request, redirected, next.document,
            &current.location == location && &current.request == request, Some(prior_scroll),
        )?;
        drop(stack);
        let retired_mode = retire(mode);
        let committed = change.commit(&mut self.0.shared.borrow_mut(), Some(retired_mode))?;
        self.0.pending.set(None);
        Ok(committed)
    }

    pub(super) fn finish(&self, previous: u64, document: u64) -> Result<(), String> {
        let mut stack = self.0.shared.borrow_mut();
        let location = stack.current().filter(|entry| entry.document == document)
            .ok_or("The replacement document retired before history restoration.")?.location.clone();
        stack.retag_document(previous, document, &location)
    }
}

pub(super) struct DocumentChange {
    change: Change,
    previous_document: Option<u64>,
    reload: bool,
}

pub(super) struct CommittedDocument {
    // Startup may change the document URL before compatible siblings retag.
    pub(super) previous_document: Option<u64>,
    pub(super) reload_mode: Option<ScrollRestoration>,
}

impl DocumentChange {
    pub(super) fn commit(self, history: &mut Stack, mode: Option<ScrollRestoration>) -> Result<CommittedDocument, String> {
        let change = match mode {
            Some(mode) => self.change.preserve_retiring_mode(mode, self.reload),
            None => self.change,
        };
        history.commit(change)?;
        Ok(CommittedDocument {
            previous_document: self.previous_document,
            reload_mode: mode.filter(|_| self.reload),
        })
    }
}

/// Finish all fallible preparation while the outgoing realm remains active.
pub(super) fn prepare_document(
    history: &Stack,
    kind: NavigationKind,
    location: &Location,
    request: &Request,
    redirected: bool,
    document: u64,
    same: bool,
    prior_scroll: Option<i32>,
) -> Result<DocumentChange, String> {
    let index = match kind {
        NavigationKind::History(index, _) => index,
        _ => history.index(),
    };
    let restored = if !redirected && matches!(kind, NavigationKind::History(..) | NavigationKind::Reload { .. }) {
        history.entry(index)
    } else {
        None
    };
    let previous = restored.map(|entry| entry.document);
    let data = restored.map(|entry| entry.data.try_copy()).transpose()?.unwrap_or(Data::Null);
    let append = !same && matches!(kind, NavigationKind::New | NavigationKind::ScriptNew);
    let entry = Entry {
        scroll_restoration: restored.map(|entry| entry.scroll_restoration).unwrap_or_default(),
        location: location.clone(),
        scroll: 0,
        request: copy_request(request)?,
        document,
        data,
    };
    let mut change = history.prepare_at(entry, !append, index)?;
    if let Some(scroll) = prior_scroll { change = change.preserve_scroll(history.index(), scroll); }
    Ok(DocumentChange {
        change,
        previous_document: previous,
        reload: restored.is_some() && matches!(kind, NavigationKind::Reload { .. }),
    })
}
