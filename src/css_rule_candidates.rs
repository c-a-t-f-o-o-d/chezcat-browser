//! A conservative index of mandatory rightmost selector keys. Rows are bit
//! sets of source positions. Unioning them keeps list rules unique and in
//! cascade order without sorting a per-element list of matching indices.
use super::*;
use std::borrow::Cow;

const MAX_KEY_BYTES: usize = 4096;
const KEY_WORDS: usize = 8;
type Keys = [u64; KEY_WORDS];

#[derive(Clone, Copy)]
enum Kind { Class, Id, Tag, Attribute }

fn selector_key(selector: &Selector) -> Option<(Kind, &str)> {
    let part = selector.parts.last()?;
    if let Some(name) = part.ids.first() { return Some((Kind::Id, name)); }
    if let Some(name) = part.classes.first() { return Some((Kind::Class, name)); }
    if let Some(attr) = part.attributes.first() { return Some((Kind::Attribute, &attr.name)); }
    part.tag.as_deref().map(|name| (Kind::Tag, name))
}

fn bucket(kind: Kind, name: &str, mask: usize) -> usize {
    // Fold tag and attribute names even where matching is case-sensitive.
    // Collisions can only add candidates. The full matcher checks each one.
    let hash = name.bytes().fold(0x811c9dc5u32 ^ kind as u32, |hash, byte| {
        let byte = match kind {
            Kind::Tag | Kind::Attribute => byte.to_ascii_lowercase(),
            _ => byte,
        };
        (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
    });
    ((hash ^ (hash >> 16)) as usize) & mask
}

pub(super) struct RuleCandidates {
    // Row zero is required even if no element keys match.
    rows: Vec<u64>,
    words: usize,
    mask: usize,
    occupied: Keys,
    has_unkeyed: bool,
    needed: [bool; 4],
}

pub(super) enum Candidates<'a> {
    All(std::ops::Range<usize>),
    Selected { bits: Cow<'a, [u64]>, word: usize, remaining: u64 },
}

impl Iterator for Candidates<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        match self {
            Self::All(indices) => indices.next(),
            Self::Selected { bits, word, remaining } => {
                while *remaining == 0 {
                    *word += 1;
                    *remaining = *bits.get(*word)?;
                }
                let next = *word * 64 + remaining.trailing_zeros() as usize;
                *remaining &= *remaining - 1;
                Some(next)
            }
        }
    }
}

impl RuleCandidates {
    pub(super) fn build(rules: &[Rule], mut meter: Option<&mut CssBudget<'_>>) -> Result<Self, String> {
        let words = rules.len().div_ceil(64);
        let buckets = rules.len().clamp(64, KEY_WORDS * 64).next_power_of_two();
        let storage = (buckets + 1) * words;
        if let Some(meter) = meter.as_deref_mut() {
            meter.copies(size_of::<Self>() + storage * size_of::<u64>())?;
            meter.work(storage)?;
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(storage).map_err(|_| "Cannot allocate CSS rule index.")?;
        rows.resize(storage, 0);
        let mut index = Self {
            rows, words, mask: buckets - 1, occupied: [0; KEY_WORDS], has_unkeyed: false, needed: [false; 4],
        };
        // Build-only row counts. A common base class should not make every
        // element with that class visit all of its component variants.
        let mut loads = if words > 1 {
            if let Some(meter) = meter.as_deref_mut() { meter.work(KEY_WORDS * 64)?; }
            Some([0u16; KEY_WORDS * 64])
        } else { None };
        for (order, rule) in rules.iter().enumerate() {
            let bit = 1u64 << (order % 64);
            let word = order / 64;
            'list: for selector in &rule.selectors {
                if let Some(meter) = meter.as_deref_mut() { meter.work(1)?; }
                // Generated ::before boxes are matched against their originating
                // element during the layout cascade. ::after has no consumer yet.
                // A positive :is/:where in the subject still matches the host.
                if selector.target == SelectorTarget::After { continue; }
                let group = selector.parts.last().and_then(|part| part.groups.first())
                    .filter(|_| selector_key(selector).is_none());
                if let (Some(group), Some(meter)) = (group, meter.as_deref_mut()) {
                    meter.work(group.len())?;
                }
                for alternative in group.map_or(std::slice::from_ref(selector), Vec::as_slice) {
                    let Some((kind, name)) = selector_key(alternative) else {
                        // One unkeyed alternative makes the rule unconditional.
                        // Earlier rows need no rollback. Never use keys from
                        // negations, relatives or ancestors of the subject.
                        index.has_unkeyed = true;
                        index.rows[word] |= bit;
                        break 'list;
                    };
                    if let Some(meter) = meter.as_deref_mut() {
                        meter.work(name.len() + usize::from(loads.is_some()))?;
                    }
                    let mut key = bucket(kind, name, index.mask);
                    if let Some(loads) = &mut loads {
                        // Each class in the same subject compound is required.
                        // Pick just one row, keeping the first on ties. A
                        // collision or saturation only affects selectivity.
                        if let (Kind::Class, Some(part)) = (kind, alternative.parts.last()) {
                            for class in part.classes.iter().skip(1) {
                                if loads[key] == 0 { break; }
                                if let Some(meter) = meter.as_deref_mut() { meter.work(1 + class.len())?; }
                                let other = bucket(kind, class, index.mask);
                                if loads[other] < loads[key] { key = other; }
                            }
                        }
                        if index.rows[(key + 1) * words + word] & bit == 0 {
                            loads[key] = loads[key].saturating_add(1);
                        }
                    }
                    index.needed[kind as usize] = true;
                    index.occupied[key / 64] |= 1 << (key % 64);
                    index.rows[(key + 1) * words + word] |= bit;
                }
            }
        }
        Ok(index)
    }

