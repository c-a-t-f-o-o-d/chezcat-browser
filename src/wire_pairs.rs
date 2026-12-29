//! The table of the large values that cross once, for messages between threads
//! of this process. Only test builds let those cross as bytes. A page process
//! has its own end of a line, in `wire_halves.rs`.
//!
//! Their bytes come with a number of the line, and the other side makes a copy
//! of its own. While both sides have theirs, the number is enough, and each
//! side always gets the same value back. The bytes come again as long as nobody
//! has read them: whoever reads them then finds the copy that is there.
use super::{Any, Arc, Broken, Input, Output, Side, Wire};
use std::any::TypeId;
use std::collections::BTreeMap;
use std::sync::{Mutex, Weak};

/// One table has both halves of a pair here, and a side forgets its half by
/// dropping the value.
pub(super) struct Pair { pub(super) side: Side, kind: TypeId, sent: Weak<dyn Any + Send + Sync>, copy: Option<Weak<dyn Any + Send + Sync>> }

/// Where a value is, on which line. The weak owner in its pair keeps the
/// address, so it stands for one value only.
pub(super) type Place = (Side, TypeId, usize);

pub(super) struct Pairs { last: u64, pub(super) open: BTreeMap<u64, Pair>, pub(super) places: BTreeMap<Place, u64>, pub(super) room: usize }

pub(super) static PAIRS: Mutex<Pairs> = Mutex::new(Pairs { last: 0, open: BTreeMap::new(), places: BTreeMap::new(), room: 64 });

fn address(value: &Weak<dyn Any + Send + Sync>) -> usize { value.as_ptr() as *const () as usize }

impl Pairs {
    /// A pair ends with the value that was sent. While that is there, a message
    /// that names it can be on its way.
    pub(super) fn clean(&mut self) {
        if self.open.len() < self.room { return; }
        self.open.retain(|_, pair| pair.sent.strong_count() > 0);
        let open = &self.open;
        self.places.retain(|_, number| open.contains_key(number));
        self.room = (self.open.len() * 2).max(64);
    }
}

const YOURS: u8 = 1;
const MINE: u8 = 2;

/// Writes the number of a value if the other side has it, and gives the number
/// for its bytes otherwise.
pub(super) fn name<T: Wire + Any + Send + Sync>(side: Side, value: &Arc<T>, out: &mut Output) -> Option<u64> {
    let kind = TypeId::of::<T>();
    let mut number = 0;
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
            return None;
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
    Some(number)
}

/// The copy that this side has of a value whose bytes came.
pub(super) fn arrived<T: Wire + Any + Send + Sync>(input: &Input<'_>, number: u64, value: Arc<T>) -> Result<Arc<T>, Broken> {
    let kind = TypeId::of::<T>();
    let side = input.side().ok_or(Broken::Value)?;
    let own: Weak<dyn Any + Send + Sync> = Arc::downgrade(&(value.clone() as Arc<dyn Any + Send + Sync>));
    let place = (side, kind, address(&own));
    let mut pairs = PAIRS.lock().unwrap();
    let pair = pairs.open.get_mut(&number).filter(|pair| pair.side == side && pair.kind == kind).ok_or(Broken::Value)?;
    if let Some(known) = pair.copy.as_ref().and_then(Weak::upgrade) { return known.downcast().map_err(|_| Broken::Value); }
    // The address of a copy that has gone can be used again.
    if let Some(gone) = pair.copy.replace(own) { pairs.places.remove(&(side, kind, address(&gone))); }
    pairs.places.insert(place, number);
    Ok(value)
}

/// The value with a number, which has to belong to this line.
pub(super) fn named<T: Wire + Any + Send + Sync>(input: &Input<'_>, way: u8, number: u64) -> Result<Arc<T>, Broken> {
    let kind = TypeId::of::<T>();
    let pairs = PAIRS.lock().unwrap();
    let pair = pairs.open.get(&number).filter(|pair| Some(pair.side) == input.side() && pair.kind == kind).ok_or(Broken::Value)?;
    let known = match way { YOURS => pair.sent.upgrade(), MINE => pair.copy.as_ref().and_then(Weak::upgrade), _ => None };
    known.and_then(|value| value.downcast().ok()).ok_or(Broken::Value)
}
