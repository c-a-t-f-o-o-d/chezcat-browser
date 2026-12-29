//! `all`, `revert` and `revert-layer`. Before the property code reads the
//! declarations of an element, what these keywords take back is left out.
//! `initial`, `inherit` and `unset` belong to the code of each property.
//! https://www.w3.org/TR/2022/CR-css-cascade-5-20220113/#defaulting-keywords
use super::property_table::{places, Status, LONGHANDS};
use super::*;
use std::sync::OnceLock;

/// Importance, whether the declaration is attached to the element, the
/// specificity, the rule and the place in the rule.
pub(super) type Priority = (bool, bool, (u16, u16, u16), usize, usize);
pub(super) type Entry<'a> = (Priority, &'a Declaration);

const KEYWORDS: [&str; 5] = ["initial", "inherit", "unset", "revert", "revert-layer"];
const REVERT: usize = 3;
const LAYER: usize = 4;
/// Places of declarations that come from a keyword start here. No typed value
/// belongs to them.
const MADE: usize = usize::MAX / 2;

fn keyword(value: &str) -> Option<usize> {
    let value = value.trim();
    KEYWORDS.iter().position(|keyword| value.eq_ignore_ascii_case(keyword))
}

/// Whether a value of `all` can be used: a keyword, or a variable.
pub(super) fn valid_all(value: &str) -> bool {
    keyword(value).is_some() || custom_properties::has_var(value) && custom_properties::valid_syntax(value)
}

/// Whether a declaration needs this module.
pub(super) fn concerns(declaration: &Declaration) -> bool {
    declaration.name == "all" || mentions(&declaration.value)
}

/// Whether a text can have one of the keywords that take declarations back.
pub(super) fn mentions(text: &str) -> bool {
    text.as_bytes().windows(6).any(|part| part.eq_ignore_ascii_case(b"revert"))
}

/// The declaration of a longhand with a keyword.
fn made(longhand: usize, keyword: usize, important: bool) -> &'static Declaration {
    static MADE: [[OnceLock<Vec<Declaration>>; 5]; 2] = [const { [const { OnceLock::new() }; 5] }; 2];
    &MADE[usize::from(important)][keyword].get_or_init(|| LONGHANDS.iter().map(|longhand| Declaration {
        name: longhand.name.into(), value: KEYWORDS[keyword].into(), important, stylesheet: None,
    }).collect())[longhand]
}

/// The longhand that goes back to the look the browser gives by itself.
fn reverted(priority: &Priority, declaration: &Declaration) -> Option<usize> {
    (priority.4 >= MADE && declaration.value == KEYWORDS[REVERT]).then(|| (priority.4 - MADE) % LONGHANDS.len())
}

/// Take the value that the element has without any declaration of the page.
/// Fonts and formulas are read before, positions, corners and drawings by
/// themselves.
pub(super) fn revert(priority: &Priority, declaration: &Declaration, to: (&mut Style, &mut Status), own: (&Style, bool)) -> bool {
    let Some(longhand) = reverted(priority, declaration) else { return false };
    let name = declaration.name.as_str();
    if font_choice::property(name) || mathml::property(name) || LONGHANDS[longhand].take.is_none() { return false; }
    copy(&[longhand], (&mut *to.0, to.1), (own.0, &Status { font: own.1, ..Status::INITIAL }));
    // The size in the attributes of a picture does not count either.
    if name == "width" { to.0.sized[0] = true; }
    if name == "height" { to.0.sized[1] = true; }
    true
}

/// Drawings have no other look of their own than that without declarations.
pub(super) fn drawn<'a>(entry: &Entry<'a>) -> &'a Declaration {
    reverted(&entry.0, entry.1).map_or(entry.1, |longhand| made(longhand, 2, entry.1.important))
}

/// Whether `revert-layer` in one declaration takes back an earlier one of the
/// same property: that of its layer, and all between the normal and the
/// important part of the layer. An important one that is attached to the
/// element leaves the important rules of the sheets.
fn taken(rules: &[Rule], own: &Priority, earlier: &Priority) -> bool {
    if own.1 { return earlier.1; }
    let layer = |priority: &Priority| rules[priority.3].layer;
    earlier.0 || earlier.1 || layer(earlier) >= layer(own)
}

/// The declarations that count for one property, which is no part of a
/// shorthand. A last one with `revert` stays.
pub(super) fn left<'a>(rules: &[Rule], entries: &[Entry<'a>], name: &str, back: &[(Priority, usize)]) -> Vec<Entry<'a>> {
    let mut left: Vec<Entry<'a>> = Vec::new();
    let mut layers: Vec<Priority> = Vec::new();
    for &(priority, declaration) in entries.iter().rev().filter(|(_, declaration)| declaration.name == name) {
        if layers.iter().any(|own| taken(rules, own, &priority)) { continue; }
        match given(&priority, declaration, back) {
            Some(LAYER) => layers.push(priority),
            Some(REVERT) => { left.push((priority, declaration)); break; }
            _ => left.push((priority, declaration)),
        }
    }
    left.reverse();
    left
}

