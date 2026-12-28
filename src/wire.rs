//! Messages as bytes. The page side of a tab is meant to run in a process of
//! its own, where only bytes can cross. Until then only tests use this: they
//! let the messages cross as bytes, so a value that depends on shared memory
//! fails there.
//!
//! `wire!` names every field and every variant of a type. A field that is
//! missing in it does not compile. The bytes have no names and no version:
//! both sides are always the same program.
//!
//! The reader trusts nothing. Bytes that no writer makes give an error.

use crate::loader::numbered::Side;
use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Why bytes are not a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Broken {
    /// They end before the message does.
    Short,
    /// They go on after the message.
    Long,
    /// A number, a letter or a choice has no meaning at its place.
    Value,
}

/// A value that can be written to bytes and read back.
pub(crate) trait Wire: Sized {
    fn write(&self, out: &mut Output);
    fn read(input: &mut Input<'_>) -> Result<Self, Broken>;
    /// Any value of the type, for tests of the round trip.
    fn any(pick: &mut Pick) -> Self;

    /// Many values after each other, without their count. Numbers do it at once.
    fn write_list(list: &[Self], out: &mut Output) { for value in list { value.write(out); } }
    fn read_list(count: usize, input: &mut Input<'_>) -> Result<Vec<Self>, Broken> {
        let mut list = Vec::new();
        for _ in 0..count { list.push(Self::read(input)?); }
        // Some limits count the room that a list has.
        list.shrink_to_fit();
        Ok(list)
    }

    /// A value with several owners. The other side gets a copy of its own,
    /// except for the types of `by_number!`.
    fn write_shared(value: &Arc<Self>, out: &mut Output) { value.as_ref().write(out); }
    fn read_shared(input: &mut Input<'_>) -> Result<Arc<Self>, Broken> { Self::read(input).map(Arc::new) }
    fn any_shared(pick: &mut Pick) -> Arc<Self> { Arc::new(Self::any(pick)) }
}

/// What the other side gets of a value that names no record.
pub(crate) fn across<T: Wire>(value: T) -> T {
    let mut bytes = Output::new();
    value.write(&mut bytes);
    read_whole(bytes, T::read)
}

/// What the other side gets of a value on a line of this page side.
pub(crate) fn across_line<T: Wire>(side: Side, value: T) -> T {
    let mut bytes = Output::of(side);
    value.write(&mut bytes);
    read_whole(bytes, T::read)
}

/// Read a message that this program has written.
pub(crate) fn read_whole<T>(mut bytes: Output, from: impl FnOnce(&mut Input<'_>) -> Result<T, Broken>) -> T {
    let mut input = Input { side: bytes.side, ..Input::new(&bytes) };
    let message = from(&mut input).expect("a page message can be read");
    input.end().expect("a page message is read whole");
    // It can hold a password.
    crate::password_store::erase_vec(&mut bytes);
    message
}

/// The bytes of a message that is being written.
pub(crate) struct Output {
    bytes: Vec<u8>,
    /// The page side of the line, for the values that stay known on it.
    side: Option<Side>,
    /// What this message names or brings, so that it is there when it is read.
    kept: Vec<Arc<dyn Any + Send + Sync>>,
    brought: HashSet<u64>,
}

impl Output {
    pub(crate) fn new() -> Self { Self { bytes: Vec::new(), side: None, kept: Vec::new(), brought: HashSet::new() } }
    /// A message on a line of this page side.
    pub(crate) fn of(side: Side) -> Self { Self { side: Some(side), ..Self::new() } }
}

impl std::ops::Deref for Output { type Target = Vec<u8>; fn deref(&self) -> &Vec<u8> { &self.bytes } }
impl std::ops::DerefMut for Output { fn deref_mut(&mut self) -> &mut Vec<u8> { &mut self.bytes } }

/// Large values that never change, such as decoded pictures and sounds, cross
/// once. Their bytes come with a number of the line, and the other side makes a
/// copy of its own. While both sides have theirs, the number is enough, and
/// each side always gets the same value back. The bytes come again as long as
/// nobody has read them: whoever reads them then finds the copy that is there.
///
/// Two processes each have their half of a pair. Here one table has both, and
/// a side forgets its half by dropping the value.
struct Pair { side: Side, kind: TypeId, sent: Weak<dyn Any + Send + Sync>, copy: Option<Weak<dyn Any + Send + Sync>> }

/// Where a value is, on which line. The weak owner in its pair keeps the
/// address, so it stands for one value only.
type Place = (Side, TypeId, usize);

struct Pairs { last: u64, open: BTreeMap<u64, Pair>, places: BTreeMap<Place, u64>, room: usize }

static PAIRS: Mutex<Pairs> = Mutex::new(Pairs { last: 0, open: BTreeMap::new(), places: BTreeMap::new(), room: 64 });

fn address(value: &Weak<dyn Any + Send + Sync>) -> usize { value.as_ptr() as *const () as usize }

impl Pairs {
    /// A pair ends with the value that was sent. While that is there, a message
    /// that names it can be on its way.
    fn clean(&mut self) {
        if self.open.len() < self.room { return; }
        self.open.retain(|_, pair| pair.sent.strong_count() > 0);
        let open = &self.open;
        self.places.retain(|_, number| open.contains_key(number));
        self.room = (self.open.len() * 2).max(64);
    }
}

const BROUGHT: u8 = 0;
const YOURS: u8 = 1;
const MINE: u8 = 2;

/// Writes the bytes of a value, or its number if the other side has it.
pub(crate) fn write_once<T: Wire + Any + Send + Sync>(value: &Arc<T>, out: &mut Output) {
    let kind = TypeId::of::<T>();
    let mut number = 0;
    if let Some(side) = out.side {
        let own: Weak<dyn Any + Send + Sync> = Arc::downgrade(&(value.clone() as Arc<dyn Any + Send + Sync>));
        let place = (side, kind, address(&own));
        let mut pairs = PAIRS.lock().unwrap();
        if let Some(&known) = pairs.places.get(&place) {
            let pair = &pairs.open[&known];
            let mine = address(&pair.sent) == place.2;
            let other = if mine { pair.copy.as_ref().and_then(Weak::upgrade) } else { pair.sent.upgrade() };
            // The bytes can stand further ahead in this message.
            if other.is_some() || mine && out.brought.contains(&known) {
                drop(pairs);
                out.kept.extend(other);
                (if mine { MINE } else { YOURS }, known).write(out);
                return;
            }
            if mine { number = known; }
        }
        if number == 0 {
            pairs.clean();
            pairs.last += 1;
            number = pairs.last;
            pairs.open.insert(number, Pair { side, kind, sent: own, copy: None });
            pairs.places.insert(place, number);
        }
        drop(pairs);
        out.brought.insert(number);
        out.kept.push(value.clone());
    }
    (BROUGHT, number).write(out);
    value.as_ref().write(out);
}

/// Reads what `write_once` has written. A number has to belong to this line.
pub(crate) fn read_once<T: Wire + Any + Send + Sync>(input: &mut Input<'_>) -> Result<Arc<T>, Broken> {
    let (way, number) = <(u8, u64)>::read(input)?;
    let kind = TypeId::of::<T>();
    if way == BROUGHT {
        let value = Arc::new(T::read(input)?);
        if number != 0 {
            let side = input.side.ok_or(Broken::Value)?;
            let own: Weak<dyn Any + Send + Sync> = Arc::downgrade(&(value.clone() as Arc<dyn Any + Send + Sync>));
            let place = (side, kind, address(&own));
            let mut pairs = PAIRS.lock().unwrap();
            let pair = pairs.open.get_mut(&number).filter(|pair| pair.side == side && pair.kind == kind).ok_or(Broken::Value)?;
            if let Some(known) = pair.copy.as_ref().and_then(Weak::upgrade) { return known.downcast().map_err(|_| Broken::Value); }
            // The address of a copy that has gone can be used again.
            if let Some(gone) = pair.copy.replace(own) { pairs.places.remove(&(side, kind, address(&gone))); }
            pairs.places.insert(place, number);
        }
        return Ok(value);
    }
    let pairs = PAIRS.lock().unwrap();
    let pair = pairs.open.get(&number).filter(|pair| Some(pair.side) == input.side && pair.kind == kind).ok_or(Broken::Value)?;
    let known = match way { YOURS => pair.sent.upgrade(), MINE => pair.copy.as_ref().and_then(Weak::upgrade), _ => None };
    known.and_then(|value| value.downcast().ok()).ok_or(Broken::Value)
}

/// A type whose shared values cross once, with its fields. The reader refuses
/// a value for which the condition after `if` is not true. The fields after
/// `apart` stay with their side.
macro_rules! once {
    ($type:ident { $($field:ident),* $(,)? } $(apart { $($apart:ident),* })? $(if |$value:ident| $holds:expr)?) => {
        impl $crate::wire::Wire for $type {
            fn write(&self, out: &mut $crate::wire::Output) { let Self { $($field),* $($(, $apart: _)*)? } = self; $($crate::wire::Wire::write($field, out);)* }
            fn read(input: &mut $crate::wire::Input<'_>) -> std::result::Result<Self, $crate::wire::Broken> {
                let read = Self { $($field: $crate::wire::Wire::read(input)?,)* $($($apart: Default::default(),)*)? };
                $(let $value = &read; if !$holds { return Err($crate::wire::Broken::Value); })?
                Ok(read)
            }
            $crate::wire::once!(@any [$($field),*] [$($($apart),*)?] $($value)?);
            $crate::wire::once!(@shared);
        }
    };
    (@shared) => {
        fn write_shared(value: &std::sync::Arc<Self>, out: &mut $crate::wire::Output) { $crate::wire::write_once(value, out); }
        fn read_shared(input: &mut $crate::wire::Input<'_>) -> std::result::Result<std::sync::Arc<Self>, $crate::wire::Broken> { $crate::wire::read_once(input) }
    };
    (@any [$($field:ident),*] [$($apart:ident),*]) => {
        fn any(pick: &mut $crate::wire::Pick) -> Self { Self { $($field: $crate::wire::Wire::any(pick),)* $($apart: Default::default(),)* } }
    };
    // Any fields together would seldom hold.
    (@any [$($field:ident),*] [$($apart:ident),*] $value:ident) => { fn any(pick: &mut $crate::wire::Pick) -> Self { Self::sample(pick) } };
}
pub(crate) use once;

/// What has no bytes yet, and what only test builds have in a message. Both
/// sides look it up here while somebody has it.
/// The weak owner keeps the address, so it stands for one value only.
struct Shared { open: BTreeMap<(TypeId, usize), Weak<dyn Any + Send + Sync>>, room: usize }

static SHARED: Mutex<Shared> = Mutex::new(Shared { open: BTreeMap::new(), room: 64 });

pub(crate) fn write_number<T: Any + Send + Sync>(value: &Arc<T>, out: &mut Output) {
    let number = Arc::as_ptr(value) as usize;
    let mut shared = SHARED.lock().unwrap();
    if shared.open.len() >= shared.room {
        shared.open.retain(|_, value| value.strong_count() > 0);
        shared.room = (shared.open.len() * 2).max(64);
    }
    let known: Weak<T> = Arc::downgrade(value);
    shared.open.insert((TypeId::of::<T>(), number), known);
    drop(shared);
    number.write(out);
}

pub(crate) fn read_number<T: Any + Send + Sync>(input: &mut Input<'_>) -> Result<Arc<T>, Broken> {
    let number = usize::read(input)?;
    let known = SHARED.lock().unwrap().open.get(&(TypeId::of::<T>(), number)).and_then(Weak::upgrade);
    known.and_then(|value| value.downcast().ok()).ok_or(Broken::Value)
}

/// Types whose shared values cross by number, with a value for the tests. With
/// its fields, a value that has only one owner crosses like others.
macro_rules! by_number {
    ($type:ident { $($field:ident),* }, $sample:expr) => {
        $crate::wire::by_number!(@impl $type, $sample, {
            fn write(&self, out: &mut $crate::wire::Output) { $crate::wire::wire!(@write self, out, Self { $($field),* }); }
            fn read(input: &mut $crate::wire::Input<'_>) -> Result<Self, $crate::wire::Broken> {
                Ok($crate::wire::wire!(@make ($crate::wire::Wire::read(input)?), Self { $($field),* }))
            }
            fn any(pick: &mut $crate::wire::Pick) -> Self {
                $crate::wire::wire!(@make ($crate::wire::Wire::any(pick)), Self { $($field),* })
            }
        });
    };
    ($type:ident, $sample:expr) => {
        $crate::wire::by_number!(@impl $type, $sample, {
            fn write(&self, _: &mut $crate::wire::Output) { unreachable!("only shared ones cross, by number") }
            fn read(_: &mut $crate::wire::Input<'_>) -> Result<Self, $crate::wire::Broken> { Err($crate::wire::Broken::Value) }
            fn any(_: &mut $crate::wire::Pick) -> Self { $sample }
        });
    };
    (@impl $type:ident, $sample:expr, { $($single:tt)* }) => {
        impl $crate::wire::Wire for $type {
            $($single)*
            fn write_shared(value: &std::sync::Arc<Self>, out: &mut $crate::wire::Output) { $crate::wire::write_number(value, out); }
            fn read_shared(input: &mut $crate::wire::Input<'_>) -> Result<std::sync::Arc<Self>, $crate::wire::Broken> { $crate::wire::read_number(input) }
            fn any_shared(pick: &mut $crate::wire::Pick) -> std::sync::Arc<Self> {
                // Nobody else keeps the values of a test.
                static SAMPLES: std::sync::OnceLock<[std::sync::Arc<$type>; 2]> = std::sync::OnceLock::new();
                SAMPLES.get_or_init(|| std::array::from_fn(|_| std::sync::Arc::new($sample)))[pick.below(2)].clone()
            }
        }
    };
}
pub(crate) use by_number;

/// Bytes that are not read yet.
pub(crate) struct Input<'a> {
    rest: &'a [u8],
    /// The page side of the line. A number names a record of this side only.
    side: Option<Side>,
    /// How many values of a type that can hold itself are around the next one.
    nested: usize,
}

/// More levels than the browser makes. Without a limit a few bytes for each
/// level would fill the stack of the reader.
const MAX_NESTED: usize = 16;

impl<'a> Input<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self { Self { rest: bytes, side: None, nested: 0 } }
    /// Bytes that come from this page side, or go to it.
    pub(crate) fn of(side: Side, bytes: &'a [u8]) -> Self { Self { side: Some(side), ..Self::new(bytes) } }
    pub(crate) fn side(&self) -> Option<Side> { self.side }

    pub(crate) fn take(&mut self, count: usize) -> Result<&'a [u8], Broken> {
        let (taken, rest) = self.rest.split_at_checked(count).ok_or(Broken::Short)?;
        self.rest = rest;
        Ok(taken)
    }

    /// Reads a value that can hold others of its type.
    pub(crate) fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Broken>) -> Result<T, Broken> {
        if self.nested >= MAX_NESTED { return Err(Broken::Value); }
        self.nested += 1;
        let value = read(self);
        self.nested -= 1;
        value
    }

    pub(crate) fn end(self) -> Result<(), Broken> {
        if self.rest.is_empty() { Ok(()) } else { Err(Broken::Long) }
    }

    /// A list takes room only for entries that the rest of the bytes can hold.
    fn count(&mut self) -> Result<usize, Broken> {
        let count = usize::read(self)?;
        if count > self.rest.len() { Err(Broken::Short) } else { Ok(count) }
    }
}

/// Choices for generated values. The same choices come in every run.
#[derive(Default)]
pub(crate) struct Pick {
    state: u64,
    /// Which variants of which type were chosen, of how many.
    seen: std::collections::BTreeMap<&'static str, (usize, std::collections::BTreeSet<usize>)>,
    nested: usize,
}

impl Pick {
    pub(crate) fn number(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// A value inside of another one of its type. The second level has none.
    pub(crate) fn nested<T: Default>(&mut self, any: impl FnOnce(&mut Self) -> T) -> T {
        if self.nested >= 1 { return T::default(); }
        self.nested += 1;
        let value = any(self);
        self.nested -= 1;
        value
    }

    pub(crate) fn below(&mut self, count: usize) -> usize { (self.number() % count as u64) as usize }

    pub(crate) fn variant<T>(&mut self, count: usize) -> usize {
        let any = self.below(count);
        let seen = &mut self.seen.entry(std::any::type_name::<T>()).or_insert((count, Default::default())).1;
        // One that is still missing comes first.
        let chosen = (0..count).find(|variant| !seen.contains(variant)).unwrap_or(any);
        seen.insert(chosen);
        chosen
    }

    /// Types with a variant that was never chosen.
    pub(crate) fn unseen(&self) -> Vec<&'static str> {
        self.seen.iter().filter(|(_, (count, seen))| seen.len() < *count).map(|(name, _)| *name).collect()
    }
}

/// Writes a type field by field, and an enum with the number of its variant first.
macro_rules! wire {
    (struct $type:ident $(<$life:lifetime>)? { $($field:ident),* $(,)? }) => { $crate::wire::wire!(@struct [] $type$(<$life>)?, { $($field),* }); };
    (struct $type:ident $(<$life:lifetime>)? ( $($field:ident),* $(,)? )) => { $crate::wire::wire!(@struct [] $type$(<$life>)?, ( $($field),* )); };
    (struct $type:ident <$context:ident> { $($field:ident),* $(,)? }) => {
        $crate::wire::wire!(@struct [<$context: $crate::wire::Wire>] $type<$context>, { $($field),* });
    };
    // Fields that stay on their side. The other side gets their defaults.
    (struct $type:ident $(<$context:ident>)? { $($field:ident),* $(,)? } apart { $($apart:ident),* $(,)? }) => {
        impl$(<$context: $crate::wire::Wire>)? $crate::wire::Wire for $type$(<$context>)? {
            fn write(&self, out: &mut $crate::wire::Output) {
                let Self { $($field),*, $($apart: _),* } = self;
                $($crate::wire::Wire::write($field, out);)*
            }
            fn read(input: &mut $crate::wire::Input<'_>) -> Result<Self, $crate::wire::Broken> {
                $(let $field = $crate::wire::Wire::read(input)?;)*
                Ok(Self { $($field),*, $($apart: Default::default()),* })
            }
            fn any(pick: &mut $crate::wire::Pick) -> Self {
                $(let $field = $crate::wire::Wire::any(pick);)*
                Self { $($field),*, $($apart: Default::default()),* }
            }
        }
    };
    (@struct [$($context:tt)*] $type:ty, $fields:tt) => {
        impl $($context)* $crate::wire::Wire for $type {
            fn write(&self, out: &mut $crate::wire::Output) { $crate::wire::wire!(@write self, out, Self $fields); }
            fn read(input: &mut $crate::wire::Input<'_>) -> Result<Self, $crate::wire::Broken> {
                Ok($crate::wire::wire!(@make ($crate::wire::Wire::read(input)?), Self $fields))
            }
            fn any(pick: &mut $crate::wire::Pick) -> Self {
                $crate::wire::wire!(@make ($crate::wire::Wire::any(pick)), Self $fields)
            }
        }
    };
    (@write $value:expr, $out:ident, Self { $($field:ident),* }) => {
        let Self { $($field),* } = $value;
        $($crate::wire::Wire::write($field, $out);)*
    };
    (@write $value:expr, $out:ident, Self ( $($field:ident),* )) => {
        let Self($($field),*) = $value;
        $($crate::wire::Wire::write($field, $out);)*
    };
    (@make $source:tt, Self { $($field:ident),* }) => {{ $(let $field = $source;)* Self { $($field),* } }};
    (@make $source:tt, Self ( $($field:ident),* )) => {{ $(let $field = $source;)* Self($($field),*) }};
    // All variants of an enum.
    (enum $type:ident $(<$life:lifetime>)? { $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),* $(,)? }) => {
        impl $crate::wire::Wire for $type$(<$life>)? {
            fn write(&self, out: &mut $crate::wire::Output) {
                let mut tag = 0u8;
                $($crate::wire::wire!(@arm self, out, tag, Self::$variant $(($($part),*))? $({$($field),*})?);)*
                unreachable!("every variant is written, {tag} are known");
            }
            $crate::wire::wire!(@read $($variant $(($($part),*))? $({$($field),*})?),*);
        }
        // A variant that is not named above does not compile.
        const _: fn(&$type$(<$life>)?) = |value| match value { $($type::$variant { .. } => {})* };
    };
    // The variants of a message that have a byte form so far.
    (some of $type:ident <$context:ident> { $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),* $(,)? }) => {
        impl<$context: $crate::wire::Wire> $type<$context> { $crate::wire::wire!(@some $($variant $(($($part),*))? $({$($field),*})?),*); }
    };
    (some of $type:ident { $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),* $(,)? }) => {
        impl $type { $crate::wire::wire!(@some $($variant $(($($part),*))? $({$($field),*})?),*); }
    };
    (@some $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),*) => {
        /// Whether this variant has a byte form. Only then it writes something.
        pub(super) fn write_some(&self, out: &mut $crate::wire::Output) -> bool {
            let mut tag = 0u8;
            $($crate::wire::wire!(@arm self, out, tag, true, Self::$variant $(($($part),*))? $({$($field),*})?);)*
            let _ = tag;
            false
        }
        $crate::wire::wire!(@read_as pub(super), read_some, any_some, $($variant $(($($part),*))? $({$($field),*})?),*);
    };
    (@arm $value:ident, $out:ident, $tag:ident, $($end:literal,)? Self::$variant:ident $(($($part:ident),*))? $({$($field:ident),*})?) => {
        #[allow(irrefutable_let_patterns)]
        if let Self::$variant $(($($part),*))? $({$($field),*})? = $value {
            $crate::wire::Wire::write(&$tag, $out);
            $($($crate::wire::Wire::write($part, $out);)*)?
            $($($crate::wire::Wire::write($field, $out);)*)?
            return $($end)?;
        }
        $tag += 1;
    };
    (@read $($variants:tt)*) => { $crate::wire::wire!(@read_as , read, any, $($variants)*); };
    (@read_as $visible:vis, $read:ident, $any:ident, $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),*) => {
        #[allow(unused_assignments)]
        $visible fn $read(input: &mut $crate::wire::Input<'_>) -> Result<Self, $crate::wire::Broken> {
            let chosen: u8 = $crate::wire::Wire::read(input)?;
            let mut tag = 0u8;
            $(if chosen == tag {
                $($(let $part = $crate::wire::Wire::read(input)?;)*)?
                $($(let $field = $crate::wire::Wire::read(input)?;)*)?
                return Ok(Self::$variant $(($($part),*))? $({$($field),*})?);
            }
            tag += 1;)*
            Err($crate::wire::Broken::Value)
        }
        #[allow(unused_assignments)]
        $visible fn $any(pick: &mut $crate::wire::Pick) -> Self {
            let chosen = pick.variant::<Self>([$(stringify!($variant)),*].len());
            let mut tag = 0;
            $(if chosen == tag {
                $($(let $part = $crate::wire::Wire::any(pick);)*)?
                $($(let $field = $crate::wire::Wire::any(pick);)*)?
                return Self::$variant $(($($part),*))? $({$($field),*})?;
            }
            tag += 1;)*
            unreachable!("a variant is chosen below their count")
        }
    };
}
pub(crate) use wire;

