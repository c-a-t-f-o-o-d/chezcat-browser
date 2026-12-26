//! Window Fetch uses the shared script transport, with a separate consumer.
use super::*;
use crate::javascript::{FetchAbortTarget, NativeFetchDownload, NativePromise, NativePromiseFailure};
use crate::script_request_core::{self as network, Completion, Consumer, Delivery, FetchStart};
use crate::script_storage::Lease;
use std::sync::Arc;

struct Pending {
    request: Arc<network::Request>,
    phase: Phase,
    signal: Option<u32>,
}

enum Phase {
    Waiting(NativePromise),
    Delivering(NativeFetchDownload),
    DrainingOpaque,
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

    pub(super) fn cancel_all(&mut self, runtime: &mut Runtime) {
        for pending in &self.pending {
            pending.request.abort();
            if let Phase::Delivering(download) = &pending.phase {
                runtime.discard_live_download(download);
            }
        }
        self.pending = Vec::new();
        self.storage = None;
    }

    /// Cancel every request. Promises that wait for one stay pending. The
    /// runtime has to give the downloads up that are returned.
    pub(super) fn stop(&mut self) -> Vec<NativeFetchDownload> {
        self.storage = None;
        std::mem::take(&mut self.pending).into_iter().filter_map(|pending| {
            pending.request.abort();
            if let Phase::Delivering(download) = pending.phase { Some(download) } else { None }
        }).collect()
    }

    fn remove(&mut self, index: usize) -> Pending {
        let pending = self.pending.remove(index);
        if self.pending.is_empty() {
            self.pending = Vec::new();
            self.storage = None;
        }
        pending
    }

    pub(super) fn abort_signal(&mut self, signal: u32) -> Option<FetchAbortTarget> {
        while let Some(index) = self.pending.iter().position(|pending| pending.signal == Some(signal)) {
            let pending = self.remove(index);
            pending.request.abort();
            match pending.phase {
                Phase::Waiting(promise) => return Some(FetchAbortTarget::Response(promise)),
                Phase::Delivering(download) => return Some(FetchAbortTarget::Body(download)),
                Phase::DrainingOpaque => {}
            }
        }
        None
    }

    pub(super) fn retire_download(&mut self, target: &NativeFetchDownload) {
        if let Some(index) = self.pending.iter().position(|pending| {
            matches!(&pending.phase, Phase::Delivering(download) if download.is_same(target))
        }) {
            self.remove(index).request.abort();
        }
    }
}

