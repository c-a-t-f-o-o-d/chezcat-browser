//! The slots that hold the script objects, functions and scopes of one document.
//!
//! A handle is a slot number with the generation of the slot. Freeing what a
//! slot holds ends its generation, so a handle that was kept too long no longer
//! fits and never reaches what the slot holds next. Such a use is remembered,
//! and the runtime ends the script of the document with a fault.
//!
//! Only this module adds, reuses and discards slots. A new object can take a
//! freed slot, so its place says nothing about its age. Work that may have to be
//! undone takes a checkpoint instead of remembering the number of slots.
use super::{Environment, Function, Object, StringProperties};
use std::{cell::Cell, collections::{BTreeMap, TryReserveError}, ops::{Index, IndexMut}};

const GENERATION_SHIFT: u32 = 32;
const _: () = assert!(usize::BITS == 64, "a handle holds a slot number and a generation");
/// No handle has this generation. A slot that reaches it is not used again.
const LAST_GENERATION: u32 = u32::MAX;

/// The place of a handle in tables that have one entry per slot.
#[inline]
pub(super) const fn slot(handle: usize) -> usize { handle & u32::MAX as usize }

/// Whether a new handle names the slot of an old one, which no longer fits.
#[cfg(test)]
pub(super) const fn reuses_slot(new: usize, old: usize) -> bool { slot(new) == slot(old) && generation(new) > generation(old) }

#[inline]
const fn generation(handle: usize) -> u32 { (handle >> GENERATION_SHIFT) as u32 }

#[inline]
const fn handle(slot: usize, generation: u32) -> usize { slot | (generation as usize) << GENERATION_SHIFT }

/// What a slot holds while nothing uses it.
pub(super) trait Vacant: Sized {
    fn vacant() -> Self;
    /// What the use of an old handle finds, until the script ends.
    fn lost() -> Self { Self::vacant() }
}
impl Vacant for Object { fn vacant() -> Self { Self { retired: true, ..Self::blank() } } }
impl Vacant for Function { fn vacant() -> Self { Self::Vacant } }
impl Vacant for usize { fn vacant() -> Self { usize::MAX } }
impl Vacant for Option<usize> { fn vacant() -> Self { None } }
impl Vacant for Option<String> { fn vacant() -> Self { None } }
impl Vacant for Option<Environment> {
    fn vacant() -> Self { None }
    fn lost() -> Self {
        Some(Environment { next_order: 0, captured: true, arguments: None, invocation: None, parent: None, object: false,
            function_scope: true, catch_parameter: None, bindings: BTreeMap::new() })
    }
}
#[cfg(test)]
impl Vacant for &str { fn vacant() -> Self { "" } }

pub(super) struct Entry<T> { generation: u32, value: T }

/// Values that are reached by handle. An old handle finds `lost`.
pub(super) struct Slots<T> {
    entries: Vec<Entry<T>>,
    /// The generation of an added slot. It is above that of every removed one.
    first_generation: u32,
    stale_use: Cell<bool>,
    lost: Box<T>,
}

impl<T: Vacant> Default for Slots<T> {
    fn default() -> Self {
        Self { entries: Vec::new(), first_generation: 0, stale_use: Cell::new(false), lost: Box::new(T::lost()) }
    }
}

impl<T: Vacant> Slots<T> {
    /// Occupied and freed slots.
    pub(super) fn len(&self) -> usize { self.entries.len() }

    pub(super) fn capacity(&self) -> usize { self.entries.capacity() }

    /// The memory of the slots, for its owner to extend and to account for.
    pub(super) fn storage(&self) -> &Vec<Entry<T>> { &self.entries }

    pub(super) fn storage_mut(&mut self) -> &mut Vec<Entry<T>> { &mut self.entries }

    #[inline]
    pub(super) fn get(&self, id: usize) -> Option<&T> {
        self.entries.get(slot(id)).filter(|entry| entry.generation == generation(id)).map(|entry| &entry.value)
    }

    #[inline]
    pub(super) fn get_mut(&mut self, id: usize) -> Option<&mut T> {
        self.entries.get_mut(slot(id)).filter(|entry| entry.generation == generation(id)).map(|entry| &mut entry.value)
    }

    /// The handle that fits the slot now, also while the slot is vacant.
    pub(super) fn handle_at(&self, slot: usize) -> usize { handle(slot, self.entries[slot].generation) }

    /// Every slot in order, with the vacant ones.
    pub(super) fn iter(&self) -> <&Self as IntoIterator>::IntoIter { self.into_iter() }

    pub(super) fn iter_mut(&mut self) -> <&mut Self as IntoIterator>::IntoIter { self.into_iter() }

    /// Every slot in order with its handle.
    pub(super) fn handles(&self) -> impl Iterator<Item = (usize, &T)> {
        self.entries.iter().enumerate().map(|(slot, entry)| (handle(slot, entry.generation), &entry.value))
    }

    /// The handle that `push` gives next.
    pub(super) fn next_handle(&self) -> usize { handle(self.entries.len(), self.first_generation) }