macro_rules! numbers {
    ($($type:ident)*) => { $(impl Wire for $type {
        fn write(&self, out: &mut Output) { out.extend_from_slice(&self.to_le_bytes()); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
            let bytes = input.take(size_of::<Self>())?;
            Ok(Self::from_le_bytes(bytes.try_into().map_err(|_| Broken::Short)?))
        }
        fn any(pick: &mut Pick) -> Self {
            // The ends of the range are as likely as the middle.
            match pick.below(4) { 0 => Self::MIN, 1 => Self::MAX, _ => pick.number() as Self }
        }
        fn write_list(list: &[Self], out: &mut Output) {
            // The pixels of a frame are many. One copy takes them all.
            #[cfg(target_endian = "little")]
            // SAFETY: every bit of an integer is set, and a byte has no alignment.
            out.extend_from_slice(unsafe { list.align_to::<u8>() }.1);
            #[cfg(target_endian = "big")]
            out.extend(list.iter().flat_map(|number| number.to_le_bytes()));
        }
        fn read_list(count: usize, input: &mut Input<'_>) -> Result<Vec<Self>, Broken> {
            let bytes = input.take(count.checked_mul(size_of::<Self>()).ok_or(Broken::Short)?)?;
            #[cfg(target_endian = "little")]
            {
                let mut list = vec![0; count];
                // SAFETY: any bytes are an integer. No byte is before or after the integers.
                unsafe { list.align_to_mut::<u8>() }.1.copy_from_slice(bytes);
                Ok(list)
            }
            #[cfg(target_endian = "big")]
            Ok(bytes.chunks_exact(size_of::<Self>()).map(|number| Self::from_le_bytes(number.try_into().unwrap())).collect())
        }
    })* };
}
numbers!(u8 u16 u32 u64 i16 i32 i64);

