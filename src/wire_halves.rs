//! One end of the line between the window and a page process, for the large
//! values that cross once. The end of the page keeps every value that it got
//! or gave, so the window can name it instead of sending its bytes again. The
//! window keeps none for the other end: when its own value has gone, it says
//! so, and the page lets go too. So the memory of a page process follows what
//! its window has.
//!
//! Only the window names values. What a page process sends comes with all of
//! its bytes, and a name in there has no meaning.
use super::{Broken, Wire};
use std::any::{Any, TypeId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
#[cfg(test)]
use crate::loader::numbered::Side;

pub(crate) type Large = Arc<dyn Any + Send + Sync>;

/// The message that has brought a value, and the place of the value among the
/// ones of this message. An order and its result have the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Name { result: bool, message: u64, place: u64 }
super::wire!(struct Name { result, message, place });

/// What the window has no more: single values, and results that nobody read.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Gone { values: Vec<Name>, results: Vec<u64> }
super::wire!(struct Gone { values, results });

/// A value on this end. Only the page owns it.
enum Known { Kept(Large), Seen(Weak<dyn Any + Send + Sync>) }

impl Known {
    fn there(&self) -> bool { match self { Self::Kept(_) => true, Self::Seen(value) => value.strong_count() > 0 } }
}

/// Where a value of this process is. The entry with its name keeps the address
/// from being used again, so it stands for one value only.
type Place = (TypeId, usize);
fn place(value: &Large) -> Place { ((**value).type_id(), Arc::as_ptr(value) as *const () as usize) }

#[derive(Default)]
struct Table { known: BTreeMap<Name, Known>, places: HashMap<Place, Name>, unread: BTreeSet<u64> }

pub(crate) struct Half {
    window: bool,
    table: Mutex<Table>,
    /// The page side whose records the numbers of its messages name.
    #[cfg(test)]
    side: std::sync::OnceLock<Side>,
}

impl Half {
    pub(crate) fn window() -> Arc<Self> { Arc::new(Self { window: true, table: Mutex::default(), #[cfg(test)] side: Default::default() }) }
    pub(crate) fn page() -> Arc<Self> { Arc::new(Self { window: false, table: Mutex::default(), #[cfg(test)] side: Default::default() }) }

    fn table(&self) -> MutexGuard<'_, Table> { self.table.lock().unwrap_or_else(PoisonError::into_inner) }

    #[cfg(test)]
    pub(crate) fn belongs_to(&self, side: Side) { let _ = self.side.set(side); }

    /// The name under which the other end has this value.
    fn name(&self, value: &Large) -> Option<Name> { if self.window { self.table().places.get(&place(value)).copied() } else { None } }

    fn add(&self, name: Name, value: &Large) {
        let mut table = self.table();
        table.known.insert(name, if self.window { Known::Seen(Arc::downgrade(value)) } else { Known::Kept(value.clone()) });
        // Two messages can bring one value at the same time. Both names are good.
        if self.window { table.places.insert(place(value), name); }
    }

    /// The value that the window names. Only the end of a page keeps any.
    fn named(&self, name: Name) -> Result<Large, Broken> {
        match self.table().known.get(&name) { Some(Known::Kept(value)) => Ok(value.clone()), _ => Err(Broken::Value) }
    }

    /// For the window: the page process has sent a result that nobody reads.
    pub(crate) fn unread(&self, result: u64) { self.table().unread.insert(result); }

    /// For the window: what the page can let go since the last call.
    pub(crate) fn gone(&self) -> Option<Gone> {
        let mut table = self.table();
        let results = std::mem::take(&mut table.unread).into_iter().collect::<Vec<_>>();
        let values = table.known.iter().filter(|(_, known)| !known.there()).map(|(name, _)| *name).collect::<Vec<_>>();
        if values.is_empty() && results.is_empty() { return None; }
        let Table { known, places, .. } = &mut *table;
        // The places go first: their addresses are free without the entries.
        places.retain(|_, name| known[name].there());
        for name in &values { known.remove(name); }
        Some(Gone { values, results })
    }

    /// For the page.
    pub(crate) fn let_go(&self, gone: &Gone) {
        let mut table = self.table();
        let results: BTreeSet<_> = gone.results.iter().collect();
        for name in &gone.values { table.known.remove(name); }
        if !results.is_empty() { table.known.retain(|name, _| !(name.result && results.contains(&name.message))); }
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> usize { self.table().known.len() }
}

/// The place of a message on its line.
#[derive(Clone)]
pub(crate) struct On { half: Arc<Half>, message: u64, result: bool }

impl On {
    /// An order. The files that its page asked for come without a line.
    pub(crate) fn order(half: &Arc<Half>, message: u64) -> Self { Self { half: half.clone(), message, result: false } }
    pub(crate) fn result(half: &Arc<Half>, message: u64) -> Self { Self { half: half.clone(), message, result: true } }

    #[cfg(test)]
    pub(super) fn side(&self) -> Option<Side> { self.half.side.get().copied() }

    fn at(&self, place: usize) -> Name { Name { result: self.result, message: self.message, place: place as u64 } }

    /// The other end gets this message, and with it these values.
    pub(super) fn brought(&self, values: &[Large]) { for (at, value) in values.iter().enumerate() { self.half.add(self.at(at + 1), value); } }

    pub(super) fn name(&self, value: &Large, brought: &[Large]) -> Option<Name> {
        self.half.name(value).or_else(|| {
            // Its bytes can stand further ahead in this message.
            let at = brought.iter().position(|known| place(known) == place(value)).filter(|_| self.half.window)?;
            Some(self.at(at + 1))
        })
    }

    /// Reads the value with this name. It has the number of its place in the message.
    pub(super) fn arrived<T: Wire + Any + Send + Sync>(&self, at: u64, value: &Arc<T>) { self.half.add(self.at(at as usize), &(value.clone() as Large)); }

    pub(super) fn named<T: Wire + Any + Send + Sync>(&self, name: Name) -> Result<Arc<T>, Broken> {
        self.half.named(name)?.downcast().map_err(|_| Broken::Value)
    }
}

#[cfg(test)]
#[path = "wire_halves_tests.rs"]
mod tests;
