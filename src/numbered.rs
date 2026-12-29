//! Records that a page and its window name by number. A record stays here while
//! it has its owner, and no number is used twice. Each record belongs to
//! the page side of one tab. Its number opens nothing for another page side.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(test)]
use super::page_process::lines::{Link, RECORDS};

/// The page side of one tab: the threads that read, run and draw its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Side(u64);

impl Side {
    /// Another one than all others.
    pub(crate) fn new() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
    /// The one of generated messages in tests.
    #[cfg(test)]
    pub(crate) const TEST: Self = Self(0);
}

#[cfg(test)]
crate::wire::wire!(struct Side(number));

/// The next number of a row that both sides give. A page process begins its
/// rows after all numbers of its window.
pub(crate) fn next(row: &AtomicU64) -> u64 {
    let number = row.fetch_add(1, Ordering::Relaxed) + 1;
    #[cfg(test)]
    let number = number + crate::loader::page_process::lines::before();
    number
}

impl Default for Side { fn default() -> Self { Self::new() } }

/// The records of one kind, each with its page side.
pub(crate) struct Records<T> { open: BTreeMap<u64, Record<T>> }

struct Record<T> { side: Side, value: T }

impl<T> Records<T> {
    pub(crate) const fn new() -> Self { Self { open: BTreeMap::new() } }

    fn add(&mut self, side: Side, value: T) -> u64 {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let number = next(&LAST);
        self.open.insert(number, Record { side, value });
        number
    }
}

pub(crate) trait Numbered: Send + Sized + 'static {
    fn records() -> &'static Mutex<Records<Self>>;
    /// The way to the records of this page side, if they are in another
    /// process. There is none when that has gone.
    #[cfg(test)]
    fn elsewhere(_side: Side) -> Option<Option<Link>> { None }
    /// A record for tests of the messages that name one of this kind.
    #[cfg(test)]
    fn sample() -> Self { unreachable!("no message names a record of this kind") }
}

fn open<T: Numbered>() -> MutexGuard<'static, Records<T>> {
    T::records().lock().unwrap_or_else(PoisonError::into_inner)
}

/// The only owner of a record, which can be on the other side than the record.
/// A message that names the record takes the ownership along: whoever wrote it
/// owns nothing any more, and whoever reads it does. So no side has to count
/// the owners of the other one.
pub(crate) struct Owned<T: Numbered> { number: u64, side: Side, given: AtomicBool, kind: PhantomData<fn() -> T> }

impl<T: Numbered> Owned<T> {
    pub(crate) fn keep(side: Side, value: T) -> Self { Self::of(side, open::<T>().add(side, value)) }

    fn of(side: Side, number: u64) -> Self { Self { number, side, given: AtomicBool::new(false), kind: PhantomData } }

    pub(crate) fn number(&self) -> u64 { self.number }
    /// The page side that the record belongs to.
    pub(crate) fn side(&self) -> Side { self.side }
}

impl<T: Numbered> std::fmt::Debug for Owned<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "#{}", self.number) }
}

impl<T: Numbered> Drop for Owned<T> {
    fn drop(&mut self) {
        if *self.given.get_mut() { return; }
        #[cfg(test)]
        if let Some(way) = T::elsewhere(self.side) {
            if let Some(way) = way { way.post(RECORDS, |out| crate::wire::Wire::write(&self.number, out)); }
            return;
        }
        let record = open::<T>().open.remove(&self.number);
        // It can own others itself. It goes when the records are free.
        drop(record);
    }
}

/// The owner of a record has gone on the other side.
#[cfg(test)]
pub(crate) fn let_go<T: Numbered>(side: Side, number: u64) {
    let mut records = open::<T>();
    let record = if records.open.get(&number).is_some_and(|record| record.side == side) { records.open.remove(&number) } else { None };
    drop(records);
    drop(record);
}

/// How many records of a page side are here.
#[cfg(test)]
pub(crate) fn count<T: Numbered>(side: Side) -> usize { open::<T>().open.values().filter(|record| record.side == side).count() }

#[cfg(test)]
impl<T: Numbered> crate::wire::Wire for Owned<T> {
    fn write(&self, out: &mut crate::wire::Output) {
        self.given.store(true, Ordering::Relaxed);
        self.number.write(out);
    }
    /// Whether there is a record shows when somebody asks for it.
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        let number = u64::read(input)?;
        let side = input.side().ok_or(crate::wire::Broken::Value)?;
        // Nobody owns a record of another page side.
        if open::<T>().open.get(&number).is_some_and(|record| record.side != side) { return Err(crate::wire::Broken::Value); }
        Ok(Self::of(side, number))
    }
    fn any(_: &mut crate::wire::Pick) -> Self { Self::keep(Side::TEST, T::sample()) }
}

/// Work on a record that somebody else owns. None if it has no owner any more,
/// or if it belongs to another page side.
pub(crate) fn reach<T: Numbered, R>(side: Side, number: u64, work: impl FnOnce(&mut T) -> R) -> Option<R> {
    open::<T>().open.get_mut(&number).filter(|record| record.side == side).map(|record| work(&mut record.value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Broken, Input, Wire};

    struct Note(&'static str);
    impl Numbered for Note {
        fn records() -> &'static Mutex<Records<Self>> {
            static NOTES: Mutex<Records<Note>> = Mutex::new(Records::new());
            &NOTES
        }
        fn sample() -> Self { Self("sample") }
    }

    #[test]
    fn a_number_opens_its_record_for_its_own_page_side_only() {
        let (own, other) = (Side::new(), Side::new());
        assert_ne!(own, other);
        let note = Owned::keep(own, Note("own"));
        assert_eq!(note.side(), own);
        let text = |side| reach(side, note.number(), |note: &mut Note| note.0);
        assert_eq!((text(own), text(other)), (Some("own"), None));
    }

    #[test]
    fn a_message_takes_the_ownership_along() {
        let side = Side::new();
        let there = |number| reach(side, number, |_: &mut Note| ()).is_some();
        let sent = |note: &Owned<Note>| { let mut bytes = crate::wire::Output::new(); note.write(&mut bytes); bytes };
        let own = Owned::keep(side, Note("own"));
        let number = own.number();
        let bytes = sent(&own);
        // The message is on its way, and nobody owns the record here.
        drop(own);
        assert!(there(number));
        let other = Owned::<Note>::read(&mut Input::of(side, &bytes)).unwrap();
        assert_eq!((other.number(), other.side()), (number, side));
        drop(other);
        assert!(!there(number));
        // One that was not sent ends its record itself.
        let left = Owned::keep(side, Note("left"));
        let number = left.number();
        drop(left);
        assert!(!there(number));
        let foreign = Owned::keep(side, Note("foreign"));
        let bytes = sent(&foreign);
        for mut input in [Input::of(Side::new(), &bytes), Input::new(&bytes)] {
            assert_eq!(Owned::<Note>::read(&mut input).err(), Some(Broken::Value));
        }
        assert!(there(foreign.number()));
    }
}
