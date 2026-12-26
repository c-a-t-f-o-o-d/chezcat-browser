//! Event handler attributes that a script writes. The host keeps the text in
//! the slot of the handler until an event or a script needs the function. The
//! function then belongs to that slot, and goes when the slot changes.
use super::*;

/// The text of a handler that has no function yet.
pub struct ContentHandler {
    /// Names the slot for the host.
    pub slot: usize,
    pub source: String,
    /// The `onerror` handler of a window has five parameters.
    pub window_error: bool,
}

impl Runtime {
    /// Make the function of a handler. Text that is not a function body gives
    /// null, and the host hears of the error.
    pub(super) fn content_handler(&mut self, handler: ContentHandler, host: &mut dyn Host) -> Result<Value, Fault> {
        for id in host.released_content_handlers() { self.content_handlers.remove(&id); }
        let scopes = host.content_handler_scopes(handler.slot);
        let parameters: &[&str] = if handler.window_error { &["event", "source", "lineno", "colno", "error"] } else { &["event"] };
        let made = self.with_intrinsic_realm(None, |runtime| runtime.handler_function(&handler.source, parameters, &scopes));
        let value = match made {
            Ok(value) => value,
            Err(fault) if fault.exception.is_some() => {
                host.content_handler_error(&fault.display());
                Value::Null
            }
            Err(fault) => return Err(fault),
        };
        if let Value::Function(id) = &value {
            // The slot is the only owner. Without it, the collector may free
            // the function like one that a script assigned to an object.
            self.content_handlers.insert(*id);
            self.object_assigned_closures.insert(*id);
        }
        host.content_handler_made(handler.slot, self.copy_value(&value)?);
        Ok(value)
    }

    /// The same from outside of a running script.
    pub(crate) fn compile_content_handler(&mut self, handler: ContentHandler, host: &mut dyn Host) -> Result<Value, String> {
        let result = self.collect_before_function_literal().and_then(|()| self.content_handler(handler, host));
        if result.is_err() {
            self.job_failed_fatally = true;
            self.cancel_microtasks();
        }
        self.collect_environments();
        result.map_err(|fault| self.display_fault(fault))
    }

    /// A script is about to read the handler property of an object.
    pub(super) fn settle_content_handler(&mut self, object: u32, property: &str, host: &mut dyn Host) -> Result<(), Fault> {
        if let Some(handler) = host.pending_content_handler(object, property).map_err(Fault::new)? { self.content_handler(handler, host)?; }
        Ok(())
    }

    /// Whether the slot of an event handler attribute owns this function.
    pub(super) fn is_content_handler(&self, value: &Value) -> bool {
        matches!(value, Value::Function(id) if self.content_handlers.contains(id))
    }

    #[cfg(test)]
    pub(crate) fn content_handler_counts(&self) -> (usize, usize) {
        (self.content_handlers.len(), self.functions.iter().filter(|function| matches!(function, Function::Script { .. })).count())
    }
}
