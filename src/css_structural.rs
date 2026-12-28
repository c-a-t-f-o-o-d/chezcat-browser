//! Structural predicates over the caller's real topology. Decimal coefficients
//! remain exact without a machine-integer cutoff or per-candidate allocation.
use super::*;
use std::cell::RefCell;
use std::cmp::Ordering;
const INDEX_DIGITS: usize = usize::MAX.ilog10() as usize + 1;
#[derive(Debug)]
struct Integer {
    negative: bool,
    digits: Vec<u8>,
}
impl Integer {
    fn magnitude(source: &str, negative: bool, refused: &mut bool) -> Option<Self> {
        if source.is_empty() || !source.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let source = source.trim_start_matches('0');
        let mut digits = Vec::new();
        if digits.try_reserve_exact(source.len()).is_err() {
            *refused = true;
            return None;
        }
        digits.extend(source.bytes().rev().map(|b| b - b'0'));
        Some(Self {
            negative: negative && !digits.is_empty(),
            digits,
        })
    }
    fn parse(source: &str, refused: &mut bool) -> Option<Self> {
        if let Some(s) = source.strip_prefix('-') {
            Self::magnitude(s, true, refused)
        } else {
            Self::magnitude(source.strip_prefix('+').unwrap_or(source), false, refused)
        }
    }
}
#[derive(Debug)]
struct Scratch {
    delta: Vec<u8>,
    remainder: Vec<u8>,
}
#[derive(Debug)]
pub(super) struct Nth {
    a: Integer,
    b: Integer,
    reverse: bool,
    typed: bool,
    /// The list behind `of`: only siblings that match it are counted.
    of: Option<Listed>,
    scratch: RefCell<Scratch>,
}
#[derive(Debug)]
pub(super) enum Predicate {
    Nth(Nth),
    Only(bool),
    Empty,
}
fn pay(budget: &mut usize, amount: usize) -> bool {
    match budget.checked_sub(amount) {
        Some(left) if left != 0 => {
            *budget = left;
            true
        }
        _ => {
            *budget = 0;
            false
        }
    }
}
fn compare(a: &[u8], b: &[u8], budget: &mut usize) -> Option<Ordering> {
    if !pay(
        budget,
        if a.len() == b.len() {
            a.len().max(1)
        } else {
            1
        },
    ) {
        return None;
    }
    Some(
        a.len()
            .cmp(&b.len())
            .then_with(|| a.iter().rev().cmp(b.iter().rev())),
    )
}
fn trim(a: &mut Vec<u8>) {
    while a.last() == Some(&0) {
        a.pop();
    }
}
fn difference(out: &mut Vec<u8>, a: &[u8], b: &[u8], budget: &mut usize) -> Option<()> {
    if !pay(budget, a.len().max(1)) {
        return None;
    }
    out.clear();
    let mut borrow = 0i8;
    for (i, &x) in a.iter().enumerate() {
        let v = x as i8 - b.get(i).copied().unwrap_or(0) as i8 - borrow;
        out.push(if v < 0 { (v + 10) as u8 } else { v as u8 });
        borrow = i8::from(v < 0);
    }
    trim(out);
    Some(())
}
fn subtract(a: &mut Vec<u8>, b: &[u8], budget: &mut usize) -> Option<()> {
    if !pay(budget, a.len().max(1)) {
        return None;
    }
    let mut borrow = 0i8;
    for (i, x) in a.iter_mut().enumerate() {
        let v = *x as i8 - b.get(i).copied().unwrap_or(0) as i8 - borrow;
        *x = if v < 0 { (v + 10) as u8 } else { v as u8 };
        borrow = i8::from(v < 0);
    }
    trim(a);
    Some(())
}
impl Nth {
    fn new(a: Integer, b: Integer, reverse: bool, typed: bool, of: Option<Listed>, refused: &mut bool) -> Option<Self> {
        let Some(length) = a
            .digits
            .len()
            .max(b.digits.len())
            .max(INDEX_DIGITS)
            .checked_add(1)
        else {
            *refused = true;
            return None;
        };
        let mut delta = Vec::new();
        let mut remainder = Vec::new();
        if delta.try_reserve_exact(length).is_err() {
            *refused = true;
            return None;
        }
        if remainder.try_reserve_exact(length).is_err() {
            *refused = true;
            return None;
        }
        Some(Self {
            a,
            b,
            reverse,
            typed,
            of,
            scratch: RefCell::new(Scratch { delta, remainder }),
        })
    }
    fn ordinal(&self, index: usize, budget: &mut usize) -> bool {
        let mut digits = [0; INDEX_DIGITS];
        let (mut value, mut length) = (index, 0);
        while value != 0 {
            if !pay(budget, 1) {
                return false;
            }
            digits[length] = (value % 10) as u8;
            length += 1;
            value /= 10;
        }
        let digits = &digits[..length];
        if self.a.digits.is_empty() {
            return !self.b.negative
                && compare(digits, &self.b.digits, budget) == Some(Ordering::Equal);
        }
        let mut scratch = self.scratch.borrow_mut();
        let Scratch { delta, remainder } = &mut *scratch;
        let negative = if self.b.negative {
            let count = digits.len().max(self.b.digits.len());
            if !pay(budget, count + 1) {
                return false;
            }
            delta.clear();
            let mut carry = 0;
            for i in 0..count {
                let n = digits.get(i).copied().unwrap_or(0)
                    + self.b.digits.get(i).copied().unwrap_or(0)
                    + carry;
                delta.push(n % 10);
                carry = n / 10;
            }
            if carry != 0 {
                delta.push(carry);
            }
            false
        } else {
            match compare(digits, &self.b.digits, budget) {
                Some(Ordering::Less) => {
                    if difference(delta, &self.b.digits, digits, budget).is_none() {
                        return false;
                    }
                    true
                }
                Some(_) => {
                    if difference(delta, digits, &self.b.digits, budget).is_none() {
                        return false;
                    }
                    false
                }
                None => return false,
            }
        };
        if delta.is_empty() {
            return true;
        }
        if negative != self.a.negative {
            return false;
        }
        remainder.clear();
        for &digit in delta.iter().rev() {
            if !pay(budget, remainder.len() + 1) {
                return false;
            }
            if !remainder.is_empty() || digit != 0 {
                remainder.insert(0, digit);
            }
            loop {
                match compare(remainder, &self.a.digits, budget) {
                    Some(Ordering::Less) => break,
                    Some(_) => {
                        if subtract(remainder, &self.a.digits, budget).is_none() {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
        }
        remainder.is_empty()
    }
}
pub(super) fn name(name: &str) -> bool {
    [
        "first-child",
        "last-child",
        "only-child",
        "first-of-type",
        "last-of-type",
        "only-of-type",
        "empty",
        "nth-child",
        "nth-last-child",
        "nth-of-type",
        "nth-last-of-type",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}
/// Where the `of` stands that ends a formula, and where the function ends
/// without one. The word is a token of its own, so `2of` is none.
pub(crate) fn formula_end(source: &str, start: usize) -> Option<(usize, bool)> {
    let bytes = source.as_bytes();
    let mut at = start;
    while at < bytes.len() {
        if selector_comments::skip(bytes, &mut at) { continue; }
        if bytes[at] == b')' { return Some((at, false)); }
        if bytes[at].is_ascii_digit() {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) { at += 1; }
            if let Some((_, end)) = syntax::name_at(source, at) { at = end; }
            continue;
        }
        match syntax::name_at(source, at) {
            Some((name, _)) if name.eq_ignore_ascii_case("of") => return Some((at, true)),
            Some((_, end)) => at = end,
            None => at += 1,
        }
    }
    None
}
pub(super) fn parse(name: &str, source: &str, position: &mut usize, depth: usize, state: &mut selector_groups::ParseState<'_>) -> Option<Predicate> {
    let name = name.to_ascii_lowercase();
    let typed = name.ends_with("of-type");
    let reverse = name.contains("last");
    if name == "empty" {
        return Some(Predicate::Empty);
    }
    if name.starts_with("only-") {
        return Some(Predicate::Only(typed));
    }
    let mut of = None;
    let (a, b) = if name.starts_with("nth-") {
        if source.as_bytes().get(*position) != Some(&b'(') {
            return None;
        }
        let start = *position + 1;
        let (end, listed) = formula_end(source, start)?;
        *position = end + 1;
        if listed {
            if typed { return None; }
            let (_, behind) = syntax::name_at(source, end)?;
            *position = behind;
            of = Some(Listed::new(selector_groups::counted(source, position, depth, state)?));
        }
        let refused = &mut state.refused;
        let raw = &source[start..end];
        // A comment can separate the sign from an n behind it, white space cannot.
        let normalized = without_comments(raw);
        let normalized = syntax::plain(&normalized);
        let body = normalized.trim_ascii();
        if body.eq_ignore_ascii_case("odd") {
            (Integer::parse("2", refused)?, Integer::parse("1", refused)?)
        } else if body.eq_ignore_ascii_case("even") {
            (Integer::parse("2", refused)?, Integer::parse("0", refused)?)
        } else if let Some(n) = body.bytes().position(|b| matches!(b, b'n' | b'N')) {
            let prefix = &body[..n];
            let a = Integer::parse(match prefix {
                "" | "+" => "1",
                "-" => "-1",
                _ => prefix,
            }, refused)?;
            let suffix = body[n + 1..].trim_ascii();
            let b = if suffix.is_empty() {
                Integer::parse("0", refused)?
            } else {
                let sign = *suffix.as_bytes().first()?;
                if !matches!(sign, b'+' | b'-') {
                    return None;
                }
                Integer::magnitude(suffix[1..].trim_ascii_start(), sign == b'-', refused)?
            };
            (a, b)
        } else {
            (Integer::parse("0", refused)?, Integer::parse(body, refused)?)
        }
    } else {
        (Integer::parse("0", &mut state.refused)?, Integer::parse("1", &mut state.refused)?)
    };
    Some(Predicate::Nth(Nth::new(a, b, reverse, typed, of, &mut state.refused)?))
}
impl Predicate {
    /// The selectors that decide which siblings count.
    pub(super) fn listed(&self) -> &[Selector] {
        match self {
            Self::Nth(Nth { of: Some(list), .. }) => &list.selectors,
            _ => &[],
        }
    }
    pub(super) fn matches(
        &self,
        context: &MatchContext<'_>,
        node: usize,
        budget: &mut usize,
    ) -> bool {
        if let Self::Empty = self {
            // The content of a template is not among its children.
            for &child in context.doc.dom_children(node) {
                if !pay(budget, 1) {
                    return false;
                }
                match context.doc.nodes.get(child).map(|n| &n.kind) {
                    Some(NodeKind::Element { .. }) => return false,
                    // White space that only sets out the source does not count.
                    // https://www.w3.org/TR/selectors-4/#the-empty-pseudo
                    Some(NodeKind::Text(t) | NodeKind::Cdata(t)) => {
                        let text = t.render_projection();
                        let content = text.bytes().position(|byte| !matches!(byte, b' ' | b'\t' | b'\n'));
                        if !pay(budget, content.unwrap_or(text.len()) / 64 + 1) || content.is_some() { return false; }
                    }
                    None => return false,
                    _ => {}
                }
            }
            return true;
        }
        let Some((ordinal, count)) = self.place(context, node, budget) else { return false };
        match self {
            Self::Only(_) => count == 1,
            Self::Nth(nth) => nth.ordinal(
                if nth.reverse {
                    count - ordinal + 1
                } else {
                    ordinal
                },
                budget,
            ),
            Self::Empty => unreachable!(),
        }
    }

    /// The place of an element among the siblings that count, and their number.
    /// There is none for an element that does not count itself.
    fn place(&self, context: &MatchContext<'_>, node: usize, budget: &mut usize) -> Option<(usize, usize)> {
        let kind = match self {
            Self::Only(typed) => usize::from(*typed),
            Self::Nth(Nth { of: Some(list), .. }) => list.number,
            Self::Nth(nth) => usize::from(nth.typed),
            Self::Empty => return None,
        };
        let element = |at: usize| matches!(context.doc.nodes.get(at).map(|node| &node.kind), Some(NodeKind::Element { .. }));
        if !element(node) { return None; }
        let counts = |at: usize, budget: &mut usize| self.listed().is_empty() || self.listed().iter().any(|selector| matches_selector(selector, at, context, budget));
        let Some(parent) = context.parents.get(node).copied().flatten() else {
            return counts(node, budget).then_some((1, 1));
        };
        let children = &context.doc.nodes.get(parent)?.children;
        // The anchor of a relative selector never reaches a list, so all share them.
        let tables = context.positions.filter(|_| children.len() >= MANY);
        if let Some(tables) = tables {
            let known = tables.tables.borrow().get(&(parent, kind)).cloned();
            match known {
                Some(Some(table)) => {
                    if !pay(budget, 1) { return None; }
                    let at = table.places.binary_search_by_key(&node, |place| place.0).ok()?;
                    let (_, ordinal, group) = table.places[at];
                    return Some((ordinal, table.totals[group]));
                }
                Some(None) => {
                    let table = std::rc::Rc::new(Table::count(context, children, kind == TYPED, counts, budget)?);
                    tables.tables.borrow_mut().insert((parent, kind), Some(table));
                    return self.place(context, node, budget);
                }
                // One question alone costs less than a table.
                None => { tables.tables.borrow_mut().insert((parent, kind), None); }
            }
        }
        // An element outside of the list has no place in it.
        if !counts(node, budget) { return None; }
        let (mut ordinal, mut count) = (0, 0);
        for &child in children {
            if !pay(budget, 1) { return None; }
            if !element(child) || kind == TYPED && !alike(context, child, node, budget)? { continue; }
            let counted = child == node || counts(child, budget);
            if *budget == 0 { return None; }
            if !counted { continue; }
            count += 1;
            if child == node { ordinal = count; }
        }
        (ordinal != 0).then_some((ordinal, count))
    }
}

/// From this number of children on, their places are counted once.
const MANY: usize = 32;
/// The kind of a table that counts each type by itself. Kind 0 counts all
/// elements, and every other kind is the number of a list.
const TYPED: usize = 1;

/// Whether two elements have the same type, or nothing without work left.
fn alike(context: &MatchContext<'_>, a: usize, b: usize, budget: &mut usize) -> Option<bool> {
    let (a, b) = (&context.doc.nodes[a], &context.doc.nodes[b]);
    let (NodeKind::Element { tag, .. }, NodeKind::Element { tag: other, .. }) = (&a.kind, &b.kind) else { return Some(false) };
    pay(budget, tag.len().saturating_add(other.len()).max(1).div_ceil(64)).then(|| selector_names::same_type(a, b))
}

/// The places of the children of one parent.
#[derive(Debug)]
struct Table {
    /// The child, its place and the group that it is in, sorted by child.
    places: Vec<(usize, usize, usize)>,
    /// The number of children in each group.
    totals: Vec<usize>,
}

impl Table {
    fn count(context: &MatchContext<'_>, children: &[usize], typed: bool, counts: impl Fn(usize, &mut usize) -> bool, budget: &mut usize) -> Option<Self> {
        let mut table = Self { places: Vec::new(), totals: Vec::new() };
        let mut first = Vec::new();
        for &child in children {
            if !pay(budget, 1) { return None; }
            if !matches!(context.doc.nodes.get(child).map(|node| &node.kind), Some(NodeKind::Element { .. })) { continue; }
            let counted = counts(child, budget);
            if *budget == 0 { return None; }
            if !counted { continue; }
            let mut group = 0;
            while typed && group < first.len() && !alike(context, first[group], child, budget)? { group += 1; }
            if group == table.totals.len() {
                first.push(child);
                table.totals.push(0);
            }
            table.totals[group] += 1;
            table.places.push((child, table.totals[group], group));
        }
        table.places.sort_unstable();
        Some(table)
    }
}

/// The tables of one pass over an unchanged document, by parent and kind.
/// Nothing stands for a table that was asked for once.
#[derive(Default)]
pub(super) struct Positions {
    tables: RefCell<HashMap<(usize, usize), Option<std::rc::Rc<Table>>>>,
    /// The place of each node in the child list of its parent.
    slots: std::cell::OnceCell<Vec<usize>>,
    pub(super) facts: facts::Known,
}

impl Positions {
    pub(super) fn slot(&self, doc: &Document, node: usize, budget: &mut usize) -> Option<usize> {
        if self.slots.get().is_none() && !pay(budget, doc.nodes.len()) { return None; }
        let slots = self.slots.get_or_init(|| {
            let mut slots = vec![usize::MAX; doc.nodes.len()];
            for parent in &doc.nodes {
                for (slot, &child) in parent.children.iter().enumerate() {
                    if let Some(place) = slots.get_mut(child) { *place = slot; }
                }
            }
            slots
        });
        slots.get(node).copied()
    }
}

/// The list behind `of` with a number that no other list has.
#[derive(Debug)]
struct Listed {
    selectors: Vec<Selector>,
    number: usize,
}

impl Listed {
    fn new(selectors: Vec<Selector>) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(TYPED + 1);
        Self { selectors, number: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }
}

/// Potential structural syntax prepays a source-sized upper bound before the
/// parser allocates coefficients and reusable arithmetic storage. Quoted text
/// containing contiguous pseudo names can conservatively pay the same cost.
pub(super) fn query_cost(source: &str) -> usize {
    let bytes = source.as_bytes();
    let names = [
        "first-child",
        "last-child",
        "only-child",
        "first-of-type",
        "last-of-type",
        "only-of-type",
        "empty",
        "nth-",
    ];
    let structural_name = |at: usize| {
        bytes.get(at..).is_some_and(|tail| names.iter().any(|name| {
            tail.get(..name.len()).is_some_and(|part| part.eq_ignore_ascii_case(name.as_bytes()))
        }))
    };
    let mut at = 0;
    let mut quote = 0;
    while let Some(&byte) = bytes.get(at) {
        if quote != 0 {
            if byte == b':' && structural_name(at + 1) {
                return source.len().saturating_mul(64);
            }
            if byte == b'\\' { at = (at + 2).min(bytes.len()); continue; }
            if byte == quote { quote = 0; }
            at += 1;
            continue;
        }
        if selector_comments::skip(bytes, &mut at) { continue; }
        if matches!(byte, b'\'' | b'"') {
            quote = byte;
        } else if byte == b':' {
            at += 1;
            selector_comments::skip(bytes, &mut at);
            if structural_name(at) { return source.len().saturating_mul(64); }
            continue;
        }
        at += 1;
    }
    0
}
