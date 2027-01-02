//! Counters, which number the elements and boxes of a page.
//! https://drafts.csswg.org/css-lists-3/#auto-numbering
use super::*;
use std::sync::Arc;

pub(super) const RESET: &str = "counter-reset";
pub(super) const INCREMENT: &str = "counter-increment";
pub(super) const SET: &str = "counter-set";
/// An element with style containment is a boundary for counters and quotation
/// marks. The other kinds of containment are not there yet.
/// https://www.w3.org/TR/css-contain-2/#containment-style
pub(super) const CONTAIN: &str = "contain";
/// The counter that numbers the items of lists.
const ITEM: &str = "list-item";

pub(super) fn property(name: &str) -> bool { matches!(name, RESET | INCREMENT | SET | CONTAIN) }

/// What a declaration does to one counter.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    name: Arc<str>,
    /// Missing for a reversed counter whose start is not given.
    value: Option<i32>,
    reversed: bool,
}
type Changes = Option<Arc<[Change]>>;

/// The four properties of an element. Most elements have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Counters { reset: Changes, increment: Changes, set: Changes, contained: bool }
pub(crate) type Own = Option<Arc<Counters>>;

/// The name of a counter, or of a style for one.
pub(super) fn name(text: &str) -> Option<Arc<str>> {
    let (name, end) = syntax::name_at(text, 0)?;
    let reserved = ["none", "inherit", "initial", "unset", "revert", "revert-layer", "default"];
    (end == text.len() && !reserved.iter().any(|word| name.eq_ignore_ascii_case(word))).then(|| name.into())
}

/// A whole number at the beginning of a text, and what is behind it. The
/// outer part is missing if there is another thing there, the inner one if it
/// is a number that is none for a counter.
pub(super) fn integer(text: &str) -> Option<Option<(i32, &str)>> {
    if math::starts(text) {
        let open = text.find('(')?;
        let (_, behind) = syntax::block(text, open);
        return Some(sizing_math::integer(&text[..behind]).map(|value| (value, &text[behind..])));
    }
    let sign = usize::from(text.starts_with(['+', '-']));
    let digits = text[sign..].bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 { return None; }
    let (number, rest) = text.split_at(sign + digits);
    // A name that follows at once would be a unit.
    if rest.starts_with(['.', '%']) || !rest.starts_with('(') && syntax::name_at(rest, 0).is_some() { return Some(None); }
    let value = number[sign..].bytes().fold(0i64, |sum, digit| (sum * 10 + i64::from(digit - b'0')).min(1 << 40));
    let value = if number.starts_with('-') { -value } else { value };
    Some(Some((value.clamp(i32::MIN.into(), i32::MAX.into()) as i32, rest)))
}

fn read(property: &str, text: &str) -> Option<Changes> {
    let mut rest = syntax::trim(text);
    if rest.eq_ignore_ascii_case("none") { return Some(None); }
    let mut changes = Vec::new();
    while !rest.is_empty() {
        let (_, end) = syntax::name_at(rest, 0)?;
        let reversed = rest[end..].starts_with('(');
        let name = if reversed {
            if property != RESET || !rest[..end].eq_ignore_ascii_case("reversed") { return None; }
            let (close, behind) = syntax::block(rest, end);
            let found = name(syntax::trim(&rest[end + 1..close]))?;
            rest = &rest[behind..];
            found
        } else {
            let found = name(&rest[..end])?;
            rest = &rest[end..];
            found
        };
        rest = syntax::trim(rest);
        let value = match integer(rest) {
            Some(found) => {
                let (value, behind) = found?;
                rest = syntax::trim(behind);
                Some(value)
            }
            None if reversed => None,
            None => Some(i32::from(property == INCREMENT)),
        };
        changes.push(Change { name, value, reversed });
    }
    (!changes.is_empty()).then(|| Some(changes.into()))
}

fn contained(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("style") { Some(true) } else { text.eq_ignore_ascii_case("none").then_some(false) }
}

pub(super) fn valid(property: &str, text: &str) -> bool {
    if property == CONTAIN { contained(syntax::trim(text)).is_some() } else { read(property, text).is_some() }
}

impl Counters {
    fn part(&mut self, property: &str) -> &mut Changes {
        match property { RESET => &mut self.reset, INCREMENT => &mut self.increment, _ => &mut self.set }
    }

    fn of(&self, property: &str) -> &Changes {
        match property { RESET => &self.reset, INCREMENT => &self.increment, _ => &self.set }
    }
}

