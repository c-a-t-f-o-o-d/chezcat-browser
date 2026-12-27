//! OpenType Layout: a font's own rules for replacing glyphs (GSUB) and for
//! placing them (GPOS), with the glyph classes of GDEF.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/chapter2
//!
//! Fonts are data that can be damaged. A rule that cannot be read does not
//! match, and a run that takes too much work keeps what it has so far.
use super::variations;
use crate::text_indic::{Part, Place};

pub(crate) type Tag = [u8; 4];

/// What one run may take: tests of rules, and glyphs that rules add.
const MAX_WORK: usize = 1 << 20;
const MAX_GROWTH: usize = 1024;
const MAX_NESTING: usize = 16;

fn word(data: &[u8], at: usize) -> Option<u16> { data.get(at..)?.first_chunk().map(|two| u16::from_be_bytes(*two)) }
fn signed(data: &[u8], at: usize) -> Option<f32> { word(data, at).map(|value| f32::from(value as i16)) }
fn long(data: &[u8], at: usize) -> Option<usize> { data.get(at..)?.first_chunk().map(|four| u32::from_be_bytes(*four) as usize) }
/// The part of a table that an offset names. Zero means that there is none.
fn part(data: &[u8], at: usize) -> Option<&[u8]> { data.get(usize::from(word(data, at).filter(|offset| *offset != 0)?)..) }
fn far(data: &[u8], at: usize) -> Option<&[u8]> { data.get(long(data, at).filter(|offset| *offset != 0)?..) }
/// A list of 16-bit values, and where it ends.
fn words(data: &[u8], at: usize, count: usize) -> Option<(&[[u8; 2]], usize)> {
    let end = at + 2 * count;
    Some((data.get(at..end)?.as_chunks().0, end))
}
/// A list with its length before it.
fn counted(data: &[u8], at: usize) -> Option<(&[[u8; 2]], usize)> { words(data, at + 2, word(data, at)?.into()) }

/// The place of a glyph in a coverage table.
fn covered(table: &[u8], glyph: u16) -> Option<usize> {
    let count = usize::from(word(table, 2)?);
    match word(table, 0)? {
        1 => words(table, 4, count)?.0.binary_search_by_key(&glyph, |value| u16::from_be_bytes(*value)).ok(),
        2 => {
            let ranges = table.get(4..4 + 6 * count)?.as_chunks::<6>().0;
            let range = ranges.get(ranges.partition_point(|range| u16::from_be_bytes([range[2], range[3]]) < glyph))?;
            let past = glyph.checked_sub(u16::from_be_bytes([range[0], range[1]]))?;
            Some(usize::from(u16::from_be_bytes([range[4], range[5]])) + usize::from(past))
        }
        _ => None,
    }
}

/// The class of a glyph. Glyphs that are not in the table have class 0.
fn class(table: Option<&[u8]>, glyph: u16) -> u16 {
    let find = |table: &[u8]| match word(table, 0)? {
        1 => {
            let at = usize::from(glyph.checked_sub(word(table, 2)?)?);
            if at < usize::from(word(table, 4)?) { word(table, 6 + 2 * at) } else { None }
        }
        2 => {
            let ranges = table.get(4..4 + 6 * usize::from(word(table, 2)?))?.as_chunks::<6>().0;
            let range = ranges.get(ranges.partition_point(|range| u16::from_be_bytes([range[2], range[3]]) < glyph))?;
            (u16::from_be_bytes([range[0], range[1]]) <= glyph).then(|| u16::from_be_bytes([range[4], range[5]]))
        }
        _ => None,
    };
    table.and_then(find).unwrap_or(0)
}

/// How a character without a picture takes part in rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Hidden {
    #[default]
    No,
    /// Rules look through it.
    Clear,
    /// It keeps the characters around it from becoming one glyph.
    Barrier,
}

const BASE: u16 = 1;
const LIGATURE: u16 = 2;
const MARK: u16 = 3;

/// One glyph of a run in reading order. Lengths are in font units, y upward.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Slot {
    pub(crate) glyph: u16,
    /// The first character that the glyph stands for.
    pub(crate) cluster: usize,
    /// Which features apply here. The plan gives each bit its meaning.
    pub(crate) features: u32,
    pub(crate) hidden: Hidden,
    /// Whether the character is a combining mark, for fonts without classes.
    pub(crate) mark: bool,
    /// Whether a rule has made this glyph.
    pub(crate) changed: bool,
    /// The place in a syllable. Rules for forms stay within one syllable.
    pub(crate) part: Part,
    pub(crate) advance: f32,
    /// What the rules add to the width of the glyph whatever stands next to it.
    pub(crate) alone: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// What the rules add to the height of the glyph in vertical text.
    pub(crate) down: f32,
    class: u16,
    /// Glyphs of the same ligature have its number. The ligature has as many
    /// components as glyphs went into it, and a mark belongs to one of them.
    ligature: u32,
    component: u16,
    components: u16,
    /// Not the first one of the glyphs that replaced one glyph.
    later: bool,
    /// The glyph that this one moves with, and whether in both directions.
    attached: Option<(usize, bool)>,
}

/// A lookup, the features that use it, and the glyphs that its rules can start
/// with as bits. Without them every glyph has to be tested.
#[derive(Clone, Debug)]
struct Use {
    lookup: u16,
    bits: u32,
    /// Which one of several glyphs it takes, from 1 on, and whether it takes
    /// the last one if there are fewer.
    choice: u32,
    nearest: bool,
    starts: Option<Vec<u64>>,
}

impl Use {
    fn can_start(&self, slot: &Slot) -> bool {
        slot.features & self.bits != 0 && self.starts.as_ref().is_none_or(|set| {
            set.get(usize::from(slot.glyph >> 6)).is_some_and(|word| word >> (slot.glyph & 63) & 1 != 0)
        })
    }
    /// Whether the feature that brought the lookup is not one that the font
    /// needs for all of its text.
    fn optional(&self) -> bool { self.bits != u32::MAX }
    fn used(&self, run: &[Slot]) -> bool { run.iter().any(|slot| self.can_start(slot)) }
}