impl Bridge<'_> {
    pub(super) fn start_window_fetch(
        &mut self,
        mut start: FetchStart,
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
        let document = self.state.location.as_ref().and_then(|view| view.source.url.as_ref());
        let (Some(document), Some(origin)) = (document, &self.state.origin) else {
            return Err(deny("Fetch requires an HTTP(S) document."));
        };
        // Apply the active policy before same-origin and referrer checks. The
        // JavaScript Request retains its authored URL; the worker gets the
        // effective network target.
        let policy = self.state.dynamic.policy.clone();
        start.target = policy.upgrade_resource(usize::MAX, &crate::navigation::Location {
            url: Some(start.target), path: None, root: None, fragment: None,
        }).map_err(fatal)?.url.ok_or_else(|| fatal("Fetch target lost HTTP(S) authority.".into()))?;
        if start.target_scope == network::TargetScope::SameOrigin && !origin.owns(&start.target) {
            return Err(deny("This Fetch path requires a same-origin target."));
        }
        let document_policy = self.doc.meta_referrer_policy.map(crate::html::MetaReferrerPolicy::policy)
            .or(self.doc.response_referrer_policy);
        if start.document_policy && start.target_scope != network::TargetScope::Cors
            && !matches!(start.outgoing.method, crate::http::ScriptMethod::Get | crate::http::ScriptMethod::Head)
        {
            // https://fetch.spec.whatwg.org/#append-a-request-origin-header
            // A same-origin target cannot be a downgrade, so only the policy
            // that omits every referrer hides the origin.
            if document_policy == Some(crate::http::script_referrer::Policy::NoReferrer) {
                start.origin_header = crate::http::ScriptOriginHeader::Null;
            } else if start.target_scope == network::TargetScope::NoCors {
                return Err(deny("This Fetch mode requires an explicit no-referrer policy for Origin."));
            }
        }
        let referrer = match start.referrer {
            network::FetchReferrer::Omit => None,
            network::FetchReferrer::Explicit(spec) => Some(spec),
            network::FetchReferrer::ExplicitWithOwner { policy, source, owner } => {
                let matches_origin = self.state.origin.as_ref() == Some(&owner.origin);
                if !matches_origin || owner.document != self.state.history.document
                    || !origin.is_secure() || !start.target.secure
                {
                    return Err(deny("Fetch referrer policy belongs to an unavailable source."));
                }
                Some(crate::http::script_referrer::Spec::from_secure_request(policy, source))
            }
            network::FetchReferrer::InheritFromDocument(source) => {
                use crate::http::script_referrer::{Policy, Spec};
                match document_policy {
                    // A known omission stays absent for the entire transport,
                    // including a cross-origin read or a redirect.
                    Some(Policy::NoReferrer) => None,
                    Some(policy) if start.target_scope == network::TargetScope::SameOrigin =>
                        Some(Spec::from_request(policy, source)),
                    Some(policy) if origin.is_secure() && start.target.secure && source == "about:client" =>
                        Some(Spec::from_secure_document(policy)),
                    // Fetch's empty Request.referrerPolicy uses the document's
                    // policy, whose default is strict-origin-when-cross-origin.
                    // This grant is limited to the captured secure document
                    // and secure target; an explicit source still needs its
                    // own policy and owner validation.
                    None if origin.is_secure() && start.target.secure && source == "about:client" =>
                        Some(Spec::from_secure_document(Policy::StrictOriginWhenCrossOrigin)),
                    _ => return Err(deny("This Fetch path requires an explicit referrer policy.")),
                }
            }
        };
        let origin = origin.clone();
        let referrer = referrer.map(|spec| (spec, document.clone()));
        let copied = start.outgoing.payload_bytes()
            .checked_add(start.integrity.len())
            .and_then(|bytes| bytes.checked_add(policy.owned_bytes()))
            .and_then(|bytes| bytes.checked_add(referrer.as_ref().map_or(0, |(spec, document)|
                spec.owned_bytes() + document.host.len() + document.path.len()
                    + document.query.as_ref().map_or(0, String::len))))
            .and_then(|bytes| bytes.checked_add(start.target.host.len() + start.target.path.len()
                + start.target.query.as_ref().map_or(0, String::len)))
            .and_then(|bytes| bytes.checked_add(origin.bytes()))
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
        config.redirect = start.redirect;
        config.origin_header = start.origin_header;
        config.target_scope = start.target_scope;
        config.cache_mode = start.cache_mode;
        config.set_referrer(referrer, limit).map_err(fatal)?;
        config.set_integrity(start.integrity, limit).map_err(fatal)?;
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
        pending.push(Pending {
            request: request.clone(),
            phase: Phase::Waiting(promise),
            signal: start.signal,
        });
        self.state.fetch.generation = generation;
        self.enqueue_script_request(request, queue);
        Ok(None)
    }
}

impl Page {
    pub(crate) fn next_fetch_body_read(&self) -> Option<u64> {
        if self.state.retiring || !self.state.enabled {
            return None;
        }
        self.runtime.next_fetch_body_read()
    }