fn put(own: &mut Own, property: &str, changes: Changes) {
    if own.as_ref().map_or(&None, |own| own.of(property)) == &changes { return; }
    *Arc::make_mut(own.get_or_insert_with(Default::default)).part(property) = changes;
    if own.as_deref() == Some(&Counters::default()) { *own = None; }
}

fn hold(own: &mut Own, contained: bool) {
    if own.as_ref().is_some_and(|own| own.contained) == contained { return; }
    Arc::make_mut(own.get_or_insert_with(Default::default)).contained = contained;
    if own.as_deref() == Some(&Counters::default()) { *own = None; }
}

/// Whether the element is a boundary.
pub(super) fn boundary(style: &Style) -> bool { style.counters.as_ref().is_some_and(|own| own.contained) }

/// Take one property from another style, or its first value.
pub(super) fn take(own: &mut Own, from: Option<&Counters>, property: &str) {
    if property == CONTAIN { return hold(own, from.is_some_and(|from| from.contained)); }
    put(own, property, from.and_then(|from| from.of(property).clone()));
}

/// Set a value as it is written, except for the words of every property.
pub(super) fn literal(own: &mut Own, parent: Option<&Counters>, property: &str, text: &str) -> bool {
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    if word("initial") || word("unset") { take(own, None, property); return true; }
    if word("inherit") { take(own, parent, property); return true; }
    if property == CONTAIN { return contained(text).map(|contained| hold(own, contained)).is_some(); }
    read(property, text).map(|changes| put(own, property, changes)).is_some()
}

/// The value that scripts read.
pub(super) fn text(own: Option<&Counters>, property: &str) -> String {
    if property == CONTAIN { return if own.is_some_and(|own| own.contained) { "style" } else { "none" }.into(); }
    let Some(changes) = own.and_then(|own| own.of(property).as_deref()) else { return "none".into() };
    changes.iter().map(|change| {
        let name = syntax::written_name(&change.name);
        let name = if change.reversed { format!("reversed({name})") } else { name.into_owned() };
        change.value.map_or_else(|| name.clone(), |value| format!("{name} {value}"))
    }).collect::<Vec<_>>().join(" ")
}

fn one(name: &str, value: Option<i32>, reversed: bool) -> Changes { Some(Arc::new([Change { name: name.into(), value, reversed }])) }

/// Lists count their own items.
/// https://html.spec.whatwg.org/multipage/rendering.html#lists
pub(super) fn defaults(style: &mut Style, tag: &str) {
    if matches!(tag, "ol" | "ul" | "menu") { put(&mut style.counters, RESET, one(ITEM, Some(0), false)); }
}

/// The element is an item that does not count itself.
pub(super) fn uncounted(style: &mut Style) { put(&mut style.counters, INCREMENT, one(ITEM, Some(0), false)); }

/// The attributes of lists and their items.
pub(super) fn hints(style: &mut Style, doc: &Document, node: usize, tag: &str) {
    let number = |name| doc.attr(node, name).and_then(crate::forms::parse_tab_index);
    if tag == "li" {
        if let Some(value) = number("value") { put(&mut style.counters, SET, one(ITEM, Some(value), false)); }
    }
    if tag == "ol" {
        let start = number("start");
        if doc.attr(node, "reversed").is_some() {
            put(&mut style.counters, RESET, one(ITEM, start.map(|start| start.saturating_add(1)), true));
        } else if let Some(start) = start {
            put(&mut style.counters, RESET, one(ITEM, Some(start.saturating_sub(1)), false));
        }
    }
}

/// A counter where it can be seen.
struct Live {
    /// The element that holds the one which made the counter. All that follows
    /// in there sees it.
    home: usize,
    value: i32,
    reversed: bool,
    /// Which one it is of the counters without a given start.
    open: Option<usize>,
    /// How many boundaries are around it.
    inside: usize,
}

/// What is known about the start of a reversed counter.
/// https://drafts.csswg.org/css-lists-3/#instantiating-counters
#[derive(Default)]
struct Tally { sum: i32, last: i32, own: i32, done: bool }

/// The counters on the way through the elements and boxes of a document, in
/// the order of the tree.
#[derive(Default)]
pub(super) struct Walk {
    live: HashMap<Arc<str>, Vec<Live>>,
    /// The names of the counters that end with an element.
    made: HashMap<usize, Vec<Arc<str>>>,
    /// The elements around that are boundaries.
    boundaries: Vec<usize>,
    tallies: Vec<Tally>,
    /// The starts that an earlier walk has found.
    starts: Vec<i32>,
}