/// Lookups in their order.
type Lookups = Vec<Use>;

/// What becomes of the width that a font gives a mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Widths {
    /// It goes away with what the rules have added to it.
    #[default]
    Removed,
    /// It goes away first, and only what the rules add is left.
    Added,
    Kept,
}

/// The rules of a font for one script and language.
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    stages: Vec<Lookups>,
    positions: Lookups,
    pub(crate) widths: Widths,
    /// Whether the font has its own pair kerning for the script.
    pub(crate) kerning: bool,
    /// The weight of each region of a variable font.
    regions: Vec<f64>,
}

impl Plan {
    /// Whether a stage of substitutions has something to do.
    pub(crate) fn count(&self) -> usize { self.stages.len() }
    pub(crate) fn uses(&self, stage: usize) -> bool { self.stages.get(stage).is_some_and(|lookups| !lookups.is_empty()) }
    /// Add the substitutions of another plan for the same font. Features that
    /// a script requires are in the first plan already.
    pub(crate) fn follow(&mut self, mut other: Self) {
        for stage in &mut other.stages { stage.retain(|used| used.bits != u32::MAX); }
        self.stages.append(&mut other.stages);
    }
    /// Whether a feature that replaces glyphs has something to do.
    pub(crate) fn replaces(&self) -> bool { self.stages.iter().flatten().any(Use::optional) }
    /// Whether a feature that places glyphs has something to do.
    pub(crate) fn places(&self) -> bool { self.positions.iter().any(Use::optional) }
    /// Whether such a feature can change the place of a glyph.
    pub(crate) fn moves(&self, slot: &Slot) -> bool { self.positions.iter().any(|used| used.optional() && used.can_start(slot)) }
    pub(crate) fn is_empty(&self) -> bool { self.positions.is_empty() && self.stages.iter().all(Vec::is_empty) }
}

/// The bit of glyphs that change for what stands next to them.
pub(crate) const NEXT: u32 = 1 << 25;

/// A feature and the bits of the slots that it applies to.
pub(crate) type Feature = (Tag, u32);

/// The tables of one font.
#[derive(Clone, Copy, Default)]
pub(crate) struct Tables<'a> {
    pub(crate) definitions: Option<&'a [u8]>,
    pub(crate) substitution: Option<&'a [u8]>,
    pub(crate) positioning: Option<&'a [u8]>,
    /// The values that features have instead of 1.
    pub(crate) values: &'a [(Tag, u32)],
}

/// The record with a tag in a list of tags and offsets.
fn tagged<'a>(table: &'a [u8], at: usize, tag: &Tag) -> Option<&'a [u8]> {
    let count = usize::from(word(table, at)?);
    let records = table.get(at + 2..at + 2 + 6 * count)?.as_chunks::<6>().0;
    let found = records.iter().position(|record| record[..4] == *tag)?;
    part(table, at + 6 + 6 * found)
}

/// The features of a script and language. Every font can have default ones.
fn system<'a>(table: &'a [u8], scripts: &[Tag], languages: &[Tag]) -> Option<&'a [u8]> {
    let list = part(table, 4)?;
    let script = scripts.iter().chain([b"DFLT", b"dflt", b"latn"]).find_map(|tag| tagged(list, 0, tag))?;
    languages.iter().find_map(|tag| tagged(script, 2, tag)).or_else(|| part(script, 0))
}

/// The features that a variable font has at another place on its axes.
fn replaced<'a>(table: &'a [u8], place: &[i16]) -> Option<&'a [u8]> {
    if word(table, 2)? < 1 { return None; }
    let list = far(table, 10)?;
    let count = long(list, 4)?;
    (0..count.min(list.len() / 8)).find_map(|index| {
        let holds = match long(list, 8 + 8 * index)? {
            0 => true,
            offset => {
                let set = list.get(offset..)?;
                (0..usize::from(word(set, 0)?)).all(|at| far(set, 2 + 4 * at).and_then(|condition| {
                    let value = |at| word(condition, at).map(|value| value as i16);
                    let own = place.get(usize::from(word(condition, 2)?)).copied().unwrap_or(0);
                    Some(value(0)? == 1 && value(4)? <= own && own <= value(6)?)
                }).unwrap_or(false))
            }
        };
        holds.then(|| far(list, 12 + 8 * index))
    })?
}

impl<'a> Tables<'a> {
    /// The first of these scripts that the substitutions of the font name.
    pub(crate) fn script(&self, scripts: &[Tag]) -> Option<Tag> {
        let list = part(self.substitution?, 4)?;
        scripts.iter().find(|tag| tagged(list, 0, tag).is_some()).copied()
    }

    /// The languages for which the font has rules of their own.
    pub(crate) fn languages(&self) -> Vec<Tag> {
        let mut out = Vec::new();
        for list in [self.substitution, self.positioning].into_iter().flatten().filter_map(|table| part(table, 4)) {
            for script in (0..usize::from(word(list, 0).unwrap_or(0))).filter_map(|at| part(list, 6 + 6 * at)) {
                let records = script.get(4..).map_or(&[][..], |records| records.as_chunks::<6>().0);
                for record in records.iter().take(word(script, 2).unwrap_or(0).into()) {
                    let tag = [record[0], record[1], record[2], record[3]];
                    if !out.contains(&tag) { out.push(tag); }
                }
            }
        }
        out
    }

