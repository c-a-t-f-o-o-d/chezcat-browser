//! Moving the page to a fragment while the calling script waits.
//! https://html.spec.whatwg.org/multipage/browsing-the-web.html#navigate-fragid
use super::super::{Fault, Host, Runtime, Value};

/// What the engine does next for a move to a fragment.
pub(crate) enum FragmentStep {
    /// Give this event to its listeners.
    Dispatch(usize),
    /// Open these details, which hide the target.
    Open(u32),
    /// Take `hidden` from this element.
    Show(u32),
    /// Give the focus to this element or take it away.
    Focus(u32, bool),
    Done,
}

impl Runtime {
    fn show_element(&mut self, element: u32, host: &mut dyn Host) -> Result<(), Fault> {
        self.call_host(element, "removeAttribute", &[Value::String("hidden".into())], host).map(|_| ())
    }

    /// Take `hidden` from an element that hides the target of the user, as a
    /// change that observers see.
    pub(crate) fn show_hidden_element(&mut self, element: u32, host: &mut dyn Host) -> Result<(), String> {
        self.show_element(element, host).map_err(|error| self.display_fault(error))
    }

    /// Make the move that a member of `location` has begun, if there is one.
    pub(in super::super) fn finish_fragment_move(&mut self, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(token) = host.begun_fragment_move() else { return Ok(()) };
        // The entry has no state.
        self.clear_history_graph_cache();
        let caller = self.native_access_caller.unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        let result = (|| loop {
            self.step()?;
            host.native_operation_caller(caller);
            match host.next_fragment_step(token).map_err(Fault::new)? {
                FragmentStep::Dispatch(event) => { self.dispatch_native_event(event, host)?; }
                FragmentStep::Open(details) => self.host_set_native(details, "open", Value::Bool(true), host)?,
                FragmentStep::Show(element) => self.show_element(element, host)?,
                FragmentStep::Focus(element, gain) => self.move_focus(element, gain, host)?,
                FragmentStep::Done => return Ok(()),
            }
        })();
        host.end_fragment_move(token);
        host.native_operation_caller(caller);
        result
    }
}