/// The keyword of a declaration, as written or as its value became.
fn given(priority: &Priority, declaration: &Declaration, back: &[(Priority, usize)]) -> Option<usize> {
    back.iter().find(|(place, _)| place == priority).map(|&(_, keyword)| keyword).or_else(|| keyword(&declaration.value))
}

/// The custom properties of an element. A value that becomes `revert` or
/// `revert-layer` through `var()` acts like the keyword itself, so the
/// declaration below it counts, which can change the values that use it.
/// https://www.w3.org/TR/css-variables-1/#substitute-a-var
pub(super) fn variables(rules: &[Rule], entries: &[Entry<'_>], parent: &custom_properties::Variables,
    budget: &mut custom_properties::Budget) -> custom_properties::Variables {
    let mut back = Vec::new();
    loop {
        let list = custom(rules, entries, &back);
        let (variables, words) = custom_properties::Variables::cascade_back(parent, list.iter().map(|&(_, declaration)| declaration), budget);
        let before = back.len();
        for (name, word) in words {
            let last = list.iter().rev().find(|(_, declaration)| declaration.name == name);
            back.extend(last.map(|&(priority, _)| priority).zip(keyword(&word)));
        }
        if back.len() == before { return variables; }
    }
}

/// The same for all custom properties. Without a declaration they inherit.
fn custom<'a>(rules: &[Rule], entries: &[Entry<'a>], back: &[(Priority, usize)]) -> Vec<Entry<'a>> {
    let mut names: Vec<&str> = entries.iter().map(|(_, declaration)| declaration.name.as_str()).filter(|name| name.starts_with("--")).collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().flat_map(|name| left(rules, entries, name, back))
        .filter(|(priority, declaration)| given(priority, declaration, back) != Some(REVERT)).collect()
}

/// Declarations that give the values of some longhands, which others would
/// change if they were in the list of the element.
#[derive(Debug)]
pub(super) struct Run<'a> {
    pub(super) list: Vec<Entry<'a>>,
    pub(super) longhands: Vec<usize>,
}

/// The declarations of an element after the keywords took back theirs.
#[derive(Debug, Default)]
pub(super) struct Settled<'a> {
    pub(super) list: Vec<Entry<'a>>,
    /// The longhands of a shorthand that only counts in part.
    pub(super) runs: Vec<Run<'a>>,
}

/// Entries are in ascending priority. Those with the keywords, in shorthands
/// too, become one for each longhand.
pub(super) fn settle<'a>(rules: &[Rule], entries: &[Entry<'a>], axes: writing_mode::Axes, variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget) -> Settled<'a> {
    let mut list: Vec<(Entry<'a>, Vec<usize>)> = Vec::new();
    for &(priority, declaration) in entries {
        if declaration.name.starts_with("--") { continue; }
        let all = declaration.name == "all";
        let mut wide = None;
        if concerns(declaration) {
            wide = keyword(&declaration.value);
            if custom_properties::has_var(&declaration.value) {
                let value = variables.substitute(&declaration.value, budget).ok().flatten();
                wide = value.as_deref().and_then(keyword).or(all.then_some(2));
                // Another value is read by the code of the property.
                if !all && wide.is_some_and(|wide| wide < REVERT) { wide = None; }
            }
        }
        let own = places(&declaration.name, axes);
        match wide {
            Some(wide) => for longhand in own {
                let place = MADE + wide * LONGHANDS.len() + longhand;
                let priority = (priority.0, priority.1, priority.2, priority.3, place);
                list.push(((priority, made(longhand, wide, priority.0)), vec![longhand]));
            },
            None => list.push(((priority, declaration), own)),
        }
    }
    // Which entries each longhand loses, and those that only lose a part.
    let mut lost: Vec<Vec<usize>> = vec![Vec::new(); LONGHANDS.len()];
    for at in 0..list.len() {
        let ((own, declaration), ref longhand) = list[at];
        if own.4 < MADE || declaration.value != KEYWORDS[LAYER] { continue; }
        let longhand = longhand[0];
        for earlier in 0..=at {
            if list[earlier].1.contains(&longhand) && (earlier == at || taken(rules, &own, &list[earlier].0 .0)) && !lost[longhand].contains(&earlier) {
                lost[longhand].push(earlier);
            }
        }
    }
    let mut settled = Settled::default();
    let mut partly = Vec::new();
    for (at, (entry, own)) in list.iter().enumerate() {
        let gone = own.iter().filter(|&&longhand| lost[longhand].contains(&at));
        if gone.clone().next().is_some() && gone.clone().count() < own.len() { partly.extend(gone); }
        else if gone.clone().next().is_some() { continue; }
        settled.list.push(*entry);
    }
    partly.sort_unstable();
    partly.dedup();
    let mut kept: Vec<Vec<usize>> = Vec::new();
    for longhand in partly {
        let own: Vec<usize> = (0..list.len()).filter(|at| list[*at].1.contains(&longhand) && !lost[longhand].contains(at)).collect();
        if let Some(run) = kept.iter().position(|kept| *kept == own) { settled.runs[run].longhands.push(longhand); continue; }
        settled.runs.push(Run { list: own.iter().map(|&at| list[at].0).collect(), longhands: vec![longhand] });
        kept.push(own);
    }
    settled
}