    /// The rules for the first of these scripts that the font knows. Features
    /// of one stage work together, and stages follow each other.
    pub(crate) fn plan(&self, scripts: &[Tag], languages: &[Tag], stages: &[Vec<Feature>], positions: &[Feature], place: &[i16]) -> Plan {
        let collect = |table: &[u8], wanted: &[&[Feature]], placing: bool| -> Option<Vec<Lookups>> {
            let system = system(table, scripts, languages)?;
            let list = part(table, 6)?;
            let other = replaced(table, place);
            let mut out = vec![Lookups::new(); wanted.len()];
            let required = word(system, 2)?;
            let own = counted(system, 4)?.0.iter().map(|index| u16::from_be_bytes(*index));
            for index in (required != 0xffff).then_some(required).into_iter().chain(own) {
                let at = 2 + 6 * usize::from(index);
                let Some(tag) = list.get(at..at + 4) else { continue };
                // The required feature applies whatever its name is.
                let stage = wanted.iter().position(|stage| stage.iter().any(|feature| feature.0 == tag));
                let bits = if index == required { u32::MAX } else { stage.map_or(0, |stage| wanted[stage].iter().filter(|feature| feature.0 == tag).fold(0, |bits, feature| bits | feature.1)) };
                if bits == 0 { continue; }
                let value = self.values.iter().rfind(|feature| tag == feature.0).map_or(1, |feature| feature.1.max(1));
                let replacement = other.and_then(|other| (0..usize::from(word(other, 4)?)).find(|at| word(other, 6 + 6 * at) == Some(index)).and_then(|at| far(other, 8 + 6 * at)));
                let Some((lookups, _)) = replacement.or_else(|| part(list, at + 4)).and_then(|feature| counted(feature, 2)) else { continue };
                out[stage.unwrap_or(0)].extend(lookups.iter().map(|lookup| Use { lookup: u16::from_be_bytes(*lookup), bits, choice: value, nearest: tag == b"ssty", starts: None }));
            }
            for lookups in &mut out {
                lookups.sort_unstable_by_key(|used| used.lookup);
                lookups.dedup_by(|next, first| next.lookup == first.lookup && { (first.bits, first.choice, first.nearest) = (first.bits | next.bits, first.choice.max(next.choice), first.nearest | next.nearest); true });
                for used in lookups { used.starts = part(table, 8).and_then(|table| starts(table, used.lookup, placing)); }
            }
            Some(out)
        };
        let stages: Vec<&[Feature]> = stages.iter().map(Vec::as_slice).collect();
        let kerning = self.positioning.and_then(|table| collect(table, &[&[(*b"kern", 1)]], true)).is_some_and(|found| !found[0].is_empty());
        let regions = (!place.is_empty()).then(|| variations::regions(self.store()?, place).ok()).flatten().unwrap_or_default();
        Plan {
            stages: self.substitution.and_then(|table| collect(table, &stages, false)).unwrap_or_default(),
            positions: self.positioning.and_then(|table| collect(table, &[positions], true)).and_then(|mut found| found.pop()).unwrap_or_default(),
            kerning, regions, widths: Widths::Removed,
        }
    }

    fn store(&self) -> Option<&'a [u8]> {
        let table = self.definitions?;
        (word(table, 2)? >= 3).then(|| far(table, 14)).flatten()
    }

    fn work(&self, table: &'a [u8], run: &'a mut Vec<Slot>, rtl: bool, placing: bool, regions: &'a [f64]) -> Work<'a> {
        let definitions = self.definitions;
        let lookups = part(table, 8).unwrap_or(&[]);
        let limit = run.len() * 8 + MAX_GROWTH;
        Work {
            lookups, run, rtl, placing, choice: 1, nearest: false, limit, left: MAX_WORK, edits: Vec::new(), ligatures: 0,
            classes: definitions.and_then(|table| part(table, 4)), attachments: definitions.and_then(|table| part(table, 10)),
            sets: definitions.filter(|table| word(table, 2).is_some_and(|minor| minor >= 2)).and_then(|table| part(table, 12)),
            store: self.store().zip(Some(regions).filter(|regions| !regions.is_empty())),
        }
    }

    /// Replace glyphs by the rules of a plan. `before` runs ahead of each
    /// stage and can choose the features of the glyphs.
    pub(crate) fn substitute(&self, plan: &Plan, run: &mut Vec<Slot>, rtl: bool, mut before: impl FnMut(usize, &mut Vec<Slot>)) {
        for (stage, lookups) in plan.stages.iter().enumerate() {
            before(stage, run);
            let Some(table) = self.substitution.filter(|_| lookups.iter().any(|used| used.used(run))) else { continue };
            let mut work = self.work(table, run, rtl, false, &[]);
            work.ligatures = work.run.iter().map(|slot| slot.ligature).max().unwrap_or(0);
            work.classify();
            for used in lookups { work.everywhere(used); }
        }
    }

    /// Place glyphs that have their own advances. Marks go to the letters that
    /// they belong to and take no space.
    pub(crate) fn position(&self, plan: &Plan, run: &mut Vec<Slot>, rtl: bool) {
        let mut work = self.work(self.positioning.unwrap_or(&[]), run, rtl, true, &plan.regions);
        work.classify();
        let clear = |run: &mut [Slot], when| if plan.widths == when { for slot in run.iter_mut().filter(|slot| slot.class == MARK) { slot.advance = 0.0; } };
        clear(work.run, Widths::Added);
        for used in &plan.positions { work.everywhere(used); }
        clear(work.run, Widths::Removed);
        attach(run, rtl);
    }
}

/// The type of the rules in a lookup, also behind an extension.
fn rule_kind(placing: bool, kind: u16, table: &[u8]) -> u16 {
    if kind == if placing { 9 } else { 7 } { part(table, 6).and_then(|first| word(first, 2)).unwrap_or(0) } else { kind }
}