impl Wire for usize {
    fn write(&self, out: &mut Output) { (*self as u64).write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { u64::read(input)?.try_into().map_err(|_| Broken::Value) }
    fn any(pick: &mut Pick) -> Self { u64::any(pick) as usize }
}

/// Times of the clock before 1970 are possible too.
impl Wire for std::time::SystemTime {
    fn write(&self, out: &mut Output) {
        match self.duration_since(Self::UNIX_EPOCH) { Ok(after) => (false, after).write(out), Err(before) => (true, before.duration()).write(out) }
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (before, distance): (bool, Duration) = Wire::read(input)?;
        // One time has one form.
        if before && distance.is_zero() { return Err(Broken::Value); }
        if before { Self::UNIX_EPOCH.checked_sub(distance) } else { Self::UNIX_EPOCH.checked_add(distance) }.ok_or(Broken::Value)
    }
    fn any(pick: &mut Pick) -> Self {
        let distance = Duration::from_nanos(100 * (1 + pick.number() % 1_000_000_000_000_000));
        if pick.below(2) == 0 { Self::UNIX_EPOCH + distance } else { Self::UNIX_EPOCH - distance }
    }
}

impl Wire for () {
    fn write(&self, _: &mut Output) {}
    fn read(_: &mut Input<'_>) -> Result<Self, Broken> { Ok(()) }
    fn any(_: &mut Pick) -> Self {}
}

impl Wire for char {
    fn write(&self, out: &mut Output) { u32::from(*self).write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Self::from_u32(u32::read(input)?).ok_or(Broken::Value) }
    fn any(pick: &mut Pick) -> Self { ['a', '\0', 'ä', '𝒳', Self::MAX][pick.below(5)] }
}

/// Words that the program itself chooses from. No other word can be read.
const WORDS: [&str; 33] = [
    "loop", "poster", "autoplay", "loading", "interactive", "complete", "", " ", "\n",
    "Error", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError",
    // The events of a player.
    "loadstart", "abort", "error", "loadedmetadata", "durationchange", "loadeddata", "canplay", "canplaythrough", "play", "playing",
    "waiting", "pause", "seeking", "seeked", "timeupdate", "ended", "emptied",
];

impl Wire for &'static str {
    fn write(&self, out: &mut Output) { (*self).to_owned().write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let word = String::read(input)?;
        WORDS.into_iter().find(|known| *known == word).ok_or(Broken::Value)
    }
    fn any(pick: &mut Pick) -> Self { WORDS[pick.below(WORDS.len())] }
}

impl Wire for bool {
    fn write(&self, out: &mut Output) { u8::from(*self).write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        match u8::read(input)? { 0 => Ok(false), 1 => Ok(true), _ => Err(Broken::Value) }
    }
    fn any(pick: &mut Pick) -> Self { pick.below(2) == 1 }
}

/// Every bit crosses, so the sign of zero and the kind of a NaN stay.
impl Wire for f64 {
    fn write(&self, out: &mut Output) { self.to_bits().write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { u64::read(input).map(Self::from_bits) }
    fn any(pick: &mut Pick) -> Self {
        match pick.below(4) { 0 => -0.0, 1 => Self::NAN, 2 => Self::INFINITY, _ => pick.number() as Self }
    }
}

impl Wire for f32 {
    fn write(&self, out: &mut Output) { self.to_bits().write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { u32::read(input).map(Self::from_bits) }
    fn any(pick: &mut Pick) -> Self { f64::any(pick) as Self }
}

impl Wire for String {
    fn write(&self, out: &mut Output) {
        self.len().write(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let count = input.count()?;
        std::str::from_utf8(input.take(count)?).map(str::to_owned).map_err(|_| Broken::Value)
    }
    fn any(pick: &mut Pick) -> Self { ["", "a\0b", "äöü €", "𝒳\n\"<"][pick.below(4)].repeat(pick.below(3)) }
}

/// Names of files keep the units of the system, also those that are no text.
impl Wire for PathBuf {
    fn write(&self, out: &mut Output) {
        #[cfg(windows)]
        std::os::windows::ffi::OsStrExt::encode_wide(self.as_os_str()).collect::<Vec<u16>>().write(out);
        #[cfg(not(windows))]
        std::os::unix::ffi::OsStrExt::as_bytes(self.as_os_str()).to_vec().write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        #[cfg(windows)]
        return Vec::<u16>::read(input).map(|units| <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&units).into());
        #[cfg(not(windows))]
        return Vec::<u8>::read(input).map(|bytes| <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes).into());
    }
    fn any(pick: &mut Pick) -> Self {
        #[cfg(windows)]
        if pick.below(4) == 0 { return <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]).into(); }
        String::any(pick).into()
    }
}

