//! The rule `@counter-style`.
//! https://www.w3.org/TR/css-counter-styles-3/#the-counter-style-rule
use super::*;
use super::counter_style::{Definition, Styles, System};
use std::sync::Arc;

/// One part of the value of a descriptor.
#[derive(Debug, PartialEq)]
pub(super) enum Item { Number(i32), Word(String), Text(Arc<str>) }

/// The parts of a value without commas, or nothing if there is another thing.
pub(super) fn items(text: &str) -> Option<Vec<Item>> {
    let (mut found, mut rest) = (Vec::new(), syntax::trim(text));
    while !rest.is_empty() {
        if let Some(number) = counters::integer(rest) {
            let (value, behind) = number?;
            found.push(Item::Number(value));
            rest = behind;
        } else if rest.starts_with(['"', '\'']) {
            let (content, end) = syntax::string_at(rest, 0)?;
            found.push(Item::Text(content.as_ref().into()));
            rest = &rest[end..];
        } else {
            let (name, end) = syntax::name_at(rest, 0)?;
            if rest[end..].starts_with('(') { return None; }
            found.push(Item::Word(name.into_owned()));
            rest = &rest[end..];
        }
        rest = syntax::trim(rest);
    }
    Some(found)
}

/// A string or a name. Pictures as symbols are at risk in the standard, and no
/// browser has them.
/// https://www.w3.org/TR/css-counter-styles-3/#typedef-symbol
fn symbol(item: Item) -> Option<Arc<str>> {
    match item {
        Item::Text(text) => Some(text),
        Item::Word(word) if !["inherit", "initial", "unset", "revert", "revert-layer", "default"].iter().any(|wide| word.eq_ignore_ascii_case(wide)) => Some(word.into()),
        _ => None,
    }
}

/// How many symbols a system needs at least.
pub(super) fn fewest(system: &System) -> usize { if matches!(system, System::Numeric | System::Alphabetic) { 2 } else { 1 } }

/// A style as a rule writes it. What is missing has its first value, or that
/// of the style that it extends.
#[derive(Debug, Default)]
struct Written {
    system: Option<Base>,
    symbols: Option<Arc<[Arc<str>]>>,
    additive: Option<Arc<[(i32, Arc<str>)]>>,
    negative: Option<(Arc<str>, Arc<str>)>,
    prefix: Option<Arc<str>>,
    suffix: Option<Arc<str>>,
    range: Option<Option<Arc<[(i32, i32)]>>>,
    pad: Option<(i32, Arc<str>)>,
    fallback: Option<Arc<str>>,
}

#[derive(Debug)]
enum Base { System(System), Extends(Arc<str>) }

fn system(value: &str) -> Option<Base> {
    let (word, end) = syntax::name_at(value, 0)?;
    let rest = syntax::trim(&value[end..]);
    let word = word.to_ascii_lowercase();
    if word == "extends" { return list_style::name(rest).map(Base::Extends); }
    if word == "fixed" {
        return match items(rest)?.as_slice() {
            [] => Some(Base::System(System::Fixed(1))),
            [Item::Number(first)] => Some(Base::System(System::Fixed(*first))),
            _ => None,
        };
    }
    if !rest.is_empty() { return None; }
    Some(Base::System(match &*word {
        "cyclic" => System::Cyclic,
        "numeric" => System::Numeric,
        "alphabetic" => System::Alphabetic,
        "symbolic" => System::Symbolic,
        "additive" => System::Additive,
        _ => return None,
    }))
}

/// Parts between commas, each with a number that is not below zero and a
/// symbol in any order.
fn weighted(value: &str) -> Option<(i32, Arc<str>)> {
    let mut items = items(value)?.into_iter();
    let (number, sign) = match (items.next()?, items.next()?) {
        (Item::Number(number), sign) | (sign, Item::Number(number)) => (number, symbol(sign)?),
        _ => return None,
    };
    (number >= 0 && items.next().is_none()).then_some((number, sign))
}

fn additive(value: &str) -> Option<Arc<[(i32, Arc<str>)]>> {
    let found = syntax::split(value, |byte| byte == b',')?.into_iter().map(weighted).collect::<Option<Vec<_>>>()?;
    found.windows(2).all(|pair| pair[0].0 > pair[1].0).then(|| found.into())
}

fn range(value: &str) -> Option<Option<Arc<[(i32, i32)]>>> {
    if value.eq_ignore_ascii_case("auto") { return Some(None); }
    syntax::split(value, |byte| byte == b',')?.into_iter().map(|part| {
        let items = items(part)?;
        let [low, high] = items.as_slice() else { return None };
        let bound = |item: &Item, open: i32| match item {
            Item::Number(number) => Some(*number),
            Item::Word(word) if word.eq_ignore_ascii_case("infinite") => Some(open),
            _ => None,
        };
        let (low, high) = (bound(low, i32::MIN)?, bound(high, i32::MAX)?);
        (low <= high).then_some((low, high))
    }).collect::<Option<Arc<_>>>().map(Some)
}