/// The glyphs that the rules of a lookup can start with, if that is known
/// without much work.
fn starts(lookups: &[u8], index: u16, placing: bool) -> Option<Vec<u64>> {
    let table = part(lookups, 2 + 2 * usize::from(index))?;
    let own = word(table, 0)?;
    let kind = rule_kind(placing, own, table);
    let mut set = Vec::new();
    let mut left = 1usize << 16;
    let mut add = |first: u16, last: u16| {
        let (first, last) = (usize::from(first), usize::from(last));
        if last < first { return Some(()); }
        left = left.checked_sub(1 + (last - first) / 64)?;
        if set.len() <= last / 64 { set.resize(last / 64 + 1, 0u64); }
        for at in first / 64..=last / 64 {
            let low = first.max(at * 64) - at * 64;
            let high = last.min(at * 64 + 63) - at * 64;
            set[at] |= u64::MAX >> (63 - high) & u64::MAX << low;
        }
        Some(())
    };
    for number in 0..usize::from(word(table, 4)?) {
        let mut rules = part(table, 6 + 2 * number)?;
        if kind != own { rules = far(rules, 4)?; }
        let chained = kind == if placing { 8 } else { 6 };
        let context = kind == if placing { 7 } else { 5 };
        let covers = match word(rules, 0)? {
            3 if chained => part(rules, counted(rules, 2)?.1 + 2)?,
            3 if context => part(rules, 6)?,
            _ => part(rules, 2)?,
        };
        let count = usize::from(word(covers, 2)?);
        match word(covers, 0)? {
            1 => for glyph in words(covers, 4, count)?.0 { add(u16::from_be_bytes(*glyph), u16::from_be_bytes(*glyph))?; },
            2 => for range in covers.get(4..4 + 6 * count)?.as_chunks::<6>().0 { add(u16::from_be_bytes([range[0], range[1]]), u16::from_be_bytes([range[2], range[3]]))?; },
            _ => return None,
        }
    }
    Some(set)
}

/// Move glyphs with the ones that they are attached to.
fn attach(run: &mut [Slot], rtl: bool) {
    let mut chain = Vec::new();
    for start in 0..run.len() {
        // From the glyph that is attached to nothing back to this one.
        let mut at = start;
        while let Some((next, _)) = run[at].attached.filter(|next| next.0 < run.len() && !chain.contains(&next.0)) {
            chain.push(at);
            at = next;
        }
        while let Some(at) = chain.pop() {
            let Some((to, both)) = run[at].attached.take() else { continue };
            let (x, y) = (run[to].x, run[to].y);
            run[at].y += y;
            if both {
                let between: f32 = run[to.min(at)..to.max(at)].iter().map(|slot| slot.advance).sum();
                let own: f32 = run[to.min(at) + 1..=to.max(at)].iter().map(|slot| slot.advance).sum();
                run[at].x += x + if rtl { own } else { -between };
            }
        }
    }
}

