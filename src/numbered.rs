//! Records that a page and its window name by number. A record stays here while
//! its number has an owner, and no number is used twice. Each record belongs to
//! the page side of one tab. Its number opens nothing for another page side.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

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

impl Default for Side { fn default() -> Self { Self::new() } }

/// The records of one kind, each with the count of its owners and its page side.
pub(crate) struct Records<T> { last: u64, open: BTreeMap<u64, Record<T>> }

struct Record<T> { owners: usize, side: Side, value: T }

impl<T> Records<T> {
    pub(crate) const fn new() -> Self { Self { last: 0, open: BTreeMap::new() } }

    fn add(&mut self, side: Side, value: T) -> u64 {
        self.last += 1;
        self.open.insert(self.last, Record { owners: 1, side, value });
        self.last
    }

    fn owned(&mut self, number: u64) -> &mut Record<T> {
        self.open.get_mut(&number).expect("a record stays while its number has an owner")
    }
}

pub(crate) trait Numbered: Send + Sized + 'static {
    fn records() -> &'static Mutex<Records<Self>>;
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
        let record = open::<T>().open.remove(&self.number);
        // It can own others itself. It goes when the records are free.
        drop(record);
    }
}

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

/// One owner of a record. Two owners are equal if they name the same record.
pub(crate) struct Number<T: Numbered>(u64, PhantomData<fn() -> T>);

impl<T: Numbered> Number<T> {
    pub(crate) fn keep(side: Side, value: T) -> Self {
        Self(open::<T>().add(side, value), PhantomData)
    }

    /// The other records of this kind wait meanwhile, so the work has to be short.
    pub(crate) fn with<R>(&self, work: impl FnOnce(&mut T) -> R) -> R { work(&mut open::<T>().owned(self.0).value) }

    #[cfg(test)]
    pub(crate) fn number(&self) -> u64 { self.0 }
    /// The page side that the record belongs to.
    #[cfg(test)]
    pub(crate) fn side(&self) -> Side { open::<T>().owned(self.0).side }
    #[cfg(test)]
    pub(crate) fn is_open(number: u64) -> bool { open::<T>().open.contains_key(&number) }
}

/// Work on a record that somebody else owns. None if it has no owner any more,
/// or if it belongs to another page side.
pub(crate) fn reach<T: Numbered, R>(side: Side, number: u64, work: impl FnOnce(&mut T) -> R) -> Option<R> {
    open::<T>().open.get_mut(&number).filter(|record| record.side == side).map(|record| work(&mut record.value))
}

impl<T: Numbered> Clone for Number<T> {
    fn clone(&self) -> Self {
        open::<T>().owned(self.0).owners += 1;
        Self(self.0, PhantomData)
    }
}

impl<T: Numbered> Drop for Number<T> {
    fn drop(&mut self) {
        let mut records = open::<T>();
        let owners = &mut records.owned(self.0).owners;
        *owners -= 1;
        let left = if *owners == 0 { records.open.remove(&self.0) } else { None };
        // A record can own numbers itself. It goes when the others are free.
        drop(records);
        drop(left);
    }
}

/// Only the number crosses. The reader becomes one more owner of the record, if
/// it belongs to the page side of this line.
#[cfg(test)]
impl<T: Numbered> crate::wire::Wire for Number<T> {
    fn write(&self, out: &mut crate::wire::Output) { self.0.write(out); }
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        let number = u64::read(input)?;
        let mut records = open::<T>();
        let record = records.open.get_mut(&number).filter(|record| input.side() == Some(record.side)).ok_or(crate::wire::Broken::Value)?;
        record.owners += 1;
        Ok(Self(number, PhantomData))
    }
    fn any(_: &mut crate::wire::Pick) -> Self { Self::keep(Side::TEST, T::sample()) }
}

impl<T: Numbered> PartialEq for Number<T> {
    fn eq(&self, other: &Self) -> bool { self.0 == other.0 }
}

impl<T: Numbered> Eq for Number<T> {}

impl<T: Numbered> std::fmt::Debug for Number<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "#{}", self.0) }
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
        let note = Number::keep(own, Note("own"));
        assert_eq!(note.side(), own);
        let text = |side| reach(side, note.number(), |note: &mut Note| note.0);
        assert_eq!((text(own), text(other)), (Some("own"), None));
        let mut bytes = crate::wire::Output::new();
        note.write(&mut bytes);
        // A line without a side takes no number at all.
        for mut input in [Input::of(other, &bytes), Input::new(&bytes)] {
            assert_eq!(Number::<Note>::read(&mut input).err(), Some(Broken::Value));
        }
        let copy = Number::<Note>::read(&mut Input::of(own, &bytes)).unwrap();
        let number = note.number();
        drop(note);
        assert_eq!(copy.with(|note| note.0), "own");
        drop(copy);
        // The refused readers have not become owners.
        assert!(!Number::<Note>::is_open(number));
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