    /// Add a slot. The memory limits keep the number of slots far below 2^32.
    pub(super) fn push(&mut self, value: T) -> usize {
        debug_assert!(self.first_generation != LAST_GENERATION && self.entries.len() < u32::MAX as usize);
        let id = self.next_handle();
        self.entries.push(Entry { generation: self.first_generation, value });
        id
    }

    /// Drop the value and end its handle. Returns the handle for the next use
    /// of the slot, unless the slot has no generations left.
    pub(super) fn retire(&mut self, id: usize) -> Option<usize> {
        let value = self.index_mut(id);
        *value = T::vacant();
        let entry = self.entries.get_mut(slot(id)).filter(|entry| entry.generation == generation(id))?;
        entry.generation += 1;
        (entry.generation != LAST_GENERATION).then(|| handle(slot(id), entry.generation))
    }

    /// Remove the slot if it is the last one. Slots added later start above its
    /// generation. Without a generation left for them, it stays.
    pub(super) fn remove_last(&mut self, id: usize) -> bool {
        if slot(id) + 1 != self.entries.len() || self.get(id).is_none() { return false; }
        let next = self.first_generation.max(generation(id) + 1);
        if next == LAST_GENERATION { return false; }
        self.first_generation = next;
        self.entries.pop();
        true
    }

    /// The last handle this slot can have.
    #[cfg(test)]
    pub(super) fn exhaust_for_test(&mut self, id: usize) -> usize {
        self.entries[slot(id)].generation = LAST_GENERATION - 1;
        self.handle_at(slot(id))
    }

    /// Whether a handle was used that does not fit its slot.
    pub(super) fn had_stale_use(&self) -> bool { self.stale_use.get() }

    #[cold]
    #[inline(never)]
    #[cfg_attr(test, track_caller)]
    fn refuse(&self, _id: usize) {
        #[cfg(test)]
        assert!(STALE_USE_IS_REPORTED.get(), "Script handle {_id:#x} was used after it was freed.");
        self.stale_use.set(true);
    }
}

#[cfg(test)]
thread_local! {
    /// Tests fail at the use of a stale handle. Set, they get what a page gets.
    pub(super) static STALE_USE_IS_REPORTED: Cell<bool> = const { Cell::new(false) };
}

impl<T: Vacant> Index<usize> for Slots<T> {
    type Output = T;
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index(&self, id: usize) -> &T {
        match self.entries.get(slot(id)) {
            Some(entry) if entry.generation == generation(id) => &entry.value,
            _ => { self.refuse(id); &self.lost }
        }
    }
}

impl<T: Vacant> IndexMut<usize> for Slots<T> {
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index_mut(&mut self, id: usize) -> &mut T {
        if self.entries.get(slot(id)).is_none_or(|entry| entry.generation != generation(id)) {
            self.refuse(id);
            *self.lost = T::lost();
            return &mut self.lost;
        }
        &mut self.entries[slot(id)].value
    }
}

impl<'a, T> IntoIterator for &'a Slots<T> {
    type Item = &'a T;
    type IntoIter = std::iter::Map<std::slice::Iter<'a, Entry<T>>, fn(&'a Entry<T>) -> &'a T>;
    fn into_iter(self) -> Self::IntoIter { self.entries.iter().map(|entry| &entry.value) }
}

impl<'a, T> IntoIterator for &'a mut Slots<T> {
    type Item = &'a mut T;
    type IntoIter = std::iter::Map<std::slice::IterMut<'a, Entry<T>>, fn(&'a mut Entry<T>) -> &'a mut T>;
    fn into_iter(self) -> Self::IntoIter { self.entries.iter_mut().map(|entry| &mut entry.value) }
}

/// The scopes start with the global one, which is never freed.
impl Slots<Option<Environment>> {
    pub(super) fn with_global(global: Environment) -> Self {
        let mut slots = Self::default();
        slots.push(Some(global));
        slots
    }
}

pub(super) struct ObjectHeap {
    slots: Slots<Object>,
    /// Objects ever created here. Each object keeps its number.
    created: u64,
    /// How many of them took a freed slot.
    reused: u64,
    /// What is read for a source object that was freed.
    no_source: Box<Object>,
}

impl Default for ObjectHeap {
    fn default() -> Self {
        Self { slots: Slots::default(), created: 0, reused: 0, no_source: Box::new(Object::vacant()) }
    }
}