impl<'a> Settled<'a> {
    /// All entries, one run after another. Nothing stands at the end of each
    /// run if there is more than the first.
    pub(super) fn steps(&self) -> impl Iterator<Item = Option<&Entry<'a>>> {
        let end = (!self.runs.is_empty()).then_some(None);
        self.list.iter().map(Some).chain(end).chain(self.runs.iter().flat_map(|run| run.list.iter().map(Some).chain([None])))
    }

    /// The four corners, each from the declarations that count for it.
    pub(super) fn corners(&self, mut read: impl FnMut(&[Entry<'a>]) -> [Option<Length>; 4]) -> [Option<Length>; 4] {
        let mut corners = read(&self.list);
        for run in &self.runs {
            let mut own = None;
            for &longhand in &run.longhands {
                if let Some(at) = radius::corner(LONGHANDS[longhand].name, false) { corners[at] = own.get_or_insert_with(|| read(&run.list))[at].clone(); }
            }
        }
        corners
    }

    /// Let code that reads many declarations at once take the values of each
    /// run for its longhands. It gets the base for every run anew.
    pub(super) fn each(&self, style: &mut Style, mut read: impl FnMut(&mut Style, &[Entry<'a>])) {
        let base = (!self.runs.is_empty()).then(|| style.clone());
        read(style, &self.list);
        for run in &self.runs {
            let Some(mut own) = base.clone() else { return };
            read(&mut own, &run.list);
            let mut status = Status::INITIAL;
            copy(&run.longhands, (style, &mut status), (&own, &Status::INITIAL));
        }
    }
}

/// What drawings have to know of shorthands that only count in part. They
/// read the text of the declarations.
pub(super) fn drawn_parts(settled: &Settled<'_>, style: &Style) -> Vec<Declaration> {
    let settings = FontSettings::default();
    settled.runs.iter().flat_map(|run| run.longhands.iter().map(move |&longhand| (run, longhand))).filter_map(|(run, longhand)| {
        let name = LONGHANDS[longhand].name;
        let value = match name {
            // Each part of this shorthand has the whole value.
            "marker-start" | "marker-mid" | "marker-end" => run.list.last().map_or("unset", |(_, declaration)| &declaration.value).to_owned(),
            "font-weight" => style.font_weight.to_string(),
            "font-family" => style.font_families.iter().map(ToString::to_string).collect::<Vec<_>>().join(","),
            name if font_settings::property(name) => style.font_settings.as_deref().unwrap_or(&settings).text(name)?,
            name if vertical_align::property(name) => vertical_align::text(name, (style.baseline_source, style.alignment_baseline, &style.baseline_shift, style.dominant_baseline))?,
            name => style.font_choice.text(style.italic, name)?,
        };
        Some(Declaration { name: name.into(), value, important: false, stylesheet: run.list.last().and_then(|(_, declaration)| declaration.stylesheet) })
    }).collect()
}

pub(super) fn copy(longhands: &[usize], to: (&mut Style, &mut Status), from: (&Style, &Status)) {
    for take in longhands.iter().filter_map(|&longhand| LONGHANDS[longhand].take) { take((&mut *to.0, &mut *to.1), from); }
}

/// The values of the main run while the others are read.
pub(super) struct Turns { start: (Style, Status), main: Option<(Style, Status)>, next: usize }

impl Turns {
    pub(super) fn new(settled: &Settled<'_>, style: &Style, status: Status) -> Option<Self> {
        (!settled.runs.is_empty()).then(|| Self { start: (style.clone(), status), main: None, next: 0 })
    }

    /// The end of a run.
    pub(super) fn turn(&mut self, settled: &Settled<'_>, style: &mut Style, status: &mut Status) {
        match &mut self.main {
            Some(main) => copy(&settled.runs[self.next - 1].longhands, (&mut main.0, &mut main.1), (style, status)),
            None => self.main = Some((style.clone(), *status)),
        }
        self.next += 1;
        (*style, *status) = if self.next > settled.runs.len() { self.main.take().unwrap_or_else(|| self.start.clone()) } else { self.start.clone() };
    }
}

#[cfg(test)]
#[path = "css_defaulting_tests.rs"]
pub(in crate::css) mod tests;
