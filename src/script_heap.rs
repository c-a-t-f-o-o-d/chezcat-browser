//! The slots that hold the script objects of one document.
//!
//! Only this module adds, reuses and discards slots. A freed slot holds a blank
//! object until its next use. A new object can take a freed slot, so its place
//! says nothing about its age. Work that may have to be undone takes a
//! checkpoint instead of remembering the number of slots.
use super::{Object, StringProperties};
use std::{collections::BTreeMap, ops::{Index, IndexMut}};

#[derive(Default)]
pub(super) struct ObjectHeap {
    slots: Vec<Object>,
    /// Objects ever created here. Each object keeps its number.
    created: u64,
    /// How many of them took a freed slot.
    reused: u64,
}

/// Slots whose objects were freed.
#[derive(Default)]
pub(super) struct FreeSlots(Vec<usize>);

/// The state of the heap before objects that may have to be discarded.
#[derive(Clone, Copy)]
pub(super) struct Checkpoint {
    slots: usize,
    created: u64,
    reused: u64,
}

impl ObjectHeap {
    /// Occupied and freed slots.
    pub(super) fn len(&self) -> usize { self.slots.len() }

    pub(super) fn try_reserve(&mut self, count: usize) -> Result<(), std::collections::TryReserveError> {
        self.slots.try_reserve(count)
    }

    /// The object with this handle, unless it was freed.
    pub(super) fn get(&self, id: usize) -> Option<&Object> {
        self.slots.get(id).filter(|object| !object.retired)
    }

    pub(super) fn get_mut(&mut self, id: usize) -> Option<&mut Object> {
        self.slots.get_mut(id).filter(|object| !object.retired)
    }

    /// Two different objects, the first to be changed.
    pub(super) fn pair_mut(&mut self, first: usize, second: usize) -> (&mut Object, &Object) {
        if first < second {
            let (before, after) = self.slots.split_at_mut(second);
            (&mut before[first], &after[0])
        } else {
            let (before, after) = self.slots.split_at_mut(first);
            (&mut after[0], &before[second])
        }
    }

    /// Every slot in order, with the freed ones.
    pub(super) fn iter(&self) -> std::slice::Iter<'_, Object> { self.slots.iter() }

    pub(super) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Object> { self.slots.iter_mut() }

    /// Store a new object, in a freed slot if there is one.
    pub(super) fn insert(&mut self, mut object: Object, free: &mut FreeSlots) -> usize {
        object.serial = self.created;
        self.created += 1;
        while let Some(id) = free.0.pop() {
            // A discarded slot can leave its number behind.
            if let Some(slot) = self.slots.get_mut(id).filter(|slot| slot.retired) {
                *slot = Object { recycled: true, ..object };
                self.reused += 1;
                return id;
            }
        }
        self.slots.push(object);
        self.slots.len() - 1
    }

    /// How many objects were ever created here.
    pub(super) fn created(&self) -> u64 { self.created }

    pub(super) fn checkpoint(&self) -> Checkpoint {
        Checkpoint { slots: self.slots.len(), created: self.created, reused: self.reused }
    }

    pub(super) fn created_since(&self, checkpoint: &Checkpoint) -> bool {
        self.created != checkpoint.created
    }

    /// Whether no object was created after this one.
    pub(super) fn is_newest(&self, id: usize) -> bool { self[id].serial + 1 == self.created }

    /// Discard every object created since the checkpoint. Nothing may refer to
    /// them. The caller restores its own accounting.
    pub(super) fn roll_back(&mut self, checkpoint: &Checkpoint, free: &mut FreeSlots) {
        self.slots.truncate(checkpoint.slots);
        if free.0.last().is_some_and(|&id| id >= checkpoint.slots) {
            free.0.retain(|&id| id < checkpoint.slots);
        }
        if self.reused == checkpoint.reused { return; }
        for id in 0..self.slots.len() {
            if !self.slots[id].retired && self.slots[id].serial >= checkpoint.created { self.free(id, free); }
        }
    }

    /// Discard one object that nothing refers to.
    pub(super) fn discard(&mut self, id: usize, free: &mut FreeSlots) {
        if id + 1 == self.slots.len() && !self.slots[id].recycled { self.slots.pop(); } else { self.free(id, free); }
    }

    fn free(&mut self, id: usize, free: &mut FreeSlots) {
        self.slots[id] = Object { retired: true, ..Object::blank() };
        // Without room for its number the slot is lost, not reused.
        if free.0.try_reserve(1).is_ok() { free.0.push(id); }
    }
}

/// In test builds, use of a freed object fails at once.
impl Index<usize> for ObjectHeap {
    type Output = Object;
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index(&self, id: usize) -> &Object {
        let object = &self.slots[id];
        #[cfg(test)]
        check_use(object, id);
        object
    }
}

impl IndexMut<usize> for ObjectHeap {
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index_mut(&mut self, id: usize) -> &mut Object {
        let object = &mut self.slots[id];
        #[cfg(test)]
        check_use(object, id);
        object
    }
}

#[cfg(test)]
#[track_caller]
fn check_use(object: &Object, id: usize) {
    // The tests of the collector look at the slots it has freed.
    assert!(!object.retired || std::panic::Location::caller().file().ends_with("function_reachability.rs"),
        "Script object {id} was used after it was freed.");
}

impl FreeSlots {
    pub(super) fn len(&self) -> usize { self.0.len() }

    pub(super) fn is_empty(&self) -> bool { self.0.is_empty() }

    #[cfg(test)]
    pub(super) fn contains(&self, id: &usize) -> bool { self.0.contains(id) }

    /// Make room for the slots that a collection is about to free.
    pub(super) fn try_reserve_exact(&mut self, count: usize) -> Result<(), std::collections::TryReserveError> {
        self.0.try_reserve_exact(count)
    }

    /// Record a slot that a collection has blanked and marked as freed.
    pub(super) fn push(&mut self, id: usize) { self.0.push(id); }
}

impl Object {
    /// An object without properties, prototype, realm or native data.
    pub(super) fn blank() -> Self {
        Self {
            retired: false,
            recycled: false,
            realm: None,
            proxy: None,
            date: None,
            url: None,
            headers: None,
            response: None,
            request: None,
            fetch_body_stream: None,
            writable_stream: None,
            stream_strategy: None,
            blob: None,
            media_source: None,
            source_buffer: None,
            file_reader: None,
            form_data: None,
            rect: None,
            dom_exception: None,
            primitive: None,
            promise: None,
            arguments: None,
            binary: None,
            crypto_key: None,
            collection: None,
            iterator: None,
            generator: None,
            text: None,
            properties: StringProperties::new(),
            symbol_properties: BTreeMap::new(),
            length: None,
            length_writable: true,
            extensible: true,
            immutable_prototype: false,
            window_named_properties: false,
            next_order: 0,
            error_name: None,
            error_data: false,
            regexp: None,
            serial: 0,
            prototype: None,
        }
    }
}