    pub(super) fn for_element(
        &self, context: &MatchContext<'_>, node: usize, count: usize,
        mut meter: Option<&mut CssBudget<'_>>,
    ) -> Result<Candidates<'_>, String> {
        let all = || Ok(Candidates::All(0..count));
        if !self.needed.contains(&true) { return all(); }
        let NodeKind::Element { tag, expanded_name, attrs, .. } = &context.doc.nodes[node].kind else {
            return all();
        };
        let mut keys = [0u64; KEY_WORDS];
        let mut include = |kind, name: &str| {
            let key = bucket(kind, name, self.mask);
            keys[key / 64] |= 1 << (key % 64);
        };
        if self.needed[Kind::Tag as usize] {
            let local = expanded_name.first().and_then(|name| name.local.as_ref());
            if local.is_some_and(|v| v.raw_units().is_some()) { return all(); }
            let name = local.map_or(tag.as_str(), crate::dom_string::DomString::render_projection);
            if name.len() > MAX_KEY_BYTES { return all(); }
            if let Some(meter) = meter.as_deref_mut() { meter.work(1 + name.len())?; }
            include(Kind::Tag, name);
        }
        if self.needed[Kind::Attribute as usize] {
            for attr in attrs {
                let name = &attr.name.qualified;
                if name.len() > MAX_KEY_BYTES { return all(); }
                if let Some(meter) = meter.as_deref_mut() { meter.work(1 + name.len())?; }
                include(Kind::Attribute, name);
            }
        }
        for (kind, name) in [(Kind::Class, "class"), (Kind::Id, "id")] {
            if !self.needed[kind as usize] { continue; }
            let before = meter.as_ref().map_or(usize::MAX, |meter| meter.remaining_work());
            let mut work = before;
            let native = context.dom_attribute(node, name, &mut work);
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(before - work)?;
                if work == 0 { return Err("CSS selector job work limit reached.".into()); }
            }
            let Some(value) = native else { continue };
            // Never key a raw UTF-16 attribute by a lossy projection.
            if value.raw_units().is_some() { return all(); }
            let text = value.render_projection();
            if text.len() > MAX_KEY_BYTES { return all(); }
            if let Some(meter) = meter.as_deref_mut() { meter.work(1 + text.len() * 2)?; }
            if matches!(kind, Kind::Class) {
                for token in crate::dom_string::ascii_whitespace_tokens(value.view()) {
                    let crate::dom_string::DomStringRef::Scalar(class) = token else { return all() };
                    include(kind, class);
                }
            } else {
                include(kind, text);
            }
        }
        // Most elements have no matching key or just one. In those cases
        // borrow a single row directly, or skip the index scan entirely.
        if let Some(meter) = meter.as_deref_mut() { meter.work(KEY_WORDS)?; }
        let mut rows = self.has_unkeyed.then_some(Cow::Borrowed(&self.rows[..self.words]));
        for (slot, keys) in keys.into_iter().enumerate() {
            let mut selected = keys & self.occupied[slot];
            while selected != 0 {
                let row = 1 + slot * 64 + selected.trailing_zeros() as usize;
                selected &= selected - 1;
                let start = row * self.words;
                let extra = &self.rows[start..start + self.words];
                let Some(bits) = rows.as_mut() else {
                    rows = Some(Cow::Borrowed(extra));
                    continue;
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.work(1 + self.words)?;
                    if matches!(bits, Cow::Borrowed(_)) {
                        meter.copies(self.words * size_of::<u64>())?;
                    }
                }
                for (word, extra) in bits.to_mut().iter_mut().zip(extra) {
                    *word |= extra;
                }
            }
        }
        let Some(bits) = rows else { return Ok(Candidates::All(0..0)); };
        if let Some(meter) = meter { meter.work(self.words)?; }
        Ok(Candidates::Selected { remaining: bits[0], word: 0, bits })
    }
}
