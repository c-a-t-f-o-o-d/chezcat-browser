//! Stylesheets that a page adds while it runs, asked for, stopped and answered
//! by number. The page keeps each request with its storage charge until the
//! answer comes, also when it no longer wants the sheet, because the document
//! waits for every answer. The window gets the facts that the fetch needs.

use super::*;
use crate::script_request_core::Changes;

/// What the window needs to fetch one stylesheet of a page.
#[derive(Clone, Debug)]
pub(crate) struct SheetOrder {
    /// The number of the request in its page. The answer names it.
    pub(crate) number: u64,
    pub(crate) node: usize,
    pub(crate) policy_node: usize,
    pub(crate) mode: crate::http::StylesheetMode,
    pub(crate) target: crate::navigation::Location,
    pub(crate) origin: crate::navigation::Location,
    pub(crate) nonce: Option<String>,
    pub(crate) integrity: Option<String>,
    /// Never changes once the request is made.
    pub(crate) policy: Arc<crate::csp::PolicySet>,
    pub(crate) error: Option<String>,
    pub(crate) sheet_bytes: usize,
    pub(crate) storage_limit: usize,
    /// Set for a sheet of the markup. It shares the allowance of the load.
    pub(crate) parser_network: Option<crate::loader::ParserNetwork>,
    /// The parser made the element, so a script can wait for the sheet.
    pub(crate) awaited: bool,
    /// The text of a style element, for the sheets that it imports. The target
    /// is its base address.
    pub(crate) inline: Option<Arc<str>>,
    /// The encoding of a sheet that names none.
    pub(crate) environment: crate::text_codec::Encoding,
}

#[cfg(test)]
crate::wire::wire!(struct SheetOrder { number, node, policy_node, mode, target, origin, nonce, integrity, policy, error, sheet_bytes, storage_limit, parser_network, awaited, inline, environment });

impl SheetOrder {
    /// The bytes that this copy owns besides its slot. All sheets of a
    /// document share one policy, which the page counts.
    pub(crate) fn payload_bytes(&self) -> usize {
        [&self.nonce, &self.integrity, &self.error].into_iter().flatten().map(String::capacity)
            .chain(self.inline.as_ref().map(|text| text.len())).fold(self.target.payload_bytes(), usize::saturating_add)
            .saturating_add(self.origin.payload_bytes())
    }
}

/// The requests that wait for an answer, by number.
#[derive(Default)]
pub(in crate::scripting) struct AskedSheets(std::collections::BTreeMap<u64, DynamicStylesheet>);

impl AskedSheets {
    /// Stop the request with this flag, also in the window when it is there.
    pub(super) fn stop(&self, cancel: &Arc<AtomicBool>, transfers: &Changes) {
        cancel.store(true, Ordering::Release);
        for (&number, request) in &self.0 {
            if Arc::ptr_eq(&request.cancel, cancel) { transfers.stop(number); }
        }
    }

    pub(super) fn forget(&mut self) {
        self.0.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
}

impl Page {
    /// Take the new requests for the window.
    pub(crate) fn take_sheet_orders(&mut self) -> VecDeque<SheetOrder> {
        let transfers = self.transfers();
        let sheets = &mut self.state.stylesheets;
        std::mem::take(&mut sheets.pending).into_iter().map(|request| {
            let order = SheetOrder {
                number: transfers.number(),
                node: request.node,
                policy_node: request.policy_node,
                mode: request.mode,
                target: request.target.clone(),
                origin: request.origin.clone(),
                nonce: request.nonce.clone(),
                integrity: request.integrity.clone(),
                policy: request.policy.clone(),
                error: request.error.clone(),
                sheet_bytes: request.limits.sheet_bytes,
                storage_limit: request.storage_limit,
                parser_network: request.parser_network.clone(),
                awaited: sheets.parsed.contains(&request.node),
                inline: request.inline.clone(),
                environment: request.environment,
            };
            sheets.asked.0.insert(order.number, request);
            order
        }).collect()
    }

    /// The request that an answer is for. There is none for a number that is
    /// unknown, already answered or given up.
    pub(crate) fn answered_sheet(&mut self, number: u64) -> Option<DynamicStylesheet> {
        self.state.stylesheets.asked.0.remove(&number)
    }
}

#[cfg(test)]
#[path = "page_sheet_orders_tests.rs"]
mod tests;
