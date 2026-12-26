//! Records that a page and its window name by number. A record stays here while
//! its number has an owner, and no number is used twice.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The records of one kind, each with the count of its owners.
pub(crate) struct Records<T> { last: u64, open: BTreeMap<u64, (usize, T)> }

impl<T> Records<T> {
    pub(crate) const fn new() -> Self { Self { last: 0, open: BTreeMap::new() } }

    fn owned(&mut self, number: u64) -> &mut (usize, T) {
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

/// One owner of a record. Two owners are equal if they name the same record.
pub(crate) struct Number<T: Numbered>(u64, PhantomData<fn() -> T>);

impl<T: Numbered> Number<T> {
    pub(crate) fn keep(record: T) -> Self {
        let mut records = open::<T>();
        records.last += 1;
        let number = records.last;
        records.open.insert(number, (1, record));
        Self(number, PhantomData)
    }

    /// The other records of this kind wait meanwhile, so the work has to be short.
    pub(crate) fn with<R>(&self, work: impl FnOnce(&mut T) -> R) -> R { work(&mut open::<T>().owned(self.0).1) }

    pub(crate) fn number(&self) -> u64 { self.0 }
    #[cfg(test)]
    pub(crate) fn is_open(number: u64) -> bool { open::<T>().open.contains_key(&number) }
}

/// Work on a record that somebody else owns. None if it has no owner any more.
pub(crate) fn reach<T: Numbered, R>(number: u64, work: impl FnOnce(&mut T) -> R) -> Option<R> {
    open::<T>().open.get_mut(&number).map(|(_, record)| work(record))
}

impl<T: Numbered> Clone for Number<T> {
    fn clone(&self) -> Self {
        open::<T>().owned(self.0).0 += 1;
        Self(self.0, PhantomData)
    }
}

impl<T: Numbered> Drop for Number<T> {
    fn drop(&mut self) {
        let mut records = open::<T>();
        let owners = &mut records.owned(self.0).0;
        *owners -= 1;
        let left = if *owners == 0 { records.open.remove(&self.0) } else { None };
        // A record can own numbers itself. It goes when the others are free.
        drop(records);
        drop(left);
    }
}

/// Only the number crosses. The reader becomes one more owner of the record.
#[cfg(test)]
impl<T: Numbered> crate::wire::Wire for Number<T> {
    fn write(&self, out: &mut Vec<u8>) { self.0.write(out); }
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        let number = u64::read(input)?;
        let mut records = open::<T>();
        let record = records.open.get_mut(&number).filter(|_| input.owns()).ok_or(crate::wire::Broken::Value)?;
        record.0 += 1;
        Ok(Self(number, PhantomData))
    }
    fn any(_: &mut crate::wire::Pick) -> Self { Self::keep(T::sample()) }
}

impl<T: Numbered> PartialEq for Number<T> {
    fn eq(&self, other: &Self) -> bool { self.0 == other.0 }
}

impl<T: Numbered> Eq for Number<T> {}

impl<T: Numbered> std::fmt::Debug for Number<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "#{}", self.0) }
}