    pub(crate) fn complete_fetch_body_read(
        &mut self, doc: &mut Document, forms: &mut Forms, generation: u64,
    ) -> Option<Outcome> {
        if !doc.scripting_enabled || self.next_fetch_body_read() != Some(generation) {
            return None;
        }
        let before = self.state.errors;
        self.begin_job();
        let result = {
            let mut host = Bridge { doc, forms, state: &mut self.state };
            self.runtime.complete_fetch_body_read(generation, &mut host)
        };
        if let Err(error) = result {
            self.state.error("Fetch body read completion", &error);
        }
        self.microtask_checkpoint(doc, forms);
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }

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
        if self.state.retiring || !self.state.enabled || !doc.scripting_enabled {
            let pending = self.state.fetch.remove(index);
            pending.request.abort();
            if let Phase::Delivering(download) = pending.phase {
                self.runtime.discard_live_download(&download);
            }
            return Outcome::default();
        }
        if matches!(completion.delivery, Delivery::UploadSent) {
            return Outcome::default();
        }
        if matches!(self.state.fetch.pending[index].phase, Phase::DrainingOpaque) {
            if matches!(completion.delivery, Delivery::Finished(..)) {
                self.state.fetch.remove(index);
            }
            return Outcome::default();
        }
        self.begin_job();
        let result = self.apply_fetch_delivery(doc, forms, index, completion.delivery);
        if let Err(error) = result {
            completion.request.abort();
            if let Some(index) = self.state.fetch.pending.iter().position(|pending| {
                Arc::ptr_eq(&pending.request, &completion.request)
            }) {
                if let Phase::Delivering(download) = self.state.fetch.remove(index).phase {
                    self.runtime.discard_live_download(&download);
                }
            }
            self.state.error("Fetch completion", &error);
        }
        self.microtask_checkpoint(doc, forms);
        Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        }
    }

    fn apply_fetch_delivery(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        index: usize,
        delivery: Delivery,
    ) -> Result<(), String> {

        let limit = self.state.limits.capacity.script_storage_bytes;
        if let Phase::Delivering(download) = &self.state.fetch.pending[index].phase {
            let download = download.clone();
            if matches!(delivery, Delivery::Finished(..)) {
                self.state.fetch.remove(index);
            }
            let mut host = Bridge { doc, forms, state: &mut self.state };
            return match delivery {
                Delivery::Body(reply, charge) => {
                    if let Ok(bytes) = reply.into_body_snapshot(charge, limit) {
                        download.receive(bytes, false);
                    }
                    self.runtime.deliver_live_download(&download, &mut host)
                }
                Delivery::Finished(Ok(reply), Some(charge)) => {
                    if reply.into_body_snapshot(charge, limit)
                        .is_ok_and(|bytes| download.receive(bytes, true))
                    {
                        self.runtime.deliver_live_download(&download, &mut host)
                    } else {
                        self.runtime.fail_live_download(&download, None, &mut host)
                    }
                }
                Delivery::Finished(..) => self.runtime.fail_live_download(&download, None, &mut host),
                Delivery::Headers(..) | Delivery::UploadSent => Ok(()),
            };
        }

        let (reply, terminal) = match delivery {
            Delivery::Headers(reply, _) => (reply, None),
            Delivery::Finished(Ok(reply), charge) => (reply, Some(charge)),
            Delivery::Finished(Err(_), _) => {
                let Phase::Waiting(promise) = self.state.fetch.remove(index).phase else { unreachable!() };
                return self.runtime.settle_fetch_network_error(&promise);
            }
            Delivery::Body(..) | Delivery::UploadSent => return Ok(()),
        };
        let pending = &self.state.fetch.pending[index];
        let Phase::Waiting(promise) = &pending.phase else { unreachable!() };
        let promise = promise.clone();
        let head = reply.head.clone();
        let has_body = pending.request.fetch_response_has_body(head.status);
        let download = if has_body {
            let charge = Lease::new(self.state.xhr.used.clone(), NativeFetchDownload::retained_size(), limit);
            let Ok(charge) = charge else {
                self.state.fetch.remove(index).request.abort();
                return self.runtime.settle_fetch_network_error(&promise);
            };
            let download = NativeFetchDownload::new(charge);
            if let Some(charge) = terminal {
                self.state.fetch.remove(index);
                let Some(bytes) = charge.and_then(|lease| reply.into_body_snapshot(lease, limit).ok()) else {
                    return self.runtime.settle_fetch_network_error(&promise);
                };
                download.receive(bytes, true);
            } else {
                self.state.fetch.pending[index].phase = Phase::Delivering(download.clone());
            }
            Some(download)
        } else {
            if terminal.is_none() && head.kind == crate::http::script_request::ScriptResponseKind::Opaque {
                // Retain cancellation authority without creating a script body.
                self.state.fetch.pending[index].phase = Phase::DrainingOpaque;
            } else {
                self.state.fetch.remove(index);
            }
            None
        };
        self.runtime.settle_fetch_response_head(&promise, &head, download,
            &mut Bridge { doc, forms, state: &mut self.state },
        ).map(|_| ())
    }
}

#[cfg(test)]
#[path = "script_fetch_tests.rs"]
mod tests;
