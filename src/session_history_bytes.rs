//! The session history of a tab as bytes. A page gives it back when it ends,
//! so the reader checks everything that the window later relies on.
use super::{Entry, Stack, BYTE_ALLOWANCE};
#[cfg(test)]
use super::{Data, StateGraph, StateNode, StateNodeKind, StateText, StateValue};
use crate::navigation::Location;
#[cfg(test)]
use crate::http::Request;
use crate::wire::{wire, Broken, Input, Wire};
#[cfg(test)]
use crate::wire::{check, Pick};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

wire!(struct Entry { scroll_restoration, location, scroll, request, document, data });

/// The bytes that the entries keep, if a history with this limit can have them.
fn payload<'a>(mut entries: impl Iterator<Item = &'a Entry>, len: usize, limit: usize) -> Option<usize> {
    let payload = entries.try_fold(0usize, |sum, entry| sum.checked_add(entry.payload_bytes().ok()?))?;
    let whole = len.checked_mul(size_of::<Entry>())?.checked_add(payload)?;
    (whole <= limit && limit <= BYTE_ALLOWANCE).then_some(payload)
}

/// What a page has changed in its history since it told the window.
#[derive(Default)]
pub(super) struct News { told: u64, changed: BTreeSet<usize> }

impl News { pub(super) fn add(&mut self, index: usize) { self.changed.insert(index); } }

impl Stack {
    /// For the page: whether the copy of the window is an older one.
    pub(crate) fn has_news(&self) -> bool { self.news.told != self.revision }

    /// Only entries that have changed cross. The window has the others.
    pub(crate) fn write_news(&mut self, out: &mut crate::wire::Output) {
        self.news.told = self.revision;
        let changed: Vec<usize> = std::mem::take(&mut self.news.changed).into_iter().filter(|index| *index < self.entries.len()).collect();
        (self.revision, self.active_entry_revision).write(out);
        (self.index, self.entries.len()).write(out);
        changed.len().write(out);
        for index in changed {
            index.write(out);
            #[cfg(test)]
            if self.entries[index].location.fragment.as_deref() == Some("names-another-site") {
                let mut entry = self.entries[index].clone();
                entry.location.url.as_mut().unwrap().host = "other.test".into();
                entry.write(out);
                continue;
            }
            self.entries[index].write(out);
        }
    }

    /// For the copy of the window. It changes only if everything has a meaning.
    /// The page may name the documents that were opened in it. It leaves the
    /// address of every other entry as it is.
    pub(crate) fn hear_news(&mut self, input: &mut Input<'_>, opened: impl Fn(&Location) -> bool) -> Result<(), Broken> {
        let (revision, active_entry_revision) = <(u64, u64)>::read(input)?;
        let (index, len) = <(usize, usize)>::read(input)?;
        let mut changed = BTreeMap::new();
        for (index, entry) in Vec::<(usize, Entry)>::read(input)? {
            let known = opened(&entry.location) || self.entries.get(index).is_some_and(|own| own.location == entry.location);
            if index >= len || !known || changed.insert(index, entry).is_some() { return Err(Broken::Value); }
        }
        let kept = self.entries.len().min(len);
        // Every entry that the window does not have is there.
        if revision <= self.revision || active_entry_revision > revision || index >= len || changed.range(kept..).count() != len - kept { return Err(Broken::Value); }
        let whole = (0..len).map(|index| changed.get(&index).unwrap_or_else(|| &self.entries[index]));
        let payload = payload(whole, len, self.limit).ok_or(Broken::Value)?;
        self.entries.truncate(len);
        for (index, entry) in changed {
            if index < kept { self.entries[index] = entry } else { self.entries.push(entry) }
        }
        (self.index, self.payload, self.revision, self.active_entry_revision) = (index, payload, revision, active_entry_revision);
        Ok(())
    }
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
        let payload = payload(entries.iter(), entries.len(), limit).ok_or(Broken::Value)?;
        Ok(Self { handover, entries, index, payload, limit, revision, active_entry_revision, news: News { told: revision, changed: BTreeSet::new() } })
    }

    #[cfg(test)]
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

#[cfg(test)]
fn copy(request: &Request) -> Request {
    let mut bytes = crate::wire::Output::new();
    request.write(&mut bytes);
    Request::read(&mut Input::new(&bytes)).unwrap()
}

#[cfg(test)]
fn entry(document: u64, data: Data) -> Entry {
    Entry { scroll_restoration: Default::default(), location: Location::home(), scroll: 3, request: Request::Get, document, data }
}

#[cfg(test)]
fn two() -> Stack {
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(entry(1, Data::String("first".into())), false).unwrap();
    stack.update(entry(2, Data::Number(2.0)), false).unwrap();
    stack
}

#[cfg(test)]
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

/// What the window has after it heard everything from the page.
#[cfg(test)]
fn follow(page: &mut Stack, window: &mut Stack) -> usize {
    let mut bytes = crate::wire::Output::new();
    assert!(page.has_news());
    page.write_news(&mut bytes);
    assert!(!page.has_news());
    let mut input = Input::new(&bytes);
    window.hear_news(&mut input, |_| true).unwrap();
    input.end().unwrap();
    assert_eq!(whole(window), whole(page));
    // Each side counts the room that its own texts take.
    assert_eq!(window.payload, window.entries.iter().map(|entry| entry.payload_bytes().unwrap()).sum::<usize>());
    bytes.len()
}

#[cfg(test)]
fn whole(stack: &Stack) -> Vec<u8> {
    let mut bytes = crate::wire::Output::new();
    stack.write(&mut bytes);
    bytes.to_vec()
}