/// The next handles of the slots whose objects were freed.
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

    pub(super) fn try_reserve(&mut self, count: usize) -> Result<(), TryReserveError> {
        self.slots.entries.try_reserve(count)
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
        if self.slots.get(second).is_none() {
            self.slots.refuse(second);
            return (&mut self.slots[first], &self.no_source);
        }
        if self.slots.get(first).is_none() {
            return (&mut self.slots[first], &self.no_source);
        }
        let entries = &mut self.slots.entries;
        let (first, second) = (slot(first), slot(second));
        if first < second {
            let (before, after) = entries.split_at_mut(second);
            (&mut before[first].value, &after[0].value)
        } else {
            let (before, after) = entries.split_at_mut(first);
            (&mut after[0].value, &before[second].value)
        }
    }

    /// Every slot in order, with the freed ones.
    pub(super) fn iter(&self) -> <&Slots<Object> as IntoIterator>::IntoIter { self.slots.iter() }

    pub(super) fn iter_mut(&mut self) -> <&mut Slots<Object> as IntoIterator>::IntoIter { self.slots.iter_mut() }

    /// Every slot in order with its handle, also the freed ones.
    pub(super) fn handles(&self) -> impl Iterator<Item = (usize, &Object)> { self.slots.handles() }

    pub(super) fn handle_at(&self, slot: usize) -> usize { self.slots.handle_at(slot) }

    pub(super) fn had_stale_use(&self) -> bool { self.slots.had_stale_use() }

    /// Store a new object, in a freed slot if there is one.
    pub(super) fn insert(&mut self, mut object: Object, free: &mut FreeSlots) -> usize {
        object.serial = self.created;
        self.created += 1;
        while let Some(id) = free.0.pop() {
            // A discarded slot can leave its handle behind.
            if let Some(place) = self.slots.get_mut(id).filter(|place| place.retired) {
                *place = Object { recycled: true, ..object };
                self.reused += 1;
                return id;
            }
        }
        self.slots.push(object)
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
        while self.slots.len() > checkpoint.slots && self.slots.remove_last(self.slots.handle_at(self.slots.len() - 1)) {}
        if free.0.last().is_some_and(|&id| slot(id) >= self.slots.len()) {
            free.0.retain(|&id| slot(id) < self.slots.len());
        }
        if self.reused == checkpoint.reused && self.slots.len() <= checkpoint.slots { return; }
        self.free_all(free, |_, object| object.serial >= checkpoint.created);
    }

    /// Discard one object that nothing refers to.
    pub(super) fn discard(&mut self, id: usize, free: &mut FreeSlots) {
        if self.slots[id].recycled || !self.slots.remove_last(id) { self.free(id, free); }
    }

    /// Free every object that `dead` selects. A collection makes room for their
    /// handles first, so that nothing can fail here. The caller refunds what
    /// they retained.
    pub(super) fn free_all(&mut self, free: &mut FreeSlots, dead: impl Fn(usize, &Object) -> bool) {
        for slot in 0..self.slots.len() {
            let id = self.slots.handle_at(slot);
            let object = &self.slots.entries[slot].value;
            if !object.retired && dead(id, object) { self.free(id, free); }
        }
    }

    fn free(&mut self, id: usize, free: &mut FreeSlots) {
        // Without room for its handle the slot is lost, not reused.
        if let Some(next) = self.slots.retire(id) {
            if free.0.try_reserve(1).is_ok() { free.0.push(next); }
        }
    }
}

impl Index<usize> for ObjectHeap {
    type Output = Object;
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index(&self, id: usize) -> &Object { &self.slots[id] }
}

impl IndexMut<usize> for ObjectHeap {
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn index_mut(&mut self, id: usize) -> &mut Object { &mut self.slots[id] }
}

impl FreeSlots {
    pub(super) fn len(&self) -> usize { self.0.len() }

    pub(super) fn is_empty(&self) -> bool { self.0.is_empty() }

    /// Whether the slot of this handle is free.
    #[cfg(test)]
    pub(super) fn contains(&self, id: &usize) -> bool { self.0.iter().any(|&free| slot(free) == slot(*id)) }

    /// Make room for the slots that a collection is about to free.
    pub(super) fn try_reserve_exact(&mut self, count: usize) -> Result<(), TryReserveError> {
        self.0.try_reserve_exact(count)
    }

    #[cfg(test)]
    pub(super) fn push(&mut self, id: usize) { self.0.push(id); }
}

/// What a collection reached, by handle. An old handle was not reached.
pub(super) struct Marks(Vec<(u32, bool)>);

impl Marks {
    /// No slot of the table is marked.
    pub(super) fn new<T: Vacant>(slots: &Slots<T>) -> Result<Self, TryReserveError> {
        let mut marks = Vec::new();
        marks.try_reserve_exact(slots.len())?;
        marks.extend(slots.entries.iter().map(|entry| (entry.generation, false)));
        Ok(Self(marks))
    }

    pub(super) fn of_objects(objects: &ObjectHeap) -> Result<Self, TryReserveError> { Self::new(&objects.slots) }

    /// The mark of a handle that fits its slot.
    #[inline]
    pub(super) fn get_mut(&mut self, id: usize) -> Option<&mut bool> {
        self.0.get_mut(slot(id)).filter(|mark| mark.0 == generation(id)).map(|mark| &mut mark.1)
    }

    #[inline]
    pub(super) fn get(&self, id: usize) -> Option<bool> {
        self.0.get(slot(id)).filter(|mark| mark.0 == generation(id)).map(|mark| mark.1)
    }
}

impl Index<usize> for Marks {
    type Output = bool;
    #[inline]
    fn index(&self, id: usize) -> &bool { if self.get(id) == Some(true) { &true } else { &false } }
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
            geometry: None,
            xml_serializer: false,
            font_face: None,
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