impl Written {
    /// Take a descriptor if its value is valid. The last one counts.
    fn take(&mut self, name: &str, value: &str) {
        let value = syntax::trim(value);
        let one = |value: &str| {
            let mut items = items(value)?.into_iter();
            symbol(items.next()?).filter(|_| items.next().is_none())
        };
        fn keep<T>(place: &mut Option<T>, found: Option<T>) { if found.is_some() { *place = found; } }
        match name {
            "system" => keep(&mut self.system, system(value)),
            "symbols" => keep(&mut self.symbols, items(value).and_then(|items| items.into_iter().map(symbol).collect::<Option<Arc<[_]>>>()).filter(|symbols| !symbols.is_empty())),
            "additive-symbols" => keep(&mut self.additive, additive(value)),
            "negative" => keep(&mut self.negative, items(value).and_then(|items| {
                let mut signs = items.into_iter();
                let first = symbol(signs.next()?)?;
                let second = match signs.next() { Some(item) => symbol(item)?, None => "".into() };
                signs.next().is_none().then_some((first, second))
            })),
            "prefix" => keep(&mut self.prefix, one(value)),
            "suffix" => keep(&mut self.suffix, one(value)),
            "range" => keep(&mut self.range, range(value)),
            "pad" => keep(&mut self.pad, weighted(value)),
            "fallback" => keep(&mut self.fallback, list_style::name(value)),
            _ => {}
        }
    }

    /// Whether the rule defines a style.
    fn defines(&self) -> bool {
        let symbols = self.symbols.as_ref().map_or(0, |symbols| symbols.len());
        match &self.system {
            Some(Base::Extends(_)) => symbols == 0 && self.additive.is_none(),
            Some(Base::System(System::Additive)) => self.additive.is_some(),
            Some(Base::System(system)) => symbols >= fewest(system),
            None => symbols > 0,
        }
    }

    fn over(self, base: Option<&Definition>) -> Definition {
        let mut own = match (self.system, base) {
            (Some(Base::System(system)), _) => Definition::new(system),
            (_, Some(base)) => base.clone(),
            _ => Definition::new(System::Symbolic),
        };
        fn set<T>(place: &mut T, written: Option<T>) { if let Some(written) = written { *place = written; } }
        set(&mut own.symbols, self.symbols);
        set(&mut own.additive, self.additive);
        set(&mut own.negative, self.negative);
        set(&mut own.prefix, self.prefix);
        set(&mut own.suffix, self.suffix);
        set(&mut own.range, self.range);
        set(&mut own.pad, self.pad);
        set(&mut own.fallback, self.fallback);
        own
    }
}

/// The name that a rule defines, if it is one of these rules.
fn named(prelude: &str) -> Option<Arc<str>> {
    let prelude = without_comments(prelude);
    let text = syntax::trim(&prelude).strip_prefix('@')?;
    let (word, end) = syntax::name_at(text, 0)?;
    if !word.eq_ignore_ascii_case("counter-style") { return None; }
    let name = list_style::name(syntax::trim(&text[end..]))?;
    // These look the same on every page.
    (!["decimal", "disc", "square", "circle", "disclosure-open", "disclosure-closed"].contains(&&*name)).then_some(name)
}

/// The rules of all style sheets, each with its cascade layer.
#[derive(Default)]
pub(super) struct Rules(Vec<(Arc<str>, usize, Written)>);

impl Rules {
    pub(super) fn read(&mut self, prelude: &str, body: &str, layer: usize) {
        let Some(name) = named(prelude) else { return };
        let mut written = Written::default();
        for declaration in parse_declarations(body) {
            if !declaration.important { written.take(&declaration.name, &declaration.value); }
        }
        if written.defines() { self.0.push((name, layer, written)); }
    }

    /// The style of each name from the rule that wins. `rank` gives the place
    /// of a layer.
    pub(super) fn styles(self, rank: impl Fn(usize) -> usize) -> Styles {
        let mut found: HashMap<Arc<str>, (usize, Written)> = HashMap::new();
        for (name, layer, written) in self.0 {
            let place = rank(layer);
            if found.get(&name).is_none_or(|(known, _)| *known <= place) { found.insert(name, (place, written)); }
        }
        let mut left: HashMap<Arc<str>, Written> = found.into_iter().map(|(name, (_, written))| (name, written)).collect();
        let mut styles = Styles::default();
        while let Some(start) = left.keys().next().cloned() {
            // The way from a style to what it extends, until one is known.
            let mut way: Vec<(Arc<str>, Written)> = Vec::new();
            let mut next = Some(start);
            while let Some((name, written)) = next.and_then(|name| left.remove_entry(&name)) {
                next = match &written.system { Some(Base::Extends(base)) => Some(base.clone()), _ => None };
                way.push((name, written));
            }
            // All styles of a circle extend plain numbers.
            let circle = match way.last() {
                Some((_, Written { system: Some(Base::Extends(base)), .. })) => way.iter().position(|(name, _)| name == base).unwrap_or(way.len()),
                _ => way.len(),
            };
            let plain = "decimal";
            for (at, (name, written)) in way.into_iter().enumerate().rev() {
                let base = match &written.system { Some(Base::Extends(base)) => Some(if at >= circle { plain } else { &**base }), _ => None };
                let base = base.map(|base| styles.find(base).or_else(|| styles.find(plain)).cloned());
                let definition = written.over(base.flatten().as_deref());
                styles.own.insert(name, Arc::new(definition));
            }
        }
        styles
    }
}

#[cfg(test)]
#[path = "css_counter_style_rules_tests.rs"]
mod tests;
