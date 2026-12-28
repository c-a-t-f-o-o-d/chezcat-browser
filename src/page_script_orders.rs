//! Scripts that a page adds while it runs, asked for and answered by number.
//! The page keeps each request with its storage charge until the answer comes.
//! The window gets the facts that the fetch needs and charges its own copy.

use super::*;

/// What the window needs to fetch one script of a page.
#[derive(Clone, Debug)]
pub(crate) struct ScriptOrder {
    /// The number of the request in its document. The answer names it.
    pub(crate) number: u64,
    pub(crate) node: usize,
    pub(crate) policy_node: usize,
    pub(crate) insertion: crate::csp::ScriptInsertion,
    pub(crate) target: crate::navigation::Location,
    pub(crate) origin: crate::navigation::Location,
    pub(crate) nonce: Option<String>,
    /// Never changes once the request is made.
    pub(crate) policy: Arc<crate::csp::PolicySet>,
    pub(crate) cors_mode: crate::http::CorsSettingsMode,
    pub(crate) integrity: Option<String>,
    pub(crate) fallback_encoding: crate::text_codec::Encoding,
    pub(crate) source_limit: usize,
    pub(crate) storage_limit: usize,
    pub(crate) error: Option<String>,
    pub(crate) parser_network: Option<loader::ParserNetwork>,
    /// The script has its turn in the document, and the page waits for it.
    pub(crate) awaited: bool,
}

#[cfg(test)]
crate::wire::wire!(struct ScriptOrder {
    number, node, policy_node, insertion, target, origin, nonce, policy, cors_mode, integrity, fallback_encoding,
    source_limit, storage_limit, error, parser_network, awaited,
});

impl ScriptOrder {
    /// The bytes that this copy owns besides its slot. All scripts of a
    /// document share one policy, which the page counts.
    pub(crate) fn payload_bytes(&self) -> usize {
        [&self.nonce, &self.integrity, &self.error].into_iter().flatten().map(String::capacity)
            .fold(self.target.payload_bytes(), usize::saturating_add)
            .saturating_add(self.origin.payload_bytes())
    }
}

/// The requests that wait for an answer, by number.
#[derive(Default)]
pub(super) struct AskedScripts {
    waiting: std::collections::BTreeMap<u64, DynamicScript>,
    last: u64,
}

impl AskedScripts {
    /// What the page counts for the place of one request in the list.
    pub(super) const PLACE: usize = 2 * size_of::<(u64, DynamicScript)>();

    /// A number is never used twice in a document, so that a late answer
    /// cannot reach another request.
    pub(super) fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Forget the requests of this element and tell how many there were.
    pub(super) fn give_up(&mut self, node: usize) -> usize {
        let before = self.waiting.len();
        self.waiting.retain(|_, request| request.node != node);
        before - self.waiting.len()
    }

    pub(super) fn forget(&mut self) {
        self.waiting.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.waiting.len()
    }
}

impl Page {
    /// Take the requests of this turn for the window.
    pub(crate) fn take_script_orders(&mut self) -> Vec<ScriptOrder> {
        let batch = self.take_dynamic_scripts();
        batch.iter().map(|request| {
            self.state.dynamic.asked.waiting.insert(request.number, request.clone());
            ScriptOrder {
                number: request.number,
                node: request.node,
                policy_node: request.policy_node,
                insertion: request.insertion,
                target: request.target.clone(),
                origin: request.origin.clone(),
                nonce: request.nonce.clone(),
                policy: request.policy.clone(),
                cors_mode: request.cors_mode,
                integrity: request.integrity.clone(),
                fallback_encoding: request.fallback_encoding,
                source_limit: request.source_limit,
                storage_limit: request.storage_limit,
                error: request.error.clone(),
                parser_network: request.parser_network.clone(),
                awaited: self.state.writing.owns(request.node),
            }
        }).collect()
    }

    /// Finish the request with this number. A number that is unknown, already
    /// answered or given up changes nothing.
    pub(crate) fn complete_script_order(
        &mut self, doc: &mut Document, forms: &mut Forms, number: u64, result: Result<Script, String>,
    ) -> Outcome {
        match self.state.dynamic.asked.waiting.remove(&number) {
            Some(request) => self.complete_dynamic_script(doc, forms, &request, result),
            None => Outcome::default(),
        }
    }
}

#[cfg(test)]
#[path = "page_script_orders_tests.rs"]
mod tests;
