//! Window Fetch uses the shared script transport, with a separate consumer.
use super::*;
use crate::javascript::{NativePromise, NativePromiseFailure};
use crate::script_request_core::{self as network, Completion, Consumer, Delivery, FetchStart};
use crate::script_storage::Lease;
use std::sync::Arc;

struct Pending {
    request: Arc<network::Request>,
    promise: NativePromise,
    signal: Option<u32>,
}

#[derive(Default)]
pub(super) struct Requests {
    pending: Vec<Pending>,
    storage: Option<Lease>,
    generation: u64,
}

impl Requests {
    pub(super) fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn cancel_all(&mut self) {
        for pending in &self.pending {
            pending.request.abort();
        }
        self.pending = Vec::new();
        self.storage = None;
    }

    fn remove(&mut self, index: usize) -> Pending {
        let pending = self.pending.remove(index);
        if self.pending.is_empty() {
            self.pending = Vec::new();
            self.storage = None;
        }
        pending
    }

    pub(super) fn abort_signal(&mut self, signal: u32) -> Option<NativePromise> {
        let index = self.pending.iter().position(|pending| pending.signal == Some(signal))?;
        let pending = self.remove(index);
        pending.request.abort();
        Some(pending.promise)
    }
}

impl Bridge<'_> {
    pub(super) fn start_window_fetch(
        &mut self,
        start: FetchStart,
        promise: NativePromise,
    ) -> Result<Option<Value>, NativePromiseFailure> {
        let fatal = NativePromiseFailure::Fatal;
        let deny = |message: &'static str| NativePromiseFailure::Dom("TypeError", message);
        self.validate_fetch_request_owner(start.owner).map_err(fatal)?;
        if start.owner != WINDOW || !self.state.enabled || !self.doc.scripting_enabled {
            return Err(deny("Fetch is unavailable to this document."));
        }
        if let Some(signal) = start.signal {
            if self.abort_signal_owner(signal) != Some(start.owner) {
                return Err(deny("Fetch has no active signal owner."));
            }
            if let Some(reason) = self.copy_fetch_abort_reason(signal).map_err(fatal)? {
                return Ok(Some(reason));
            }
        }
        let origin = self
            .state
            .location
            .as_ref()
            .and_then(|view| view.source.url.as_ref())
            .ok_or_else(|| deny("Fetch requires an HTTP(S) document."))?;
        if !origin.same_origin(&start.target) {
            return Err(deny("This Fetch path requires a same-origin target."));
        }
        let origin = origin.clone();
        let policy = self.state.dynamic.policy.clone();
        let copied = start.outgoing.payload_bytes()
            .checked_add(policy.owned_bytes())
            .and_then(|bytes| bytes.checked_add(start.target.host.len() + start.target.path.len()
                + start.target.query.as_ref().map_or(0, String::len)))
            .and_then(|bytes| bytes.checked_add(origin.host.len() + origin.path.len()
                + origin.query.as_ref().map_or(0, String::len)))
            .ok_or_else(|| fatal("Fetch request snapshot storage overflow.".into()))?;
        self.state.copies(copied).map_err(fatal)?;
        let generation = self.state.fetch.generation.checked_add(1)
            .ok_or_else(|| fatal("Fetch request generation exhausted.".into()))?;
        let used = self.state.xhr.used.clone();
        let limit = self.state.limits.capacity.script_storage_bytes;
        let mut request = network::Request::prepare(
            network::Id { receiver: start.owner, generation },
            start.target,
            origin,
            start.outgoing,
            start.credentials,
            policy,
            0,
            limit,
            used.clone(),
            limit,
        ).map_err(fatal)?;
        let config = Arc::get_mut(&mut request).unwrap();
        config.consumer = Consumer::Fetch;
        config.target_scope = network::TargetScope::SameOrigin;
        let queue = self.prepare_script_request_queue().map_err(fatal)?;
        let pending = &mut self.state.fetch.pending;
        if pending.len() == pending.capacity() {
            let capacity = pending.len().checked_add(pending.len().max(1))
                .ok_or_else(|| fatal("Fetch record capacity overflow.".into()))?;
            let mut next = Vec::new();
            next.try_reserve_exact(capacity)
                .map_err(|_| fatal("Could not reserve Fetch completion records.".into()))?;
            let bytes = next.capacity().checked_mul(std::mem::size_of::<Pending>())
                .ok_or_else(|| fatal("Fetch record storage overflow.".into()))?;
            let storage = Lease::new(used, bytes, limit).map_err(fatal)?;
            next.append(pending);
            *pending = next;
            self.state.fetch.storage = Some(storage);
        }
        pending.push(Pending { request: request.clone(), promise, signal: start.signal });
        self.state.fetch.generation = generation;
        self.enqueue_script_request(request, queue);
        Ok(None)
    }
}

impl Page {
    pub(super) fn complete_window_fetch(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        completion: Completion,
    ) -> Outcome {
        let before = self.state.errors;
        let Some(index) = self.state.fetch.pending.iter().position(|pending| {
            pending.request.id == completion.request.id
                && Arc::ptr_eq(&pending.request, &completion.request)
        }) else {
            return Outcome::default();
        };
        let head = match completion.delivery {
            Delivery::Headers(reply, _) | Delivery::Finished(Ok(reply), _) => Some(reply.head),
            Delivery::Finished(Err(_), _) => None,
            Delivery::UploadSent | Delivery::Body(..) => return Outcome::default(),
        };
        let pending = self.state.fetch.remove(index);
        if !self.state.enabled || !doc.scripting_enabled {
            pending.request.abort();
            return Outcome::default();
        }
        self.begin_job();
        let result = match head {
            Some(head) => self.runtime.settle_fetch_response_head(
                &pending.promise,
                &head,
                &mut Bridge { doc, forms, state: &mut self.state },
            ).map(|_| ()),
            None => self.runtime.settle_fetch_network_error(&pending.promise),
        };
        if let Err(error) = result {
            pending.request.abort();
            self.state.error("Fetch completion", &error);
        }
        self.microtask_checkpoint(doc, forms);
        Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        }
    }
}

#[cfg(test)]
#[path = "script_fetch_tests.rs"]
mod tests;