/// Times count from one moment that both sides know.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

impl Wire for Duration {
    fn write(&self, out: &mut Output) {
        self.as_secs().write(out);
        self.subsec_nanos().write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (seconds, nanos) = (u64::read(input)?, u32::read(input)?);
        if nanos < 1_000_000_000 { Ok(Self::new(seconds, nanos)) } else { Err(Broken::Value) }
    }
    fn any(pick: &mut Pick) -> Self { Self::new(pick.below(1000) as u64, pick.below(1_000_000_000) as u32) }
}

impl Wire for Instant {
    fn write(&self, out: &mut Output) {
        let epoch = epoch();
        (*self >= epoch).write(out);
        self.checked_duration_since(epoch).unwrap_or_else(|| epoch.duration_since(*self)).write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (after, distance) = (bool::read(input)?, Duration::read(input)?);
        if after { epoch().checked_add(distance) } else { epoch().checked_sub(distance) }.ok_or(Broken::Value)
    }
    fn any(pick: &mut Pick) -> Self {
        let (after, distance) = (bool::any(pick), Duration::any(pick));
        if after { epoch() + distance } else { epoch().checked_sub(distance).unwrap_or(epoch()) }
    }
}

impl<T: Wire> Wire for Option<T> {
    fn write(&self, out: &mut Output) {
        self.is_some().write(out);
        if let Some(value) = self { value.write(out); }
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { if bool::read(input)? { T::read(input).map(Some) } else { Ok(None) } }
    fn any(pick: &mut Pick) -> Self { (pick.below(3) > 0).then(|| T::any(pick)) }
}

impl<T: Wire, E: Wire> Wire for Result<T, E> {
    fn write(&self, out: &mut Output) {
        self.is_ok().write(out);
        match self { Ok(value) => value.write(out), Err(error) => error.write(out) }
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        Ok(if bool::read(input)? { Ok(T::read(input)?) } else { Err(E::read(input)?) })
    }
    fn any(pick: &mut Pick) -> Self { if bool::any(pick) { Ok(T::any(pick)) } else { Err(E::any(pick)) } }
}

impl<T: Wire> Wire for Vec<T> {
    fn write(&self, out: &mut Output) {
        self.len().write(out);
        T::write_list(self, out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let count = input.count()?;
        T::read_list(count, input)
    }
    fn any(pick: &mut Pick) -> Self { (0..pick.below(4)).map(|_| T::any(pick)).collect() }
}

impl<T: Wire> Wire for VecDeque<T> {
    fn write(&self, out: &mut Output) {
        self.len().write(out);
        for value in self { value.write(out); }
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Vec::read(input).map(Into::into) }
    fn any(pick: &mut Pick) -> Self { Vec::any(pick).into() }
}

/// A list that never changes. The other side gets a copy of its own.
impl<T: Wire> Wire for Arc<[T]> {
    fn write(&self, out: &mut Output) {
        self.len().write(out);
        T::write_list(self, out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Vec::read(input).map(Into::into) }
    fn any(pick: &mut Pick) -> Self { Vec::any(pick).into() }
}

impl Wire for Arc<str> {
    fn write(&self, out: &mut Output) { self.as_bytes().len().write(out); out.extend_from_slice(self.as_bytes()); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { String::read(input).map(Into::into) }
    fn any(pick: &mut Pick) -> Self { String::any(pick).into() }
}

impl<T: Wire> Wire for Arc<T> {
    fn write(&self, out: &mut Output) { T::write_shared(self, out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { T::read_shared(input) }
    fn any(pick: &mut Pick) -> Self { T::any_shared(pick) }
}

/// A part of a list. Whoever reads it checks that the list has this part.
impl Wire for std::ops::Range<usize> {
    fn write(&self, out: &mut Output) { (self.start, self.end).write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (start, end) = Wire::read(input)?;
        if start <= end { Ok(start..end) } else { Err(Broken::Value) }
    }
    fn any(pick: &mut Pick) -> Self { let start = pick.below(5); start..start + pick.below(5) }
}

impl Wire for Box<[u8]> {
    fn write(&self, out: &mut Output) { self.len().write(out); out.extend_from_slice(self); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Vec::read(input).map(Into::into) }
    fn any(pick: &mut Pick) -> Self { Vec::any(pick).into() }
}

/// A value that one side keeps for itself crosses with what it is now.
impl<T: Wire + Copy> Wire for Cell<T> {
    fn write(&self, out: &mut Output) { self.get().write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { T::read(input).map(Self::new) }
    fn any(pick: &mut Pick) -> Self { Self::new(T::any(pick)) }
}

/// The other side always has a value of its own.
impl<T: Wire + Clone> Wire for Cow<'_, T> {
    fn write(&self, out: &mut Output) { self.as_ref().write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { T::read(input).map(Self::Owned) }
    fn any(pick: &mut Pick) -> Self { Self::Owned(T::any(pick)) }
}

impl Wire for Cow<'_, [u8]> {
    fn write(&self, out: &mut Output) { self.len().write(out); out.extend_from_slice(self); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Vec::read(input).map(Self::Owned) }
    fn any(pick: &mut Pick) -> Self { Self::Owned(Vec::any(pick)) }
}

impl Wire for Cow<'_, str> {
    fn write(&self, out: &mut Output) { self.len().write(out); out.extend_from_slice(self.as_bytes()); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { String::read(input).map(Self::Owned) }
    fn any(pick: &mut Pick) -> Self { Self::Owned(String::any(pick)) }
}

impl<T: Wire, const COUNT: usize> Wire for [T; COUNT] {
    fn write(&self, out: &mut Output) { T::write_list(self, out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { T::read_list(COUNT, input)?.try_into().map_err(|_| Broken::Short) }
    fn any(pick: &mut Pick) -> Self { std::array::from_fn(|_| T::any(pick)) }
}

/// The entries of a table in the order of the bytes of their keys, so that
/// equal tables have the same form. The values are written in that order too:
/// one can name what another one has brought.
fn write_entries<'a, K: Wire + 'a, V: Wire + 'a>(entries: impl Iterator<Item = (&'a K, &'a V)>, out: &mut Output) {
    let mut entries: Vec<_> = entries.map(|(key, value)| { let mut bytes = Output::new(); key.write(&mut bytes); (bytes.bytes, value) }).collect();
    entries.sort_unstable_by(|one, other| one.0.cmp(&other.0));
    entries.len().write(out);
    for (key, value) in entries { out.extend(key); value.write(out); }
}

impl<T: Wire + Eq + Hash> Wire for HashSet<T> {
    fn write(&self, out: &mut Output) {
        write_entries(self.iter().map(|value| (value, &())), out);
    }
    /// An entry that comes twice is no table.
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let entries = Vec::read(input)?;
        let count = entries.len();
        let table: Self = entries.into_iter().collect();
        if table.len() == count { Ok(table) } else { Err(Broken::Value) }
    }
    fn any(pick: &mut Pick) -> Self { Vec::any(pick).into_iter().collect() }
}

impl<K: Wire + Eq + Hash, V: Wire> Wire for HashMap<K, V> {
    fn write(&self, out: &mut Output) {
        write_entries(self.iter(), out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let entries = Vec::<(K, V)>::read(input)?;
        let count = entries.len();
        let table: Self = entries.into_iter().collect();
        if table.len() == count { Ok(table) } else { Err(Broken::Value) }
    }
    fn any(pick: &mut Pick) -> Self { Vec::<(K, V)>::any(pick).into_iter().collect() }
}

impl<T: Wire> Wire for Box<T> {
    fn write(&self, out: &mut Output) { T::write(self, out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { T::read(input).map(Box::new) }
    fn any(pick: &mut Pick) -> Self { Box::new(T::any(pick)) }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn write(&self, out: &mut Output) { self.0.write(out); self.1.write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Ok((A::read(input)?, B::read(input)?)) }
    fn any(pick: &mut Pick) -> Self { (A::any(pick), B::any(pick)) }
}

impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn write(&self, out: &mut Output) { self.0.write(out); self.1.write(out); self.2.write(out); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Ok((A::read(input)?, B::read(input)?, C::read(input)?)) }
    fn any(pick: &mut Pick) -> Self { (A::any(pick), B::any(pick), C::any(pick)) }
}

/// Checks what every byte form keeps: reading takes exactly what was written
/// and gives the same bytes again, a shorter message is an error, and changed
/// bytes are at most an error.
pub(crate) fn check<T>(value: &T, write: impl Fn(&T, &mut Output), read: impl Fn(&mut Input<'_>) -> Result<T, Broken>) {
    let mut bytes = Output::new();
    write(value, &mut bytes);
    let mut input = Input::of(Side::TEST, &bytes);
    let back = read(&mut input).expect("a written message can be read");
    input.end().expect("reading takes the whole message");
    let mut again = Output::new();
    write(&back, &mut again);
    let mut bytes = std::mem::take(&mut bytes.bytes);
    assert!(bytes == *again, "{} changes on its way", std::any::type_name::<T>());
    // A long message is cut and changed at some 500 places, a short one at all.
    let step = bytes.len() / 500 + 1;
    let places = || (bytes.len() % step..bytes.len()).step_by(step);
    for end in places() {
        assert!(read(&mut Input::of(Side::TEST, &bytes[..end])).is_err(), "{} can be cut", std::any::type_name::<T>());
    }
    for place in places().collect::<Vec<_>>() {
        for wrong in [0xff, bytes[place] ^ 1, bytes[place].wrapping_add(0x7f)] {
            let kept = std::mem::replace(&mut bytes[place], wrong);
            // Without a side, a changed number takes part in no record of another test.
            let _ = read(&mut Input::new(&bytes));
            bytes[place] = kept;
        }
    }
}

mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Named { first: u8, second: String }
    wire!(struct Named { first, second });
    #[derive(Debug, PartialEq)]
    struct Plain(u16, Option<bool>);
    wire!(struct Plain(number, answer));
    #[derive(Debug, PartialEq)]
    enum Choice { Nothing, One(u32), Two(Plain, Vec<Named>), Both { left: i32, right: Result<bool, String> } }
    wire!(enum Choice { Nothing, One(one), Two(plain, list), Both { left, right } });

    fn bytes<T: Wire>(value: &T) -> Vec<u8> { let mut out = Output::new(); value.write(&mut out); out.bytes }
    fn back<T: Wire>(bytes: &[u8]) -> Result<T, Broken> {
        let mut input = Input::new(bytes);
        let value = T::read(&mut input)?;
        input.end().map(|()| value)
    }
    fn same<T: Wire + PartialEq + std::fmt::Debug>(values: impl IntoIterator<Item = T>) {
        for value in values { assert_eq!(back::<T>(&bytes(&value)).as_ref(), Ok(&value)); }
    }

    #[test]
    fn values_come_back_equal() {
        same([0u8, 1, 255]);
        same([0u16, 0x1234, u16::MAX]);
        same([u32::MAX, 7]);
        same([u64::MAX, 1 << 40]);
        same([i32::MIN, -1, i32::MAX]);
        same([i64::MIN, -1, i64::MAX]);
        same([0usize, usize::MAX]);
        same([true, false]);
        same([()]);
        same(['a', '\0', '𝒳', char::MAX]);
        same(WORDS);
        same([VecDeque::from([1u16, 2]), VecDeque::new()]);
        same([Arc::<[u8]>::from([1u8, 2])]);
        same([(1u8, false, "c".to_owned())]);
        same(["".to_owned(), "a\0ä€𝒳".into()]);
        same([PathBuf::new(), PathBuf::from("C:\\ordner\\ä.html")]);
        same([Duration::ZERO, Duration::new(5, 999_999_999)]);
        same([epoch(), epoch() + Duration::new(3, 1), Instant::now()]);
        same([None, Some(3u8)]);
        same([Some(None), Some(Some(epoch())), None]);
        same([Ok(1u8), Err("no".to_owned())]);
        same([vec![], vec![(1u8, "x".to_owned()), (2, "y".into())]]);
        same([Box::new(9u32)]);
        same([Arc::new(9u32)]);
        same([Cell::new(3u8)]);
        same([Cow::<String>::Owned("a".into())]);
        same([1.5f32, -0.0]);
        same([[1u8, 2, 3]]);
        same([i16::MIN, 5]);
        same([HashSet::from([3u8, 1, 2]), HashSet::new()]);
        same([HashMap::from([(2u8, "b".to_owned()), (1, "a".into())]), HashMap::new()]);
        assert_eq!(bytes(&HashSet::from([3u8, 1, 2]))[8..], [1, 2, 3]);
        assert_eq!(back::<HashSet<u8>>(&bytes(&vec![1u8, 1])), Err(Broken::Value));
        assert_eq!(back::<HashMap<u8, u8>>(&bytes(&vec![(1u8, 1u8), (1, 2)])), Err(Broken::Value));
        same([vec![1u32, u32::MAX, 0x0102_0304], vec![]]);
        same([vec![0u8, 255, 3]]);
        assert_eq!(bytes(&vec![0x0102u16, 3])[8..], [2, 1, 3, 0]);
        assert_eq!(back::<Vec<u32>>(&[2, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5]), Err(Broken::Short));
        same([Choice::Nothing, Choice::One(5), Choice::Two(Plain(1, None), vec![Named { first: 1, second: "z".into() }]),
            Choice::Both { left: -4, right: Err("e".into()) }]);
        for number in [0.0, -0.0, f64::NAN, f64::MIN_POSITIVE, f64::NEG_INFINITY] {
            assert_eq!(back::<f64>(&bytes(&number)).unwrap().to_bits(), number.to_bits());
        }
        #[cfg(windows)]
        {
            let odd: PathBuf = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0xd800, 0x41]).into();
            assert!(odd.to_str().is_none());
            same([odd]);
        }
    }

    #[test]
    fn a_shared_value_crosses_by_number_while_somebody_has_it() {
        #[derive(Debug, PartialEq)]
        struct Large { size: u8 }
        by_number!(Large { size }, Large { size: 1 });
        let (one, two) = (Arc::new(Large { size: 1 }), Arc::new(Large { size: 2 }));
        // With one owner it crosses by value.
        assert_eq!(bytes(&*two), [2]);
        same([Large { size: 7 }]);
        let (first, second) = (bytes(&one), bytes(&two));
        assert!(first.len() == 8 && first != second);
        assert!(back::<Arc<Large>>(&first).is_ok_and(|value| Arc::ptr_eq(&value, &one)));
        assert!(back::<Arc<Large>>(&second).is_ok_and(|value| value.size == 2));
        // The number means nothing for another type, or when the value has gone.
        struct Other;
        by_number!(Other, Other);
        assert_eq!(back::<Arc<Other>>(&first).err(), Some(Broken::Value));
        drop(one);
        assert_eq!(back::<Arc<Large>>(&first).err(), Some(Broken::Value));
        // Those that have gone make room for others.
        for size in 0..200 { bytes(&Arc::new(Large { size })); }
        assert!(back::<Arc<Large>>(&second).is_ok());
        let kind = TypeId::of::<Large>();
        assert!(SHARED.lock().unwrap().open.keys().filter(|key| key.0 == kind).count() < 200);
    }

    #[derive(Debug, PartialEq)]
    struct Heavy { rows: u8, cells: Vec<u8> }
    once!(Heavy { rows, cells } if |heavy| usize::from(heavy.rows) == heavy.cells.len());
    impl Heavy {
        fn of(rows: u8) -> Self { Self { rows, cells: (0..rows).collect() } }
        fn sample(pick: &mut Pick) -> Self { Self::of(pick.below(5) as u8) }
    }
    /// What one side writes for a value on its line, and what the other one reads.
    fn sent(side: Side, value: &Arc<Heavy>) -> (usize, Arc<Heavy>) {
        let mut out = Output::of(side);
        value.write(&mut out);
        let length = out.len();
        (length, read_whole(out, Wire::read))
    }

    #[test]
    fn a_large_value_crosses_once_and_each_side_keeps_its_own() {
        let (side, own) = (Side::new(), Arc::new(Heavy::of(40)));
        let (first, copy) = sent(side, &own);
        assert!(first > 40 && copy == own && !Arc::ptr_eq(&copy, &own));
        // After that a number is enough, in both directions.
        let (again, same) = sent(side, &own);
        assert!(again == 9 && Arc::ptr_eq(&same, &copy));
        let (returned, home) = sent(side, &copy);
        assert!(returned == 9 && Arc::ptr_eq(&home, &own));
        // Another line knows nothing of it, and neither does a message without one.
        let (other, stranger) = sent(Side::new(), &own);
        assert!(other == first && stranger == own && !Arc::ptr_eq(&stranger, &copy));
        assert!(bytes(&own).len() == first && back::<Arc<Heavy>>(&bytes(&own)).is_ok_and(|value| value == own));
        // The bytes come again when the other side has let its copy go.
        drop((copy, same));
        let (length, fresh) = sent(side, &own);
        assert!(length == first && fresh == own);
        // What came from the other side stays when the first one goes.
        drop((own, home));
        let (length, new) = sent(side, &fresh);
        assert!(length == first && new == fresh && Arc::ptr_eq(&sent(side, &new).1, &fresh));
    }

    #[test]
    fn a_message_brings_a_value_before_it_names_it() {
        let (one, two) = (Arc::new(Heavy::of(3)), Arc::new(Heavy::of(4)));
        let table: HashMap<u8, Arc<Heavy>> = (0..40).map(|key| (key, if key % 3 == 0 { one.clone() } else { two.clone() })).collect();
        let copy = across_line(Side::new(), table);
        for (key, value) in &copy { assert!(Arc::ptr_eq(value, &copy[&(key % 3).min(1)]), "{key}"); }
        assert_eq!((&copy[&0], &copy[&1]), (&one, &two));
        // Two messages on their way do not wait for each other.
        let side = Side::new();
        let [first, second] = [(); 2].map(|()| { let mut out = Output::of(side); one.write(&mut out); out });
        assert_eq!(first.len(), second.len());
        let second = read_whole(second, <Arc<Heavy> as Wire>::read);
        assert!(second == one && Arc::ptr_eq(&second, &read_whole(first, <Arc<Heavy> as Wire>::read)));
    }

    #[test]
    fn a_number_names_a_value_of_its_line_and_its_type_only() {
        #[derive(Debug)]
        struct Other { rows: u8 }
        once!(Other { rows });
        let (side, value) = (Side::new(), Arc::new(Heavy::of(2)));
        let mut brought = Output::of(side);
        value.write(&mut brought);
        let whole = brought.to_vec();
        let read = |side, bytes: &[u8]| <Arc<Heavy> as Wire>::read(&mut Input::of(side, bytes));
        assert_eq!(read(Side::new(), &whole).err(), Some(Broken::Value));
        assert_eq!(<Arc<Heavy> as Wire>::read(&mut Input::new(&whole)).err(), Some(Broken::Value));
        let copy = read(side, &whole).unwrap();
        assert!(read(side, &whole).is_ok_and(|same| Arc::ptr_eq(&same, &copy)), "two copies of one value");
        let mut named = Output::of(side);
        value.write(&mut named);
        assert!(read(side, &named).is_ok_and(|same| Arc::ptr_eq(&same, &copy)));
        assert_eq!(read(Side::new(), &named).err(), Some(Broken::Value));
        assert_eq!(<Arc<Other> as Wire>::read(&mut Input::of(side, &named)).err(), Some(Broken::Value));
        let mut wrong = named.to_vec();
        for way in [3, 0xff] { wrong[0] = way; assert_eq!(read(side, &wrong).err(), Some(Broken::Value)); }
        // The fields have to fit each other.
        let mut wrong = bytes(&value);
        wrong[9] = 3;
        assert_eq!(back::<Arc<Heavy>>(&wrong).err(), Some(Broken::Value));
        drop(copy);
        let known = named.to_vec();
        drop(named);
        assert_eq!(read(side, &known).err(), Some(Broken::Value));
        let mut pick = Pick::default();
        for _ in 0..20 { check(&Heavy::any_shared(&mut pick), Wire::write, Wire::read); }
    }

    #[test]
    fn pairs_go_with_their_values() {
        let side = Side::new();
        for rows in 0..200 { sent(side, &Arc::new(Heavy::of(rows))); }
        let mut pairs = PAIRS.lock().unwrap();
        // Other tests make room for more.
        pairs.room = 0;
        pairs.clean();
        assert_eq!(pairs.open.values().filter(|pair| pair.side == side).count(), 0);
        assert_eq!(pairs.places.values().filter(|number| !pairs.open.contains_key(number)).count(), 0);
    }

    #[test]
    fn the_form_of_a_message_is_its_fields_in_order() {
        assert_eq!(bytes(&Named { first: 7, second: "ab".into() }), [7, 2, 0, 0, 0, 0, 0, 0, 0, b'a', b'b']);
        assert_eq!(bytes(&Choice::One(0x0102_0304)), [1, 4, 3, 2, 1]);
        assert_eq!(bytes(&Plain(1, Some(true))), [1, 0, 1, 1]);
    }

    #[test]
    fn bytes_that_no_writer_makes_are_refused() {
        assert_eq!(back::<u32>(&[1, 2, 3]), Err(Broken::Short));
        assert_eq!(back::<u8>(&[1, 2]), Err(Broken::Long));
        assert_eq!(back::<bool>(&[2]), Err(Broken::Value));
        assert_eq!(back::<Option<u8>>(&[2, 0]), Err(Broken::Value));
        assert_eq!(back::<Choice>(&[4]), Err(Broken::Value));
        assert_eq!(back::<char>(&bytes(&0xd800u32)), Err(Broken::Value));
        assert_eq!(back::<&'static str>(&bytes(&"other".to_owned())), Err(Broken::Value));
        assert_eq!(back::<String>(&[1, 0, 0, 0, 0, 0, 0, 0, 0xff]), Err(Broken::Value));
        // A length that the message cannot have takes no memory.
        assert_eq!(back::<String>(&bytes(&u64::MAX)), Err(Broken::Short));
        assert_eq!(back::<Vec<u64>>(&bytes(&(1u64 << 40))), Err(Broken::Short));
        let nanos = [bytes(&1u64), bytes(&1_000_000_000u32)].concat();
        assert_eq!(back::<Duration>(&nanos), Err(Broken::Value));
        let far = [vec![1], bytes(&u64::MAX), bytes(&0u32)].concat();
        assert_eq!(back::<Instant>(&far), Err(Broken::Value));
    }

    #[test]
    fn generated_values_reach_every_variant() {
        let mut pick = Pick::default();
        for _ in 0..30 { check(&Choice::any(&mut pick), Wire::write, Wire::read); }
        assert_eq!(pick.unseen(), [""; 0]);
        assert_eq!(pick.seen.len(), 1);
        let mut few = Pick::default();
        Choice::any(&mut few);
        assert_eq!(few.unseen().len(), 1);
    }

    #[test]
    #[should_panic(expected = "can be cut")]
    fn a_form_that_can_be_cut_is_found_in_a_long_message_too() {
        check(&vec![7u8; 5000], |value, out| out.extend(value), |input| Ok(input.take(input.rest.len()).unwrap().to_vec()));
    }

    #[test]
    #[should_panic(expected = "changes on its way")]
    fn a_form_that_loses_something_is_found() {
        check(&5u8, |value, out| value.write(out), |input| u8::read(input).map(|value| value / 2));
    }
}