/// What the numbers of a contextual rule stand for.
#[derive(Clone, Copy)]
enum Sequence<'a> {
    Glyphs,
    /// Class definitions of the glyphs before, in and after the sequence.
    Classes([Option<&'a [u8]>; 3]),
    /// Offsets of coverage tables in this table.
    Covers(&'a [u8]),
}

impl Sequence<'_> {
    fn accepts(&self, place: usize, value: [u8; 2], glyph: u16) -> bool {
        let value = u16::from_be_bytes(value);
        match self {
            Self::Glyphs => value == glyph,
            Self::Classes(tables) => class(tables[place], glyph) == value,
            Self::Covers(table) => table.get(usize::from(value)..).and_then(|table| covered(table, glyph)).is_some(),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Rule<'a> {
    before: &'a [[u8; 2]],
    /// Without the first glyph, whose coverage has been tested.
    input: &'a [[u8; 2]],
    after: &'a [[u8; 2]],
    actions: &'a [[u8; 2]],
}

/// Which glyphs a lookup looks through.
#[derive(Clone, Copy)]
struct Filter<'a> { flags: u16, set: Option<&'a [u8]> }

struct Work<'a> {
    lookups: &'a [u8],
    run: &'a mut Vec<Slot>,
    rtl: bool,
    placing: bool,
    /// Which one of several glyphs the lookup takes.
    choice: u32,
    nearest: bool,
    limit: usize,
    left: usize,
    /// Glyphs that came or went: where, and how many.
    edits: Vec<(usize, isize)>,
    ligatures: u32,
    classes: Option<&'a [u8]>,
    attachments: Option<&'a [u8]>,
    sets: Option<&'a [u8]>,
    store: Option<(&'a [u8], &'a [f64])>,
}

impl<'a> Work<'a> {
    fn classify(&mut self) {
        for at in 0..self.run.len() {
            let slot = &self.run[at];
            if self.classes.is_some() || slot.class == 0 {
                self.run[at].class = self.class_of(slot.glyph, if slot.mark { MARK } else { BASE });
            }
        }
    }

    fn class_of(&self, glyph: u16, otherwise: u16) -> u16 { if self.classes.is_some() { class(self.classes, glyph) } else { otherwise } }

    /// Count a test. A run that takes too many of them is left as it is.
    fn spend(&mut self, amount: usize) -> Option<()> {
        let left = self.left.checked_sub(amount);
        self.left = left.unwrap_or(0);
        left.map(|_| ())
    }

    fn lookup(&self, index: u16) -> Option<(u16, Filter<'a>, &'a [u8])> {
        let at = usize::from(index);
        if at >= usize::from(word(self.lookups, 0)?) { return None; }
        let table = part(self.lookups, 2 + 2 * at)?;
        let flags = word(table, 2)?;
        let set = if flags & 0x10 != 0 {
            let index = usize::from(word(table, 6 + 2 * usize::from(word(table, 4)?))?);
            // A set that does not exist has no marks in it.
            Some(self.sets.filter(|sets| word(sets, 2).is_some_and(|count| index < usize::from(count))).and_then(|sets| far(sets, 4 + 4 * index)).unwrap_or(&[]))
        } else { None };
        Some((word(table, 0)?, Filter { flags, set }, table))
    }

    fn passes(&self, filter: Filter, slot: &Slot) -> bool {
        match slot.class {
            BASE => filter.flags & 2 != 0,
            LIGATURE => filter.flags & 4 != 0,
            MARK => {
                if filter.flags & 8 != 0 { return true; }
                if let Some(set) = filter.set { return covered(set, slot.glyph).is_none(); }
                filter.flags >> 8 != 0 && class(self.attachments, slot.glyph) != filter.flags >> 8
            }
            _ => false,
        }
    }

    /// The next glyph that a lookup sees, if it is the wanted one.
    fn step(&mut self, mut at: usize, forward: bool, filter: Filter, context: bool, wanted: Option<&dyn Fn(u16) -> bool>) -> Option<usize> {
        let syllable = self.run[at].part.syllable;
        loop {
            at = if forward { at + 1 } else { at.checked_sub(1)? };
            if at >= self.run.len() { return None; }
            self.spend(1)?;
            let slot = &self.run[at];
            if !self.placing && slot.part.syllable != syllable { return None; }
            if self.passes(filter, slot) { continue; }
            let accepted = wanted.is_none_or(|wanted| wanted(slot.glyph));
            let clear = slot.hidden == Hidden::Clear || context && slot.hidden == Hidden::Barrier;
            if clear && (wanted.is_none() || !accepted) { continue; }
            return accepted.then_some(at);
        }
    }

    fn everywhere(&mut self, used: &Use) {
        if !used.used(self.run) { return; }
        let (index, bits) = (used.lookup, used.bits);
        (self.choice, self.nearest) = (used.choice, used.nearest);
        let Some((kind, filter, table)) = self.lookup(index) else { return };
        if !self.placing && rule_kind(false, kind, table) == 8 {
            for at in (0..self.run.len()).rev() {
                if used.can_start(&self.run[at]) && !self.passes(filter, &self.run[at]) { self.apply(index, at, bits, 0); }
            }
            return;
        }
        let alone = self.placing && bits != NEXT && rule_kind(true, kind, table) == 1;
        let mut at = 0;
        while at < self.run.len() && self.left > 0 {
            let slot = &self.run[at];
            let before = slot.advance;
            let next = if used.can_start(slot) && !self.passes(filter, slot) { self.apply(index, at, bits, 0) } else { None };
            if alone && next.is_some() { self.run[at].alone += self.run[at].advance - before; }
            self.edits.clear();
            at = next.unwrap_or(at + 1);
        }
    }

    /// Apply the first rule of a lookup that matches here, and give the place
    /// where the lookup goes on.
    fn apply(&mut self, index: u16, at: usize, bits: u32, depth: usize) -> Option<usize> {
        let (kind, filter, table) = self.lookup(index)?;
        let extended = kind == if self.placing { 9 } else { 7 };
        let kind = rule_kind(self.placing, kind, table);
        for number in 0..usize::from(word(table, 4)?) {
            self.spend(1)?;
            let Some(mut rules) = part(table, 6 + 2 * number) else { continue };
            if extended {
                let Some(other) = far(rules, 4) else { continue };
                rules = other;
            }
            let next = match (self.placing, kind) {
                (false, 1) => self.single(rules, at),
                (false, 2) => self.multiple(rules, at),
                (false, 3) => self.alternate(rules, at),
                (false, 4) => self.ligature(rules, at, filter, bits),
                (false, 5) | (true, 7) => self.context(rules, at, filter, bits, depth, false),
                (false, 6) | (true, 8) => self.context(rules, at, filter, bits, depth, true),
                (false, 8) => self.reverse(rules, at, filter),
                (true, 1) => self.adjust(rules, at),
                (true, 2) => self.pair(rules, at, filter, bits),
                (true, 3) => self.cursive(rules, at, filter),
                (true, 4) => self.on_base(rules, at),
                (true, 5) => self.on_ligature(rules, at),
                (true, 6) => self.on_mark(rules, at, filter),
                _ => None,
            };
            if next.is_some() { return next; }
        }
        None
    }

    fn replace(&mut self, at: usize, glyph: u16, otherwise: Option<u16>) {
        let class = self.class_of(glyph, otherwise.unwrap_or(self.run[at].class));
        (self.run[at].glyph, self.run[at].class) = (glyph, class);
        // The glyph has a picture now, also when the character had none.
        (self.run[at].hidden, self.run[at].changed) = (Hidden::No, true);
    }

    fn single(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        let glyph = self.run[at].glyph;
        let place = covered(part(rules, 2)?, glyph)?;
        let new = match word(rules, 0)? {
            1 => glyph.wrapping_add(word(rules, 4)?),
            2 if place < usize::from(word(rules, 4)?) => word(rules, 6 + 2 * place)?,
            _ => return None,
        };
        self.replace(at, new, None);
        Some(at + 1)
    }

    /// The list for a covered glyph in a table with one list for each.
    fn list<'t>(&self, rules: &'t [u8], at: usize) -> Option<&'t [u8]> {
        let place = covered(part(rules, 2)?, self.run[at].glyph)?;
        if word(rules, 0)? != 1 || place >= usize::from(word(rules, 4)?) { return None; }
        part(rules, 6 + 2 * place)
    }

    fn multiple(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        let (glyphs, _) = counted(self.list(rules, at)?, 0)?;
        if self.run.len() + glyphs.len() > self.limit { self.left = 0; return None; }
        let Some((first, rest)) = glyphs.split_first() else {
            self.remove(at);
            return Some(at);
        };
        self.replace(at, u16::from_be_bytes(*first), None);
        let model = Slot { later: true, ..self.run[at].clone() };
        self.run.splice(at + 1..at + 1, rest.iter().map(|_| model.clone()));
        for (index, glyph) in rest.iter().enumerate() { self.replace(at + 1 + index, u16::from_be_bytes(*glyph), None); }
        if !rest.is_empty() { self.edits.push((at + 1, rest.len() as isize)); }
        Some(at + glyphs.len())
    }

    fn remove(&mut self, at: usize) {
        // The characters of the glyph belong to a neighbor now.
        let cluster = self.run.remove(at).cluster;
        if let Some(next) = self.run.get_mut(at).filter(|_| at == 0) { next.cluster = next.cluster.min(cluster); }
        self.edits.push((at, -1));
    }

    fn alternate(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        let (glyphs, _) = counted(self.list(rules, at)?, 0)?;
        // The font has no glyph for a number after its last one.
        let glyph = u16::from_be_bytes(*glyphs.get(self.choice as usize - 1).or(glyphs.last().filter(|_| self.nearest))?);
        self.replace(at, glyph, None);
        Some(at + 1)
    }

    fn ligature(&mut self, rules: &[u8], at: usize, filter: Filter, bits: u32) -> Option<usize> {
        let set = self.list(rules, at)?;
        'rules: for number in 0..usize::from(word(set, 0)?) {
            self.spend(1)?;
            let Some(rule) = part(set, 2 + 2 * number) else { continue };
            let Some((parts, _)) = word(rule, 2).and_then(|count| words(rule, 4, usize::from(count).saturating_sub(1))) else { continue };
            let mut places = vec![at];
            for wanted in parts {
                let wanted = u16::from_be_bytes(*wanted);
                match self.step(places[places.len() - 1], true, filter, false, Some(&|glyph| glyph == wanted)) {
                    Some(next) if self.run[next].features & bits != 0 => places.push(next),
                    _ => continue 'rules,
                }
            }
            return self.join(word(rule, 0)?, &places);
        }
        None
    }

    /// Make one glyph of several. Marks between them remember their part.
    fn join(&mut self, glyph: u16, places: &[usize]) -> Option<usize> {
        let (first, last) = (places[0], *places.last()?);
        // Marks that become one mark stay with the letter that they had.
        let marks = places.iter().all(|&at| self.run[at].class == MARK);
        let cluster = self.run[first..=last].iter().map(|slot| slot.cluster).min()?;
        let old = self.run[last].ligature;
        if !marks {
            self.ligatures += 1;
            let number = self.ligatures;
            let mut parts = 0;
            for at in first..self.run.len() {
                let slot = &mut self.run[at];
                if places.contains(&at) {
                    parts += slot.components.max(1);
                } else if at < last || old != 0 && slot.ligature == old && slot.class == MARK {
                    // Its part is counted from the glyph that was before it.
                    let own = &self.run[places[places.partition_point(|&place| place < at) - 1]];
                    let (own_parts, own_number) = (own.components.max(1), own.ligature);
                    let slot = &mut self.run[at];
                    let within = if slot.ligature != 0 && (slot.ligature == own_number || at > last) { slot.component.clamp(1, own_parts) } else { own_parts };
                    (slot.ligature, slot.component) = (number, parts - own_parts + within);
                } else { break; }
            }
            let slot = &mut self.run[first];
            (slot.ligature, slot.component, slot.components) = (number, 0, parts);
        }
        for slot in &mut self.run[first..=last] { slot.cluster = cluster; }
        // The glyph is the main one if a part of it was.
        let main = places.iter().map(|&at| self.run[at].part).find(|part| part.place == Place::Main);
        self.run[first].part = Part { halant: false, ..main.unwrap_or(self.run[first].part) };
        self.replace(first, glyph, Some(if marks { MARK } else { LIGATURE }));
        for &at in places[1..].iter().rev() {
            self.run.remove(at);
            self.edits.push((at, -1));
        }
        Some(last + 2 - places.len())
    }

    fn reverse(&mut self, rules: &[u8], at: usize, filter: Filter) -> Option<usize> {
        let place = covered(part(rules, 2)?, self.run[at].glyph)?;
        let (before, next) = counted(rules, 4)?;
        let (after, next) = counted(rules, next)?;
        let new = u16::from_be_bytes(*counted(rules, next)?.0.get(place)?);
        if word(rules, 0)? != 1 || !self.around(at, at, before, after, Sequence::Covers(rules), filter) { return None; }
        self.replace(at, new, None);
        Some(at)
    }

    /// Whether the glyphs before and after a sequence are the wanted ones.
    fn around(&mut self, first: usize, last: usize, before: &[[u8; 2]], after: &[[u8; 2]], sequence: Sequence, filter: Filter) -> bool {
        [(0, first, before, false), (2, last, after, true)].into_iter().all(|(place, mut at, values, forward)| values.iter().all(|value| {
            let next = self.step(at, forward, filter, true, Some(&|glyph| sequence.accepts(place, *value, glyph)));
            at = next.unwrap_or(at);
            next.is_some()
        }))
    }

    fn context(&mut self, rules: &[u8], at: usize, filter: Filter, bits: u32, depth: usize, chained: bool) -> Option<usize> {
        let glyph = self.run[at].glyph;
        let format = word(rules, 0)?;
        if format == 3 {
            let mut rule = Rule::default();
            let input;
            if chained {
                let (before, next) = counted(rules, 2)?;
                let (own, next) = counted(rules, next)?;
                let (after, next) = counted(rules, next)?;
                (rule.before, input, rule.after) = (before, own, after);
                rule.actions = words(rules, next + 2, 2 * usize::from(word(rules, next)?))?.0;
            } else {
                let (own, next) = words(rules, 6, word(rules, 2)?.into())?;
                input = own;
                rule.actions = words(rules, next, 2 * usize::from(word(rules, 4)?))?.0;
            }
            let sequence = Sequence::Covers(rules);
            let (first, rest) = input.split_first()?;
            if !sequence.accepts(1, *first, glyph) { return None; }
            rule.input = rest;
            return self.rule(rule, sequence, at, filter, bits, depth);
        }
        let place = covered(part(rules, 2)?, glyph)?;
        let (sequence, sets, set) = match (format, chained) {
            (1, _) => (Sequence::Glyphs, 4, place),
            (2, false) => (Sequence::Classes([None, part(rules, 4), None]), 6, class(part(rules, 4), glyph).into()),
            (2, true) => (Sequence::Classes([part(rules, 4), part(rules, 6), part(rules, 8)]), 10, class(part(rules, 6), glyph).into()),
            _ => return None,
        };
        if set >= usize::from(word(rules, sets)?) { return None; }
        let set = part(rules, sets + 2 + 2 * set)?;
        (0..usize::from(word(set, 0)?)).find_map(|number| {
            self.spend(1)?;
            let data = part(set, 2 + 2 * number)?;
            let mut rule = Rule::default();
            if chained {
                let (before, next) = counted(data, 0)?;
                let (input, next) = words(data, next + 2, usize::from(word(data, next)?).checked_sub(1)?)?;
                let (after, next) = counted(data, next)?;
                rule = Rule { before, input, after, actions: words(data, next + 2, 2 * usize::from(word(data, next)?))?.0 };
            } else {
                let (input, next) = words(data, 4, usize::from(word(data, 0)?).checked_sub(1)?)?;
                (rule.input, rule.actions) = (input, words(data, next, 2 * usize::from(word(data, 2)?))?.0);
            }
            self.rule(rule, sequence, at, filter, bits, depth)
        })
    }

    /// Test one contextual rule and apply the lookups that it names.
    fn rule(&mut self, rule: Rule, sequence: Sequence, at: usize, filter: Filter, bits: u32, depth: usize) -> Option<usize> {
        let mut places = vec![at];
        for value in rule.input {
            let next = self.step(places[places.len() - 1], true, filter, false, Some(&|glyph| sequence.accepts(1, *value, glyph)))?;
            if self.run[next].features & bits == 0 { return None; }
            places.push(next);
        }
        let last = *places.last()?;
        if !self.around(at, last, rule.before, rule.after, sequence, filter) { return None; }
        let mut end = last + 1;
        for action in rule.actions.as_chunks::<2>().0 {
            let Some(&place) = places.get(usize::from(u16::from_be_bytes(action[0]))) else { continue };
            if depth + 1 >= MAX_NESTING { break; }
            let first = self.edits.len();
            let lookup = u16::from_be_bytes(action[1]);
            // The flags of the named lookup count for its own glyphs.
            let Some((_, filter, _)) = self.lookup(lookup) else { continue };
            if place >= self.run.len() || self.passes(filter, &self.run[place]) { continue; }
            self.apply(lookup, place, u32::MAX, depth + 1);
            for &(at, change) in &self.edits[first..] {
                end = end.saturating_add_signed(change).max(at);
                if change < 0 { places.retain(|&place| place != at); }
                for place in places.iter_mut().filter(|place| **place >= at) { *place = place.saturating_add_signed(change); }
                // New glyphs belong to the sequence, after the one they replaced.
                if let Some(index) = usize::try_from(change).ok().and_then(|_| places.iter().position(|&place| place + 1 == at)) {
                    places.splice(index + 1..index + 1, at..at + change as usize);
                }
            }
        }
        Some(end.max(at + usize::from(end > at)))
    }

    /// The change that a device table has for the instance of a variable font.
    fn change(&self, table: &[u8], at: usize) -> f32 {
        let Some((store, regions)) = self.store else { return 0.0 };
        part(table, at).filter(|device| word(device, 4) == Some(0x8000)).and_then(|device| {
            variations::item_delta(store, regions, word(device, 0)?, word(device, 2)?).ok()
        }).unwrap_or(0.0) as f32
    }

    /// Change of x, y, advance and height. Offsets in it start at `table`.
    fn value(&self, table: &[u8], at: usize, format: u16) -> Option<[f32; 4]> {
        let mut out = [0.0; 4];
        let mut at = at;
        for bit in 0..8 {
            if format & 1 << bit == 0 { continue; }
            out[bit & 3] += if bit < 4 { signed(table, at)? } else { self.change(table, at) };
            at += 2;
        }
        Some(out)
    }

    fn add(&mut self, at: usize, [x, y, advance, down]: [f32; 4]) {
        let slot = &mut self.run[at];
        slot.x += x;
        slot.y += y;
        slot.advance += advance;
        slot.down += down;
    }

    fn adjust(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        let place = covered(part(rules, 2)?, self.run[at].glyph)?;
        let format = word(rules, 4)?;
        let start = match word(rules, 0)? {
            1 => 6,
            2 if place < usize::from(word(rules, 6)?) => 8 + 2 * place * format.count_ones() as usize,
            _ => return None,
        };
        self.add(at, self.value(rules, start, format)?);
        Some(at + 1)
    }

    fn pair(&mut self, rules: &[u8], at: usize, filter: Filter, bits: u32) -> Option<usize> {
        let place = covered(part(rules, 2)?, self.run[at].glyph)?;
        let second = self.step(at, true, filter, false, None).filter(|&second| self.run[second].features & bits != 0)?;
        let (left, right) = (self.run[at].glyph, self.run[second].glyph);
        let formats = [word(rules, 4)?, word(rules, 6)?];
        let sizes = formats.map(|format| 2 * format.count_ones() as usize);
        let (table, start) = match word(rules, 0)? {
            1 => {
                if place >= usize::from(word(rules, 8)?) { return None; }
                let set = part(rules, 10 + 2 * place)?;
                let (count, size) = (usize::from(word(set, 0)?), 2 + sizes[0] + sizes[1]);
                let mut range = 0..count;
                while !range.is_empty() {
                    let middle = range.start + range.len() / 2;
                    if word(set, 2 + size * middle)? < right { range.start = middle + 1; } else { range.end = middle; }
                }
                let start = 2 + size * range.start;
                if range.start >= count || word(set, start)? != right { return None; }
                (set, start + 2)
            }
            2 => {
                let (first, next) = (class(part(rules, 8), left), class(part(rules, 10), right));
                let counts = [word(rules, 12)?, word(rules, 14)?];
                if first >= counts[0] || next >= counts[1] { return None; }
                (rules, 16 + (usize::from(first) * usize::from(counts[1]) + usize::from(next)) * (sizes[0] + sizes[1]))
            }
            _ => return None,
        };
        let values = [self.value(table, start, formats[0])?, self.value(table, start + sizes[0], formats[1])?];
        self.add(at, values[0]);
        self.add(second, values[1]);
        Some(second + usize::from(formats[1] != 0))
    }

    /// A point of a glyph that another one is attached to.
    fn anchor(&self, table: &[u8]) -> Option<[f32; 2]> {
        let mut point = [signed(table, 2)?, signed(table, 4)?];
        match word(table, 0)? {
            1 | 2 => {}
            3 => { point[0] += self.change(table, 6); point[1] += self.change(table, 8); }
            _ => return None,
        }
        Some(point)
    }

    /// Join the exit of the glyph before to the entry of this one.
    fn cursive(&mut self, rules: &[u8], at: usize, filter: Filter) -> Option<usize> {
        let record = |glyph: u16, side: usize| {
            let place = covered(part(rules, 2)?, glyph)?;
            if place >= usize::from(word(rules, 4)?) { return None; }
            part(rules, 6 + 4 * place + 2 * side)
        };
        let entry = self.anchor(record(self.run[at].glyph, 0)?)?;
        let before = self.step(at, false, filter, false, None)?;
        let exit = self.anchor(record(self.run[before].glyph, 1)?)?;
        if self.rtl {
            let change = exit[0] + self.run[before].x;
            self.run[before].advance -= change;
            self.run[before].x -= change;
            self.run[at].advance = entry[0] + self.run[at].x;
        } else {
            self.run[before].advance = exit[0] + self.run[before].x;
            let change = entry[0] + self.run[at].x;
            self.run[at].advance -= change;
            self.run[at].x -= change;
        }
        // One flag says which end of the word stays on the line.
        let (child, parent, y) = if filter.flags & 1 != 0 { (before, at, entry[1] - exit[1]) } else { (at, before, exit[1] - entry[1]) };
        if self.run[parent].attached.is_some_and(|attached| attached.0 == child) { self.run[parent].attached = None; }
        self.run[child].attached = Some((parent, false));
        self.run[child].y = y;
        Some(at + 1)
    }

    /// Put a mark where one of its points meets one of the other glyph. The
    /// mark array has the class of each mark and its point.
    fn mark(&mut self, rules: &[u8], at: usize, to: usize, points: &[u8], row: usize) -> Option<usize> {
        let place = covered(part(rules, 2)?, self.run[at].glyph)?;
        let marks = part(rules, 8)?;
        let classes = usize::from(word(rules, 6)?);
        if place >= usize::from(word(marks, 0)?) || row >= usize::from(word(points, 0)?) { return None; }
        let class = usize::from(word(marks, 2 + 4 * place)?);
        if class >= classes { return None; }
        let own = self.anchor(part(marks, 4 + 4 * place)?)?;
        let other = self.anchor(part(points, 2 + 2 * (row * classes + class))?)?;
        let slot = &mut self.run[at];
        (slot.x, slot.y, slot.attached) = (other[0] - own[0], other[1] - own[1], Some((to, true)));
        Some(at + 1)
    }

    /// The letter that a mark follows.
    fn letter(&mut self, at: usize) -> Option<usize> {
        let marks = Filter { flags: 8, set: None };
        let mut to = self.step(at, false, marks, true, None)?;
        while self.run[to].later && to > 0 && self.run[to - 1].cluster == self.run[to].cluster { to -= 1; }
        Some(to)
    }

    fn on_base(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        covered(part(rules, 2)?, self.run[at].glyph)?;
        let to = self.letter(at)?;
        let row = covered(part(rules, 4)?, self.run[to].glyph)?;
        self.mark(rules, at, to, part(rules, 10)?, row)
    }

    fn on_ligature(&mut self, rules: &[u8], at: usize) -> Option<usize> {
        covered(part(rules, 2)?, self.run[at].glyph)?;
        let to = self.letter(at)?;
        let row = covered(part(rules, 4)?, self.run[to].glyph)?;
        let list = part(rules, 10)?;
        if row >= usize::from(word(list, 0)?) { return None; }
        let points = part(list, 2 + 2 * row)?;
        let count = word(points, 0)?;
        let mark = &self.run[at];
        // A mark after the whole ligature belongs to its last part.
        let part = if mark.ligature != 0 && mark.ligature == self.run[to].ligature && mark.component > 0 { mark.component.min(count) } else { count };
        self.mark(rules, at, to, points, usize::from(part.checked_sub(1)?))
    }

    fn on_mark(&mut self, rules: &[u8], at: usize, filter: Filter) -> Option<usize> {
        covered(part(rules, 2)?, self.run[at].glyph)?;
        let filter = Filter { flags: filter.flags & !0xe, ..filter };
        let to = self.step(at, false, filter, true, None)?;
        let (own, other) = (&self.run[at], &self.run[to]);
        if other.class != MARK { return None; }
        // Both have to belong to the same part of the same ligature. A mark
        // that is a ligature itself has no part.
        let same = if own.ligature == other.ligature { own.ligature == 0 || own.component == other.component } else { own.ligature != 0 && own.component == 0 || other.ligature != 0 && other.component == 0 };
        if !same { return None; }
        let row = covered(part(rules, 4)?, other.glyph)?;
        self.mark(rules, at, to, part(rules, 10)?, row)
    }
}

#[cfg(test)]
#[path = "font_layout_tests.rs"]
pub(crate) mod tests;
