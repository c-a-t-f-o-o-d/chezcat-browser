//! Kerning of a font's old `kern` table, OpenType 1.9.1.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/kern
//!
//! Subtables apply in their order. Those for vertical text and those that
//! move glyphs across the line are not used.
use super::{bytes, i16_at, u16_at, u32_at, Result};
use std::collections::BTreeMap;

const MAX_PAIRS: usize = 262_144;
/// Class tables are searched one by one for each pair of a text.
const MAX_CLASSES: usize = 64;

#[derive(Debug, Default)]
pub(super) struct Kern {
    steps: Vec<Step>,
}

#[derive(Debug)]
enum Step {
    /// Neighboring subtables with pairs, as one sorted list.
    Pairs(Vec<(u32, Change)>),
    Classes { rule: Rule, table: Vec<u8> },
}

#[derive(Clone, Copy, Debug)]
enum Rule {
    Add,
    AtLeast,
    Replace,
}

/// What some subtables do to a value: something is added, and then the value
/// is raised to a minimum. Without the first part it is the minimum itself.
#[derive(Clone, Copy, Debug)]
struct Change {
    add: Option<i32>,
    minimum: Option<i32>,
}

impl Change {
    const NONE: Self = Self { add: Some(0), minimum: None };

    fn then(self, rule: Rule, value: i16) -> Self {
        let value = i32::from(value);
        match rule {
            Rule::Add => Self { add: self.add.map(|add| add.saturating_add(value)), minimum: self.minimum.map(|least| least.saturating_add(value)) },
            Rule::AtLeast => Self { minimum: Some(self.minimum.map_or(value, |least| least.max(value))), ..self },
            Rule::Replace => Self { add: None, minimum: Some(value) },
        }
    }

    fn apply(self, value: i32) -> i32 {
        let sum = self.add.map(|add| value.saturating_add(add));
        sum.max(self.minimum).unwrap_or(value)
    }
}

pub(super) fn read(data: &[u8]) -> Result<Kern> {
    let mut kern = Kern::default();
    // Another table of this name has a version of 32 bits, 1.0.
    if u16_at(data, 0)? != 0 {
        return Ok(kern);
    }
    let count = usize::from(u16_at(data, 2)?);
    // Each of these u16-counted subtables must advance through at least six
    // admitted bytes. The separate aggregate-pair budget still bounds storage.
    let mut at = 4;
    let (mut total, mut classes) = (0, 0);
    let mut pairs = BTreeMap::<u32, Change>::new();
    for _ in 0..count {
        let mut len = usize::from(u16_at(data, at + 2)?);
        let flags = u16_at(data, at + 4)?;
        let format = flags >> 8;
        if format == 0 {
            let expected = 14 + usize::from(u16_at(data, at + 6)?) * 6;
            // Some static Open Sans releases contain more pairs than fit in the
            // original 16-bit format-0 length field. Accept only that exact
            // wraparound; the full computed range must still fit the kern table.
            if expected > usize::from(u16::MAX) && expected & 0xffff == len {
                len = expected;
            }
        }
        if len < 6 {
            return Err("Invalid kerning subtable length.".into());
        }
        let table = bytes(data, at, len)?;
        at += len;
        // Only horizontal text, and only movement along the line.
        if flags & 5 != 1 {
            continue;
        }
        let rule = if flags & 8 != 0 { Rule::Replace } else if flags & 2 != 0 { Rule::AtLeast } else { Rule::Add };
        if format == 0 {
            let count = usize::from(u16_at(table, 6)?);
            total += count;
            if total > MAX_PAIRS {
                return Err("Kerning pairs exceed their limit.".into());
            }
            let mut previous = None;
            for record in bytes(table, 14, count * 6)?.as_chunks::<6>().0 {
                let key = u32_at(record, 0)?;
                if previous.is_some_and(|last| last >= key) {
                    return Err("Unsorted kerning pairs.".into());
                }
                previous = Some(key);
                let change = pairs.entry(key).or_insert(Change::NONE);
                *change = change.then(rule, i16_at(record, 4)?);
            }
        } else if format == 2 {
            classes += 1;
            if classes > MAX_CLASSES {
                return Err("Kerning classes exceed their limit.".into());
            }
            for side in [8, 10] {
                let list = usize::from(u16_at(table, side)?);
                bytes(table, list + 4, 2 * usize::from(u16_at(table, list + 2)?))?;
            }
            bytes(table, usize::from(u16_at(table, 12)?), 2)?;
            kern.keep(&mut pairs);
            kern.steps.push(Step::Classes { rule, table: table.to_vec() });
        }
    }
    kern.keep(&mut pairs);
    Ok(kern)
}

impl Kern {
    fn keep(&mut self, pairs: &mut BTreeMap<u32, Change>) {
        if !pairs.is_empty() {
            self.steps.push(Step::Pairs(std::mem::take(pairs).into_iter().collect()));
        }
    }

    /// How far the second glyph moves, in units of the font.
    pub(super) fn value(&self, left: u16, right: u16) -> i32 {
        let key = u32::from(left) << 16 | u32::from(right);
        self.steps.iter().fold(0, |value, step| match step {
            Step::Pairs(pairs) => pairs.binary_search_by_key(&key, |pair| pair.0).map_or(value, |index| pairs[index].1.apply(value)),
            Step::Classes { rule, table } => Change::NONE.then(*rule, class_value(table, left, right).unwrap_or(0)).apply(value),
        })
    }

    #[cfg(test)]
    pub(super) fn pairs(&self) -> Vec<(u32, i32)> {
        self.steps.iter().flat_map(|step| match step {
            Step::Pairs(pairs) => pairs.iter().map(|(key, change)| (*key, change.apply(0))).collect(),
            Step::Classes { .. } => Vec::new(),
        }).collect()
    }
}

/// The classes are places already: the left one is that of a row in the
/// subtable, and the right one that of a value in the row. Glyphs outside of
/// the lists have class 0.
fn class_value(table: &[u8], left: u16, right: u16) -> Option<i16> {
    let class = |side: usize, glyph: u16| -> Option<usize> {
        let list = usize::from(u16_at(table, side).ok()?);
        let index = glyph.checked_sub(u16_at(table, list).ok()?).filter(|index| Ok(*index) < u16_at(table, list + 2))?;
        u16_at(table, list + 4 + 2 * usize::from(index)).ok().map(usize::from)
    };
    let values = usize::from(u16_at(table, 12).ok()?);
    let row = class(8, left).unwrap_or(values);
    let at = row + class(10, right).unwrap_or(0);
    if at < values { return None; }
    i16_at(table, at).ok()
}

#[cfg(test)]
#[path = "font_kern_tests.rs"]
mod tests;