impl Walk {
    fn instantiate(&mut self, home: usize, name: &Arc<str>, value: Option<i32>, reversed: bool) {
        let open = value.is_none().then(|| {
            self.tallies.push(Tally::default());
            self.tallies.len() - 1
        });
        let value = value.or_else(|| self.starts.get(open?).copied()).unwrap_or(0);
        let live = Live { home, value, reversed, open, inside: self.boundaries.len() };
        let counters = self.live.entry(name.clone()).or_default();
        // It takes the place of that of an earlier sibling.
        match counters.last_mut().filter(|last| last.home == home) {
            Some(last) => *last = live,
            None => { counters.push(live); self.made.entry(home).or_default().push(name.clone()); }
        }
    }

    /// The innermost counter with this name that can be changed here. It is
    /// made if there is none. Inside of a boundary that is as if the element
    /// with the boundary had made it.
    fn innermost(&mut self, home: usize, name: &Arc<str>) -> &mut Live {
        let inside = self.boundaries.len();
        if self.live.get(name).and_then(|counters| counters.last()).is_none_or(|last| last.inside < inside) {
            self.instantiate(self.boundaries.last().copied().unwrap_or(home), name, Some(0), false);
        }
        self.live.get_mut(name).and_then(|counters| counters.last_mut()).expect("a counter was just made")
    }

    /// What an element or a box does to the counters. `home` is the element
    /// that holds it.
    pub(super) fn enter(&mut self, home: usize, style: &Style) {
        let item = style.list_item();
        let own = style.counters.as_deref();
        if own.is_none() && !item { return; }
        let list = |property| own.and_then(|own| own.of(property).as_deref()).unwrap_or_default();
        let resets = list(RESET);
        for (at, change) in resets.iter().enumerate() {
            // Only the last one of a name counts.
            if resets[at + 1..].iter().any(|later| later.name == change.name) { continue; }
            self.instantiate(home, &change.name, change.value, change.reversed);
        }
        let mut open = Vec::new();
        let mut add = |walk: &mut Self, name: &Arc<str>, step: Option<i32>| {
            let counter = walk.innermost(home, name);
            let step = step.unwrap_or(if counter.reversed { -1 } else { 1 });
            counter.value = counter.value.saturating_add(step);
            if let Some(at) = counter.open {
                walk.tallies[at].own = walk.tallies[at].own.saturating_sub(step);
                open.push(at);
            }
        };
        let increments = list(INCREMENT);
        for change in increments { add(self, &change.name, change.value); }
        if item && !increments.iter().any(|change| &*change.name == ITEM) { add(self, &ITEM.into(), None); }
        for change in list(SET) {
            let value = change.value.unwrap_or(0);
            let counter = self.innermost(home, &change.name);
            counter.value = value;
            if let Some(at) = counter.open {
                let tally = &mut self.tallies[at];
                if !tally.done {
                    if tally.own != 0 { tally.last = tally.own; }
                    (tally.sum, tally.done) = (tally.sum.saturating_add(value), true);
                }
            }
        }
        for at in open {
            let tally = &mut self.tallies[at];
            let own = std::mem::take(&mut tally.own);
            if tally.done { continue; }
            if own != 0 { tally.last = own; }
            tally.sum = tally.sum.saturating_add(own);
        }
    }

    /// What follows is in an element that is a boundary.
    pub(super) fn bound(&mut self, element: usize) { self.boundaries.push(element); }

    /// The end of an element. What was made in it is not seen behind it.
    pub(super) fn leave(&mut self, home: usize) {
        if self.boundaries.last() == Some(&home) { self.boundaries.pop(); }
        if self.made.is_empty() { return; }
        for name in self.made.remove(&home).unwrap_or_default() {
            if let Some(counters) = self.live.get_mut(&name) { counters.pop(); }
        }
    }

    /// Whether a second walk is needed, which then knows all starts.
    pub(super) fn again(&mut self) -> bool {
        if self.tallies.is_empty() || !self.starts.is_empty() { return false; }
        let starts = self.tallies.iter().map(|tally| tally.sum.saturating_add(tally.last)).collect();
        *self = Self { starts, ..Self::default() };
        true
    }

    /// The number of a list item that was just entered.
    pub(super) fn item(&self) -> i32 { self.live.get(ITEM).and_then(|counters| counters.last()).map_or(0, |counter| counter.value) }

    /// The values of a counter, the outermost first. Those outside of a
    /// boundary are seen too.
    pub(super) fn values(&mut self, home: usize, name: &Arc<str>) -> impl DoubleEndedIterator<Item = i32> + '_ {
        if self.live.get(name).is_none_or(Vec::is_empty) { self.innermost(home, name); }
        self.live.get(name).into_iter().flatten().map(|counter| counter.value)
    }
}

#[cfg(test)]
#[path = "css_counters_tests.rs"]
mod tests;