#[test]
fn the_copy_of_the_window_follows_every_change_of_the_page() {
    let mut pick = Pick::default();
    for _ in 0..200 {
        let mut window = Stack::any(&mut pick);
        let mut page = Stack::read(&mut Input::new(&whole(&window))).unwrap();
        assert!(!page.has_news());
        for _ in 0..12 {
            // Several changes can go in one message.
            for _ in 0..1 + pick.below(3) {
                let (len, scroll) = (page.len(), pick.below(900) as i32);
                match pick.below(7) {
                    // A new document takes over, after the page before it was scrolled.
                    6 if len > 0 => {
                        let next = entry(pick.below(3) as u64, Data::Null);
                        let change = page.prepare(next, pick.below(2) == 0).unwrap().preserve_scroll(page.index(), scroll);
                        let change = if pick.below(2) == 0 { change } else { change.preserve_retiring_mode(Wire::any(&mut pick), false) };
                        page.commit(change).unwrap();
                    }
                    0 | 1 => page.update(entry(pick.below(3) as u64, Data::String(scroll.to_string())), false).unwrap(),
                    2 => page.update(entry(pick.below(3) as u64, Data::String(scroll.to_string())), len > 0).unwrap(),
                    3 if len > 0 => page.traverse_with_scroll(pick.below(len), Some(scroll)).unwrap(),
                    4 if len > 0 => page.set_scroll(scroll).unwrap(),
                    5 if len > 0 => page.retag_document(pick.below(3) as u64, pick.below(3) as u64, &Location::home()).unwrap(),
                    _ => {}
                }
                if len > 0 && pick.below(4) == 0 { page.set_scroll_restoration(Wire::any(&mut pick)).unwrap(); }
            }
            if page.has_news() { follow(&mut page, &mut window); }
        }
    }
}

#[test]
fn only_changed_entries_cross() {
    let mut window = Stack::new(BYTE_ALLOWANCE);
    for index in 0..50 { window.update(entry(index, Data::String("s".repeat(2000))), false).unwrap(); }
    let mut page = Stack::read(&mut Input::new(&whole(&window))).unwrap();
    page.set_scroll(77).unwrap();
    assert!(follow(&mut page, &mut window) < 6000);
}

#[test]
fn news_without_a_meaning_change_nothing() {
    let mut window = Stack::new(BYTE_ALLOWANCE);
    for index in 0..3 { window.update(entry(index, Data::Null), false).unwrap(); }
    let before = whole(&window);
    let revision = window.revision;
    let mut refuses = |head: (u64, u64), place: (usize, usize), changed: Vec<(usize, Entry)>| {
        let mut bytes = crate::wire::Output::new();
        head.write(&mut bytes);
        place.write(&mut bytes);
        changed.write(&mut bytes);
        assert_eq!(window.hear_news(&mut Input::new(&bytes), |_| true), Err(Broken::Value), "{head:?} {place:?}");
        assert_eq!(whole(&window), before);
    };
    let one = |index| vec![(index, entry(9, Data::Null))];
    refuses((revision, revision), (0, 3), one(0));
    refuses((revision + 1, revision + 2), (0, 3), one(0));
    refuses((revision + 1, revision), (3, 3), one(0));
    refuses((revision + 1, revision), (0, 0), vec![]);
    refuses((revision + 1, revision), (0, 3), one(3));
    refuses((revision + 1, revision), (0, 5), one(3));
    refuses((revision + 1, revision), (0, usize::MAX), one(3));
    refuses((revision + 1, revision), (0, 3), vec![(1, entry(9, Data::Null)), (1, entry(9, Data::Null))]);
    let large = |index| (index, entry(9, Data::String("x".repeat(BYTE_ALLOWANCE / 2))));
    refuses((revision + 1, revision), (0, 3), vec![large(0), large(2)]);
    // The allowance is that of the history, not of the message.
    window.limit = 3 * size_of::<Entry>() + 10_000;
    let before = whole(&window);
    let mut bytes = crate::wire::Output::new();
    ((revision + 1, revision), (0usize, 3usize)).write(&mut bytes);
    vec![(0usize, entry(9, Data::String("x".repeat(10_001))))].write(&mut bytes);
    assert_eq!(window.hear_news(&mut Input::new(&bytes), |_| true), Err(Broken::Value));
    assert_eq!(whole(&window), before);
}

#[test]
fn a_page_changes_known_entries_and_adds_only_opened_documents() {
    let mut window = Stack::new(BYTE_ALLOWANCE);
    for index in 0..3 { window.update(entry(index, Data::Null), false).unwrap(); }
    let revision = window.revision;
    let news = |len: usize, index: usize, entry: Entry| {
        let mut bytes = crate::wire::Output::new();
        ((revision + 1, revision), (0usize, len)).write(&mut bytes);
        vec![(index, entry)].write(&mut bytes);
        bytes
    };
    let known = window.entries[1].clone();
    let strange = Entry { location: Location { fragment: Some("strange".into()), ..known.location.clone() }, ..known.clone() };
    let opened = |location: &Location| *location == strange.location;
    for (len, index, entry) in [(3, 1, strange.clone()), (4, 3, strange.clone())] {
        assert_eq!(window.hear_news(&mut Input::new(&news(len, index, entry)), |_| false), Err(Broken::Value), "{index}");
    }
    // The window does not know the address at that place.
    assert_eq!(window.hear_news(&mut Input::new(&news(4, 3, known.clone())), |_| false), Err(Broken::Value));
    let mut copy = Stack::read(&mut Input::new(&whole(&window))).unwrap();
    copy.hear_news(&mut Input::new(&news(4, 3, strange.clone())), opened).unwrap();
    assert_eq!(copy.len(), 4);
    window.hear_news(&mut Input::new(&news(3, 1, Entry { scroll: 55, ..known })), |_| false).unwrap();
    assert_eq!(window.entries[1].scroll, 55);
}
