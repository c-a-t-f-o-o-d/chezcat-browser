//! The session history of a tab as bytes. A page gives it back when it ends,
//! so the reader checks everything that the window later relies on.
use super::{Data, Entry, Stack, StateGraph, StateNode, StateNodeKind, StateText, StateValue, BYTE_ALLOWANCE};
use crate::http::Request;
use crate::navigation::Location;
use crate::wire::{check, wire, Broken, Input, Pick, Wire};
use std::mem::size_of;

wire!(struct Entry { scroll_restoration, location, scroll, request, document, data });

/// The bytes that the entries keep, if a history with this limit can have them.
fn payload(entries: &[Entry], limit: usize) -> Option<usize> {
    let payload = entries.iter().try_fold(0usize, |sum, entry| sum.checked_add(entry.payload_bytes().ok()?))?;
    let whole = entries.len().checked_mul(size_of::<Entry>())?.checked_add(payload)?;
    (whole <= limit && limit <= BYTE_ALLOWANCE).then_some(payload)
}

impl Wire for Stack {
    fn write(&self, out: &mut crate::wire::Output) {
        self.handover.write(out);
        self.entries.write(out);
        self.index.write(out);
        self.limit.write(out);
        self.revision.write(out);
        self.active_entry_revision.write(out);
    }

    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (handover, mut entries, index) = (u64::read(input)?, Vec::<Entry>::read(input)?, usize::read(input)?);
        let (limit, revision, active_entry_revision) = (usize::read(input)?, u64::read(input)?, u64::read(input)?);
        entries.shrink_to_fit();
        // An empty history has the index zero.
        if index >= entries.len().max(1) || active_entry_revision > revision { return Err(Broken::Value); }
        // The sizes are counted here again. They are not taken from the sender.
        let payload = payload(&entries, limit).ok_or(Broken::Value)?;
        Ok(Self { handover, entries, index, payload, limit, revision, active_entry_revision })
    }

    fn any(pick: &mut Pick) -> Self {
        let mut stack = Self::new(BYTE_ALLOWANCE);
        for _ in 0..pick.below(5) {
            let mut entry = Entry::any(pick);
            // Only requests of navigations are kept.
            if matches!(entry.request, Request::Script { .. }) { entry.request = Request::Get; }
            stack.update(entry, false).unwrap();
        }
        if stack.len() > 0 { stack.traverse(pick.below(stack.len())).unwrap(); }
        stack.hand_over(pick.number());
        stack
    }
}

fn copy(request: &Request) -> Request {
    let mut bytes = crate::wire::Output::new();
    request.write(&mut bytes);
    Request::read(&mut Input::new(&bytes)).unwrap()
}

fn entry(document: u64, data: Data) -> Entry {
    Entry { scroll_restoration: Default::default(), location: Location::home(), scroll: 3, request: Request::Get, document, data }
}

fn two() -> Stack {
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(entry(1, Data::String("first".into())), false).unwrap();
    stack.update(entry(2, Data::Number(2.0)), false).unwrap();
    stack
}

fn back(stack: &Stack) -> Result<Stack, Broken> {
    let mut bytes = crate::wire::Output::new();
    stack.write(&mut bytes);
    let mut input = Input::new(&bytes);
    let stack = Stack::read(&mut input)?;
    input.end()?;
    Ok(stack)
}

#[test]
fn a_history_crosses_as_bytes() {
    let mut pick = Pick::default();
    for _ in 0..60 { check(&Stack::any(&mut pick), Stack::write, Stack::read); }
    while !pick.unseen().is_empty() { check(&Stack::any(&mut pick), Stack::write, Stack::read); }
}

#[test]
fn a_history_goes_on_where_it_was() {
    let mut stack = two();
    stack.traverse_with_scroll(0, Some(44)).unwrap();
    let controls = stack.traversal_view(1, None, None);
    let mut read = back(&stack).unwrap();
    assert_eq!((read.len(), read.index(), read.entry(1).unwrap().scroll), (2, 0, 44));
    // What the window has shown still fits, and so does a change that follows.
    let target = read.traversal_target(controls.select(1).unwrap(), controls).unwrap().unwrap();
    assert_eq!((target.index, target.document), (1, 2));
    read.update(entry(5, Data::Null), false).unwrap();
    assert_eq!((read.len(), read.index()), (2, 1));
}

#[test]
fn a_history_that_no_page_can_have_is_refused() {
    assert!(back(&two()).is_ok() && back(&Stack::new(BYTE_ALLOWANCE)).is_ok());
    let refused = |change: &dyn Fn(&mut Stack)| {
        let mut stack = two();
        change(&mut stack);
        assert_eq!(back(&stack).err(), Some(Broken::Value));
    };
    refused(&|stack| stack.index = 2);
    refused(&|stack| (stack.entries, stack.index) = (Vec::new(), 1));
    refused(&|stack| stack.active_entry_revision = stack.revision + 1);
    refused(&|stack| stack.limit = BYTE_ALLOWANCE + 1);
    refused(&|stack| stack.limit = 2 * size_of::<Entry>());
    let mut pick = Pick::default();
    let script = loop {
        let request = Request::any(&mut pick);
        if matches!(request, Request::Script { .. }) { break request; }
    };
    refused(&|stack| stack.entries[0].request = copy(&script));
}

/// A sender can claim any size. The reader counts for itself.
#[test]
fn a_full_history_still_fits_and_its_size_is_counted_again() {
    let node = |count: usize| StateNode {
        kind: StateNodeKind::Collection { map: false, entries: (0..count).map(|_| StateValue::Null).collect() },
        properties: (0..count).map(|_| (StateText::StringUnits(vec![9; count]), StateValue::Bool(true))).collect(),
    };
    let mut stack = two();
    stack.update(entry(3, Data::StringUnits((0..70).collect())), false).unwrap();
    // Lists that grow while they are read must not count for more than before.
    let graph = StateGraph::from_nodes(vec![node(5), node(9), node(17), node(33), node(1)], 0);
    stack.update(entry(4, Data::Graph(graph.into())), false).unwrap();
    stack.entries.shrink_to_fit();
    stack.limit = stack.storage_bytes();
    let counted = stack.payload;
    stack.payload = 1;
    let read = back(&stack).unwrap();
    assert_eq!((read.payload, read.storage_bytes()), (counted, stack.limit));
}
