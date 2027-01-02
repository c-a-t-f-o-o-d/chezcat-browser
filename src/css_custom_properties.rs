//! Finite unregistered custom properties for boxes, opaque colors and font-size.
//! https://www.w3.org/TR/css-variables-1/
//! Values inherit after substitution. Supported background shorthand URLs use
//! the existing image resource path; this adds no CSSOM expansion.
use super::*;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A longer value is invalid when it is used. A picture inside of a style sheet
/// is the longest value that pages have.
pub(super) const MAX_OUTPUT: usize = 2 * 1024 * 1024;
/// How deep the fallbacks of a value go, and how many layers of inherited
/// values are kept apart.
const MAX_DEPTH: usize = 32;

/// What the custom properties of one element may cost. One element that asks
/// for more has none, and the others keep theirs.
const ELEMENT: usize = 8 * 1024 * 1024;

pub(super) struct Budget {
    work: usize, copies: usize,
    used_work: usize, used_copies: usize,
    failed_work: bool, failed_copies: bool,
}
impl Default for Budget {
    fn default() -> Self { Self::with_remaining(8 * 1024 * 1024, 8 * 1024 * 1024) }
}
impl Budget {
    /// What the styles of a document may spend. Elements that set the same fifty
    /// properties of a style system again need tens of kilobytes each.
    pub(super) fn for_elements(count: usize) -> Self {
        let amount = (4 * ELEMENT).saturating_add(count.saturating_mul(64 * 1024));
        Self::with_remaining(amount, amount)
    }
    pub(super) fn with_remaining(work: usize, copies: usize) -> Self {
        Self { work, copies, used_work: 0, used_copies: 0, failed_work: false, failed_copies: false }
    }
    pub(super) fn remaining(&self) -> (usize, usize) { (self.work, self.copies) }
    pub(super) fn operation(&self, work: usize, copies: usize) -> Self {
        Self::with_remaining(self.work.min(work), self.copies.min(copies))
    }
    pub(super) fn usage(&self) -> (usize, usize, bool, bool) {
        (self.used_work, self.used_copies, self.failed_work, self.failed_copies)
    }
    pub(super) fn commit_operation(&mut self, operation: &Self) {
        if operation.failed_work || operation.failed_copies { self.work = 0; self.copies = 0; }
        else { self.work -= operation.used_work; self.copies -= operation.used_copies; }
    }
    pub(super) fn work(&mut self, amount: usize) -> Result<(), ()> {
        match self.work.checked_sub(amount) {
            Some(remaining)=>{self.used_work += amount; self.work=remaining;Ok(())},
            None=>{self.used_work += self.work; self.failed_work = true; self.work=0;self.copies=0;Err(())},
        }
    }
    pub(super) fn copy(&mut self, amount: usize) -> Result<(), ()> {
        self.work(amount)?;
        match self.copies.checked_sub(amount) {
            Some(remaining)=>{self.used_copies += amount; self.copies=remaining;Ok(())},
            None=>{self.used_copies += self.copies; self.failed_copies = true; self.work=0;self.copies=0;Err(())},
        }
    }
    fn text(&mut self, text: &str) -> Result<String, ()> { self.copy(text.len())?; Ok(text.to_owned()) }
}

#[derive(Clone, Default)]
pub(super) struct Variables {
    layer: Option<Arc<Layer>>, blocked: bool,
    /// The place of the element among its siblings, if the page asks for it.
    pub(super) place: Option<tree_counting::Place>,
}

// A parent's values are already computed. A child can shadow them, but can
// never change their substitutions or introduce a cycle back into the parent.
struct Layer {
    values: BTreeMap<String, Option<String>>,
    inherited: Option<Arc<Layer>>,
    depth: usize,
}
#[derive(Clone, Copy)]
enum Raw<'a> { Ready(Option<&'a str>), Tokens(&'a str) }
enum Part<'a> { Text(&'a str), Var(Cow<'a, str>, Option<&'a str>), Env(env::Use<'a>) }

/// Whether a name, without escapes, is that of a custom property.
pub(super) fn custom_name(name: &str) -> bool { name.len() > 2 && name.starts_with("--") }

/// Whether a value can use another property, or a variable of the window, at
/// all. Most have no bracket.
fn may_use(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.contains('\\') || text.match_indices('(').any(|(at, _)| at >= 3 && [b"var", b"env"].iter().any(|name| bytes[at - 3..at].eq_ignore_ascii_case(*name)))
}

/// The text of a value and the uses of other properties in it. The words of
/// strings and of addresses are no uses.
fn parts<'a>(text: &'a str, budget: &mut Budget) -> Result<Vec<Part<'a>>, ()> {
    if text.len() > MAX_OUTPUT { return Err(()); }
    budget.work(text.len())?;
    if !may_use(text) { budget.work(32)?; return Ok(vec![Part::Text(text)]); }
    if !syntax::whole(text) { return Err(()); }
    let (mut result, mut start) = (Vec::new(), 0);
    // One in the fallback of another one is a part of that.
    while let Some((which, begin, open)) = syntax::one_function(text, start, &syntax::SUBSTITUTED) {
        let (end, behind) = syntax::block(text, open);
        let inner = &text[open + 1..end];
        if syntax::SUBSTITUTED[which] == "env" {
            let used = env::read(inner).ok_or(())?;
            budget.work(64)?;
            result.push(Part::Text(&text[start..begin]));
            result.push(Part::Env(used));
            start = behind;
            continue;
        }
        let comma = syntax::find(inner, 0, |byte| byte == b',');
        let name = syntax::only_name(&inner[..comma]).filter(|name| custom_name(name)).ok_or(())?;
        let fallback = inner.get(comma + 1..);
        if fallback.is_some_and(|fallback| !syntax::whole(fallback)) { return Err(()); }
        budget.work(64)?;
        result.push(Part::Text(&text[start..begin]));
        result.push(Part::Var(name, fallback));
        start = behind;
    }
    budget.work(32)?;
    result.push(Part::Text(&text[start..]));
    Ok(result)
}
fn references<'a>(text: &'a str, out: &mut Vec<Cow<'a, str>>, depth: usize, budget: &mut Budget) -> Result<(), ()> {
    if depth > MAX_DEPTH { return Err(()); }
    for part in parts(text, budget)? {
        let fallback = match part {
            Part::Text(_) => None,
            Part::Env(used) => used.fallback,
            Part::Var(name, fallback) => {
                budget.work(size_of::<Cow<'_, str>>())?;
                out.push(name);
                fallback
            }
        };
        if let Some(fallback) = fallback { references(fallback, out, depth + 1, budget)?; }
    }
    Ok(())
}
pub(super) fn valid_syntax(text: &str) -> bool {
    (may_use(text) || text.len() <= MAX_OUTPUT && syntax::whole(text)) && references(text,&mut Vec::new(),0,&mut Budget::default()).is_ok()
}
/// Whether a value has a use of a custom property, of a variable of the
/// window or of a number of siblings, so that its meaning is only known when it is computed.
pub(super) fn has_var(text: &str) -> bool {
    tree_counting::counts(text) || may_use(text) && parts(text,&mut Budget::default()).is_ok_and(|parts|parts.iter().any(|p|!matches!(p,Part::Text(_))))
}

impl Variables {
    fn lookup(&self, name: &str, mut budget: Option<&mut Budget>) -> Result<Option<&str>, ()> {
        if self.blocked { return Err(()); }
        let mut next = self.layer.as_deref();
        while let Some(layer) = next {
            if let Some(meter) = budget.as_deref_mut() {
                meter.work(layer.values.len().ilog2() as usize + 1)?;
            }
            // An explicitly invalid value suppresses the inherited entry.
            if let Some(value) = layer.values.get(name) { return Ok(value.as_deref()); }
            next = layer.inherited.as_deref();
        }
        Ok(None)
    }
    pub(super) fn read(&self, name: &str) -> Result<Option<&str>, ComputedStyleUnavailable> {
        self.lookup(name, None).map_err(|_| ComputedStyleUnavailable)
    }
    pub(super) fn cascade<'a>(parent: &Self, declarations: impl Iterator<Item=&'a Declaration>, budget: &mut Budget) -> Self {
        Self::cascade_back(parent, declarations, budget).0
    }
    /// The same, with the names whose value became `revert` or `revert-layer`.
    /// Those that depend on another one of these are left out.
    pub(super) fn cascade_back<'a>(parent: &Self, declarations: impl Iterator<Item=&'a Declaration>, budget: &mut Budget) -> (Self, Vec<(String, String)>) {
        let blocked = || (Self { blocked:true,..Self::default() }, Vec::new());
        if budget.work.min(budget.copies) < ELEMENT {
            return Self::prepare(parent,declarations,budget).unwrap_or_else(|_|blocked());
        }
        let mut own = budget.operation(ELEMENT,ELEMENT);
        let result = Self::prepare(parent,declarations,&mut own);
        let (work,copies,..) = own.usage();
        budget.work -= work; budget.used_work += work;
        budget.copies -= copies; budget.used_copies += copies;
        result.unwrap_or_else(|_|blocked())
    }
    fn prepare<'a>(parent: &Self, declarations: impl Iterator<Item=&'a Declaration>, budget: &mut Budget) -> Result<(Self, Vec<(String, String)>),()> {
        if parent.blocked { return Err(()); }
        let mut local = BTreeMap::new();
        for declaration in declarations {
            budget.work(1)?;
            if custom_name(&declaration.name) {
                budget.work(64)?;
                let name = declaration.name.as_str();
                if !local.contains_key(name) { budget.copy(size_of::<(&str, &str)>())?; }
                local.insert(name, declaration.value.as_str());
            }
        }
        if local.is_empty() { return Ok((parent.clone(), Vec::new())); }

        // Reserve the ordered entries, graph, memo and retained map against
        // the shared job before allocating. Names and string payloads debit
        // their own bytes. Only winning local declarations require storage.
        let per_name = size_of::<(&str, Raw<'_>)>() + size_of::<Vec<usize>>()
            + 3 * size_of::<usize>() + 2
            + size_of::<Option<String>>() + size_of::<(String, Option<String>)>();
        budget.copy(local.len().saturating_mul(per_name).saturating_add(size_of::<Layer>()))?;
        let mut entries = Vec::with_capacity(local.len());
        for (name, text) in local {
            let raw = if text.eq_ignore_ascii_case("initial") { Raw::Ready(None) }
                else if text.eq_ignore_ascii_case("inherit") || text.eq_ignore_ascii_case("unset") {
                    Raw::Ready(parent.lookup(name, Some(budget))?)
                } else { Raw::Tokens(text) };
            entries.push((name, raw));
        }
        let mut edges = vec![Vec::new();entries.len()];
        let search_work = entries.len().ilog2() as usize + 1;
        for (index,(_,value)) in entries.iter().enumerate() {
            if let Raw::Tokens(text) = value {
                let mut refs = Vec::new(); references(text,&mut refs,0,budget)?;
                for name in refs {
                    budget.work(search_work)?;
                    if let Ok(target) = entries.binary_search_by_key(&&*name, |(key,_)|key) {
                        budget.copy(size_of::<usize>())?;
                        edges[index].push(target);
                    }
                }
            }
        }
        let (order, cyclic) = cycles(&edges, budget)?;
        // What a value uses comes before it in this order.
        let mut computed: Vec<Option<String>> = vec![None;entries.len()];
        let (mut back, mut open) = (Vec::new(), vec![false;entries.len()]);
        for index in order {
            if cyclic[index] { continue; }
            open[index] = edges[index].iter().any(|&target| open[target]);
            let value = match entries[index].1 {
                Raw::Ready(value) => value.map(|v|budget.text(v)).transpose()?,
                Raw::Tokens(text) => expand(text,budget,&mut |name,budget| {
                    budget.work(search_work)?;
                    match entries.binary_search_by_key(&name, |&(key,_)|key) {
                        Ok(next) => Ok(computed[next].as_deref()),
                        Err(_) => parent.lookup(name,Some(budget)),
                    }
                })?,
            };
            // A keyword that comes from `var()` has its usual meaning too.
            let word = value.as_deref().map(syntax::trim).filter(|word| word.len() <= 12 && matches!(entries[index].1, Raw::Tokens(_)));
            computed[index] = match word.map(str::to_ascii_lowercase).as_deref() {
                Some("initial") => None,
                Some(word @ ("inherit" | "unset" | "revert" | "revert-layer")) => {
                    if word.starts_with("revert") && !std::mem::replace(&mut open[index], true) { back.push((budget.text(entries[index].0)?, word.to_owned())); }
                    parent.lookup(entries[index].0, Some(budget))?.map(|value| budget.text(value)).transpose()?
                }
                _ => value,
            };
        }
        let mut values = BTreeMap::new();
        for ((name,_),value) in entries.iter().zip(computed) { values.insert(budget.text(name)?,value); }

        // Keep both lookup and recursive Arc destruction bounded even on
        // deeply nested content. Compact newest-first, preserving tombstones.
        let mut depth = parent.layer.as_ref().map_or(1, |layer| layer.depth + 1);
        let inherited = if depth <= MAX_DEPTH { parent.layer.clone() } else {
            let mut next = parent.layer.as_deref();
            while let Some(layer) = next {
                for (name, value) in &layer.values {
                    budget.work(values.len().ilog2() as usize + 1)?;
                    if !values.contains_key(name) {
                        budget.copy(size_of::<(String, Option<String>)>())?;
                        values.insert(budget.text(name)?, value.as_deref().map(|v|budget.text(v)).transpose()?);
                    }
                }
                next = layer.inherited.as_deref();
            }
            depth = 1;
            None
        };
        Ok((Self {layer:Some(Arc::new(Layer { values, inherited, depth })), blocked:false, place:parent.place}, back))
    }
    pub(super) fn substitute(&self,text:&str,budget:&mut Budget)->Result<Option<String>,()> {
        if self.blocked { return Err(()); }
        let value = expand(text,budget,&mut |name,budget|self.lookup(name,Some(budget)))?;
        // The sign between two joined words is a comment. Words with escapes are
        // written out as in other declarations.
        Ok(value.and_then(|value| {
            let value = if value.contains("/*") { without_comments(&value) } else { value };
            let value = if value.contains('\\') { syntax::plain(&value).into_owned() } else { value };
            match self.place {
                // The functions in a custom property are still words there.
                Some(place) if tree_counting::contains(&value) => tree_counting::counted(&value, place),
                _ => Some(value),
            }
        }))
    }
}

/// The order in which the values can be computed, and which of them use
/// themselves. These have no value.
/// https://www.w3.org/TR/css-variables-1/#cycles
fn cycles(edges: &[Vec<usize>], budget: &mut Budget) -> Result<(Vec<usize>, Vec<bool>), ()> {
    const NEW: usize = usize::MAX;
    let count = edges.len();
    let (mut found, mut low, mut active, mut cyclic) = (vec![NEW; count], vec![0; count], vec![false; count], vec![false; count]);
    let (mut order, mut open, mut path) = (Vec::with_capacity(count), Vec::new(), Vec::new());
    let mut next = 0;
    for first in 0..count {
        if found[first] != NEW { continue; }
        path.push((first, 0));
        while let Some((index, edge)) = path.last_mut() {
            let index = *index;
            budget.work(8)?;
            if *edge == 0 && found[index] == NEW {
                (found[index], low[index], active[index]) = (next, next, true);
                next += 1;
                open.push(index);
            }
            if let Some(&target) = edges[index].get(*edge) {
                *edge += 1;
                if found[target] == NEW { path.push((target, 0)); }
                else if active[target] { low[index] = low[index].min(found[target]); }
                continue;
            }
            path.pop();
            if let Some(&(user, _)) = path.last() { low[user] = low[user].min(low[index]); }
            if low[index] != found[index] { continue; }
            let from = open.iter().rposition(|&member| member == index).unwrap_or(0);
            let several = open.len() - from > 1;
            for member in open.drain(from..) {
                active[member] = false;
                cyclic[member] = several || edges[member].contains(&member);
                order.push(member);
            }
        }
    }
    Ok((order, cyclic))
}

/// A value with those of other properties in it, or nothing if one of them is
/// missing or the value gets too long.
fn expand<'v>(text: &str, budget: &mut Budget, lookup: &mut dyn FnMut(&str, &mut Budget) -> Result<Option<&'v str>, ()>) -> Result<Option<String>, ()> {
    let mut out = String::new();
    let mut last = syntax::Piece::Other;
    Ok(join(text, 0, &mut out, &mut last, budget, lookup)?.then_some(out))
}
fn join<'v>(text: &str, depth: usize, out: &mut String, last: &mut syntax::Piece, budget: &mut Budget,
    lookup: &mut dyn FnMut(&str, &mut Budget) -> Result<Option<&'v str>, ()>) -> Result<bool, ()> {
    if depth > MAX_DEPTH { return Ok(false); }
    for part in parts(text, budget)? {
        let (value, fallback) = match part {
            Part::Text(text) => (Some(text), None),
            Part::Env(used) => (used.value, used.fallback),
            Part::Var(name, fallback) => (lookup(&name, budget)?, fallback),
        };
        let Some(text) = value else {
            let Some(fallback) = fallback else { return Ok(false) };
            if !join(syntax::trim(fallback), depth + 1, out, last, budget, lookup)? { return Ok(false); }
            continue;
        };
        if text.is_empty() { continue; }
        let Some((first, end)) = syntax::pieces(text) else { continue };
        // Words from two places stay two words.
        let between = if last.joins(first) { "/**/" } else { "" };
        if out.len() + between.len() + text.len() > MAX_OUTPUT { return Ok(false); }
        budget.copy(between.len() + text.len())?;
        out.push_str(between);
        out.push_str(text);
        *last = end;
    }
    Ok(true)
}

pub(super) fn flex_alignment_property(name:&str)->bool {
    matches!(name,"place-content"|"justify-content"|"align-content"|"align-items"|"align-self")
}
pub(super) fn layout_property(name:&str)->bool{flex_alignment_property(name)||matches!(name,"caption-side"|"width"|"height"|"min-width"|"min-height"|"max-width"|"max-height"|"display"|"box-sizing"|"flex-grow"|"flex-shrink"|"flex-basis"|"flex"|"flex-direction"|"flex-wrap"|"flex-flow"|"gap"|"row-gap"|"column-gap")}
pub(super) fn inset_property(name:&str)->bool {
    matches!(name,"inset"|"top"|"right"|"bottom"|"left")
}
pub(super) fn border_property(name:&str)->bool {
    matches!(name,
        "border"|"border-top"|"border-right"|"border-bottom"|"border-left"|
        "border-width"|"border-style"|"border-color"|
        "border-top-width"|"border-right-width"|"border-bottom-width"|"border-left-width"|
        "border-top-style"|"border-right-style"|"border-bottom-style"|"border-left-style"|
        "border-top-color"|"border-right-color"|"border-bottom-color"|"border-left-color")
}
pub(super) fn box_property(name:&str)->bool {
    layout_property(name) || box_spacing::property(name) || scroll_margin::property(name) || scroll_padding::property(name) || border_property(name) || inset_property(name) || image_placement::property(name)
        || matches!(name,"background-color"|"background-image"|"background"|"border-spacing"|"color"|"font-size"|"list-style"|"list-style-type")
}
fn border_value(value:&str)->bool {
    parse_border(value).is_some()
}
pub(super) fn valid_box(name:&str,value:&str)->bool {
    if image_placement::property(name) {return image_placement::valid(name,value);}
    if scroll_margin::property(name) {return scroll_margin::valid(name,value);}
    if scroll_padding::property(name) {return scroll_padding::valid(name,value);}
    if flex_alignment_property(name) {return flex_alignment_value(name,value);}
    if inset_property(name) {
        return if name=="inset" {inset_values(value).is_some()} else {inset_length(value).is_some()};
    }
    if matches!(name,"width"|"height"|"min-width"|"min-height"|"flex-basis"){return sizing_keywords::size(value,Length::Auto).is_some();}
    if matches!(name,"max-width"|"max-height"){return sizing_keywords::maximum(value).is_some();}
    if name=="list-style-type"{return list_style::kind(value).is_some();}
    if name=="list-style"{return list_style::shorthand(value).is_some();}
    if name=="caption-side"{return matches!(value,"top"|"bottom");}
    if name=="border-spacing"{return border_spacing_value(value).is_some();}
    if name=="display"{return display::parse(value).is_some();}
    if name=="box-sizing"{return matches!(value,"content-box"|"border-box");}
    if matches!(name,"flex-grow"|"flex-shrink"){return flex_factor(value).is_some();}
    if name=="flex"{return flex_shorthand(value).is_some();}
    if name=="flex-direction"{return flex_direction(value).is_some();}
    if name=="flex-wrap"{return flex_wrap(value).is_some();}
    if name=="flex-flow"{return flex_flow_value(value).is_some();}
    if name=="gap"{return gap_values(value).is_some();}
    if matches!(name,"row-gap"|"column-gap"){return value=="normal"||max_sizing_value(value).is_some_and(|value|value.is_some());}
    if name=="font-size" {return font_size_length(value).is_some();}
    if name=="color" {return value=="currentcolor" || color(value).is_some();}
    if name=="background-color" {
        return value=="currentcolor" || background_color_value(value).is_some();
    }
    if matches!(name,"margin"|"padding") {return box_spacing::shorthand(value,name=="margin").is_some();}
    if name.starts_with("margin-") || name.starts_with("padding-") {
        return box_spacing::length(value,name.starts_with("margin-")).is_some();
    }
    if name=="border" || ["top","right","bottom","left"].iter().any(|side|name==format!("border-{side}")) {return border_value(value);}
    let Some(parts)=border_parts(value) else{return false;};
    let valid=|part:&str| if name.ends_with("-width") {border_length(part).is_some()}
        else if name.ends_with("-style") {matches!(part,"none"|"hidden"|"solid")}
        else {border_color_value(part).is_some()};
    let shorthand=matches!(name,"border-width"|"border-style"|"border-color");
    !parts.is_empty() && parts.len()<=if shorthand{4}else{1} && parts.iter().all(|part|valid(part))
}
pub(super) fn inherited_layout_length(value:Length,parent:&Style)->Length{
    let pixels=match value{Length::Calc(value)=>return value.inherited(parent).shortest(),Length::Math(value)=>return value.fixed(parent.font_size,parent.root_font_size,None),Length::Em(value)=>value as f64*parent.font_size as f64,Length::Rem(value)=>value as f64*parent.root_font_size as f64,_=>return value};
    Length::Px(pixels.clamp(-(f32::MAX as f64),f32::MAX as f64)as f32)
}
pub(super) fn reset_box(style:&mut Style,parent:&Style,name:&str,inherit:bool) {
    if image_placement::property(name) {image_placement::reset(style,parent,name,inherit);return;}
    let initial=Style::default(); let source=if inherit{parent}else{&initial};
    let length=|value|if inherit{inherited_layout_length(value,parent)}else{value};
    match name{
        "list-style"=>{list_style::take(style,source);return;},
        "list-style-type"=>{style.list_style=source.list_style.clone();return;},
        "caption-side"=>{style.caption_bottom=source.caption_bottom;return;},
        "border-spacing"=>{style.border_spacing=source.border_spacing.clone().map(length);return;},
        "background-image"=>{style.background_image=source.background_image.clone();return;},
        "width"=>{(style.width,style.sized[0])=(length(source.width.clone()),true);return;},"height"=>{(style.height,style.sized[1])=(length(source.height.clone()),true);return;},"min-width"=>{style.min_width=length(source.min_width.clone());return;},"min-height"=>{style.min_height=length(source.min_height.clone());return;},"max-width"=>{style.max_width=source.max_width.clone().map(length);return;},"max-height"=>{style.max_height=source.max_height.clone().map(length);return;},
        "display"=>{style.display=source.display;style.display_alias=source.display_alias;return;},"box-sizing"=>{style.border_box=source.border_box;return;},
        "flex-grow"=>{style.flex_grow=source.flex_grow;return;},"flex-shrink"=>{style.flex_shrink=source.flex_shrink;return;},"flex-basis"=>{style.flex_basis=length(source.flex_basis.clone());return;},"flex"=>{style.flex_grow=source.flex_grow;style.flex_shrink=source.flex_shrink;style.flex_basis=length(source.flex_basis.clone());return;},
        "flex-direction"=>{style.flex_direction=source.flex_direction;return;},"flex-wrap"=>{style.flex_wrap=source.flex_wrap;style.flex_wrap_reverse=source.flex_wrap_reverse;return;},"flex-flow"=>{style.flex_direction=source.flex_direction;style.flex_wrap=source.flex_wrap;style.flex_wrap_reverse=source.flex_wrap_reverse;return;},
        "place-content"=>{style.align_content=source.align_content;style.justify_content=source.justify_content;style.grid_auto_stretch=source.grid_auto_stretch;return;},
        "justify-content"=>{style.justify_content=source.justify_content;style.grid_auto_stretch=source.grid_auto_stretch;return;},"align-content"=>{style.align_content=source.align_content;return;},
        "align-items"=>{style.align_items=source.align_items;return;},"align-self"=>{style.align_self=source.align_self;return;},
        "gap"=>{style.gap=source.gap.clone().map(length);return;},"row-gap"=>{style.gap[0]=length(source.gap[0].clone());return;},"column-gap"=>{style.gap[1]=length(source.gap[1].clone());return;},_=>{},
    }
    if name=="color" {style.color=source.color;return;}
    if name=="font-size" {style.font_size=source.font_size;return;}
    if matches!(name,"background-color"|"background") {
        style.background=source.background;
        style.background_current_color=source.background_current_color;
        if name=="background" {
            style.background_clip=source.background_clip;
            style.background_origin=source.background_origin;
            style.background_image=source.background_image.clone();
            style.background_repeat=source.background_repeat;
            style.background_position=source.background_position.clone();
            style.background_size=source.background_size.clone();
        }
        return;
    }
    for (side,index) in [("top",0),("right",1),("bottom",2),("left",3)] {
        if name=="inset" || name==side {style.inset[index]=length(source.inset[index].clone());}
        if name=="margin" || name==format!("margin-{side}") {style.margin[index]=length(source.margin[index].clone());}
        if name=="scroll-margin" || name==format!("scroll-margin-{side}") {style.scroll_margin[index]=length(source.scroll_margin[index].clone());}
        if name=="scroll-padding" || name==format!("scroll-padding-{side}") {style.scroll_padding[index]=length(source.scroll_padding[index].clone());}
        if name=="padding" || name==format!("padding-{side}") {style.padding[index]=length(source.padding[index].clone());}
        let entire=name=="border" || name==format!("border-{side}");
        if entire || name=="border-width" || name==format!("border-{side}-width") {
            style.border_width[index]=if inherit && !source.border_solid[index] {Length::Px(0.0)}
                else {length(source.border_width[index].clone())};
        }
        if entire || name=="border-style" || name==format!("border-{side}-style") {style.border_solid[index]=source.border_solid[index];}
        if entire || name=="border-color" || name==format!("border-{side}-color") {
            style.border_color[index]=source.border_color[index];
            style.border_alpha[index]=source.border_alpha[index];
        }
    }
}
/// Preserve invalid-at-computed-value behavior while distinguishing a refused
/// finite substitution from a genuinely missing/cyclic or invalid value.
pub(super) fn apply_overflow(style:&mut Style,parent:&Style,declaration:&Declaration,variables:&Variables,budget:&mut Budget,
    known:&mut [bool;2],parent_known:[bool;2])->bool {
    if !overflow::property(&declaration.name) { return false; }
    if !has_var(&declaration.value) {
        overflow::apply_with_availability(style,parent,&declaration.name,declaration.value.trim(),known,parent_known);
        return true;
    }
    let result = variables.substitute(&declaration.value,budget);
    let available = result.is_ok();
    if !result.ok().flatten().is_some_and(|value| overflow::apply_with_availability(style,parent,&declaration.name,value.trim(),known,parent_known)) {
        overflow::apply_with_availability(style,parent,&declaration.name,"initial",known,parent_known);
        if !available { overflow::set_availability(&declaration.name,known,[false;2]); }
    }
    true
}

/// Use the renderer's finite font grammar once, keeping substitution refusal
/// distinct from an invalid/missing variable's inherited computed value.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_font_size(style:&mut Style,parent:&Style,declaration:&Declaration,variables:&Variables,budget:&mut Budget,known:&mut bool,parent_known:bool,root_known:bool) {
    apply_font_size_with_environment(style,parent,declaration,variables,budget,known,parent_known,root_known,glyph_units::Units::default())
}
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_font_size_with_environment<'u>(style:&mut Style,parent:&Style,declaration:&Declaration,variables:&Variables,budget:&mut Budget,known:&mut bool,parent_known:bool,root_known:bool,units:impl Into<glyph_units::Units<'u>>) {
    let units = units.into();
    let substituted;
    let source=if has_var(&declaration.value) {
        substituted=match variables.substitute(&declaration.value,budget) {
            Ok(Some(value))=>value,
            Ok(None)=>{style.font_size=parent.font_size;*known=parent_known;return;},
            Err(())=>{style.font_size=parent.font_size;*known=false;return;},
        };
        substituted.as_str()
    } else {declaration.value.as_str()};
    let calculated=math::contained(source);
    let (work,copies)=if calculated{sizing_math::cost(source)}else{(0,0)};
    // Fund the scans and temporary lowercase strings in this path and the
    // shared dimension readers before parsing, including ordinary literals.
    if budget.work(work.saturating_add(source.len().saturating_mul(8))).and_then(|_|budget.copy(copies.saturating_add(source.len().saturating_mul(3)))).is_err() {
        style.font_size=parent.font_size;*known=false;return;
    }
    let value=source.trim().to_ascii_lowercase();
    if let Some(length)=font_size_length(&value) {
        let size=font_size_computed(length,parent.font_size,style.root_font_size,units);
        style.font_size=size.unwrap_or(parent.font_size);
        *known=size.is_some() && font_size_available(&value,parent_known,root_known);
    } else if has_var(&declaration.value) {style.font_size=parent.font_size;*known=parent_known;}
}

#[cfg(test)]
pub(super) fn apply_box(style:&mut Style,parent:&Style,declaration:&Declaration,variables:&Variables,budget:&mut Budget)->bool {
    apply_box_with_parent(style,parent,declaration,variables,budget,true)
}
pub(super) fn apply_box_with_parent(style:&mut Style,parent:&Style,declaration:&Declaration,variables:&Variables,budget:&mut Budget,has_element_parent:bool)->bool {
    if !box_property(&declaration.name) || !has_var(&declaration.value) {return false;}
    if declaration.name=="font-size" {apply_font_size(style,parent,declaration,variables,budget,&mut true,true,true);return true;}
    // A var()-bearing declaration participates in the cascade before its
    // substituted grammar is known. Failure uses unset (the parent's computed
    // color/font-size or image-rendering for inherited properties, initial box components); it cannot
    // resurrect an earlier author declaration.
    let substituted=variables.substitute(&declaration.value,budget);
    let available=substituted.is_ok();
    let result=substituted.ok().flatten();
    let value=result.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let inherited=matches!(declaration.name.as_str(),"color"|"font-size")
        || matches!(declaration.name.as_str(),"image-rendering"|"caption-side"|"border-spacing"|"list-style"|"list-style-type") && has_element_parent;
    if math::contained(&value){let (work,copies)=sizing_math::cost(&value);if budget.work(work).and_then(|_|budget.copy(copies)).is_err(){reset_box(style,parent,&declaration.name,inherited);return true;}}
    if matches!(value.as_str(),"inherit"|"initial"|"unset") {
        // The finite background shorthand can inherit an existing single image
        // layer. Charge its URL copy independently of substituted token storage.
        if value=="inherit" && matches!(declaration.name.as_str(),"background"|"background-image")
            && budget.copy(parent.background_image.as_ref().map_or(0,|image|image.url.len())).is_err() {
            reset_box(style,parent,&declaration.name,false);
            if declaration.name=="background" {style.background_clip=None;style.background_origin=None;}
            return true;
        }
        let inherit=(value=="inherit" || (inherited && value=="unset"))
            && (!(border_property(&declaration.name) || inset_property(&declaration.name) || image_placement::property(&declaration.name) || flex_alignment_property(&declaration.name)) || has_element_parent);
        reset_box(style,parent,&declaration.name,inherit);
    } else if declaration.name=="background" {
        // Charge the new decoded resource backing before parsing. Preserve the
        // substituted spelling, including URL case, rather than the keyword copy.
        let raw=result.as_deref().unwrap_or("").trim();
        if budget.copy(raw.len()).is_err() {
            reset_box(style,parent,"background",false);
            style.background_clip=None;style.background_origin=None;
            return true;
        }
        if let Some(background)=background_shorthand::parse(raw) {
            background_shorthand::apply(style,background,declaration.stylesheet);
        } else {reset_box(style,parent,"background",false);}
    } else if declaration.name=="background-image" {
        // Addresses keep their case.
        let raw=result.as_deref().unwrap_or("").trim();
        style.background_image=if budget.copy(raw.len()).is_err() {None} else {background_image_url(raw)}
            .map(|url|BackgroundImage {url,stylesheet:declaration.stylesheet});
    } else if matches!(declaration.name.as_str(),"list-style"|"list-style-type") {
        // Names and texts keep their case.
        let raw=result.as_deref().unwrap_or("").trim();
        let found=if budget.copy(raw.len()).is_err() {false}
            else if declaration.name=="list-style" {list_style::shorthand(raw).map(|list|list.apply(style,declaration.stylesheet)).is_some()}
            else {list_style::kind(raw).map(|kind|style.list_style=kind).is_some()};
        if !found {reset_box(style,parent,&declaration.name,inherited);}
    } else if valid_box(&declaration.name,&value) {
        apply(style,parent,&Declaration {name:declaration.name.clone(),value,important:declaration.important,stylesheet:declaration.stylesheet},has_element_parent);
    } else {reset_box(style,parent,&declaration.name,inherited);}
    if !available && declaration.name=="background" {style.background_clip=None;style.background_origin=None;}
    true
}

#[cfg(test)]
#[path = "css_custom_property_tests.rs"]
mod value_tests;

// Exercise an actual substitution refusal independently of theme size.
#[cfg(test)]
pub(crate) fn overflowing_map() -> String {
    // Forty copies of a megabyte cost more than small documents may spend.
    format!("--large:{};{}", "x".repeat(MAX_OUTPUT / 2), (0..40).map(|n| format!("--over{n}:var(--large);")).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn styles(css:&str,body:&str)->(Document,Vec<Style>) {
        let doc=crate::html::parse(&format!("<html><head><style>{css}</style></head><body>{body}</body></html>"));
        let result=compute(&doc,&HashMap::new());(doc,result)
    }
    fn at<'a>(doc:&Document,styles:&'a[Style],name:&str)->&'a Style {
        &styles[(0..doc.nodes.len()).find(|&node|doc.attr(node,"id")==Some(name)).unwrap()]
    }
    #[test]
    fn custom_box_original_inherited_case_sensitive_padding_and_border_reduction() {
        let(doc,styles)=styles("#theme{--Pad:6px 10px;--pad:99px;--Stroke:2px solid #003366}#panel{width:80px;height:30px;padding:var(--Pad);border:var(--Stroke)}",
            "<div id=theme><div id=panel><a href=next style='display:block;width:20px;height:10px;background:#cc3300'></a></div></div>");
        let panel=at(&doc,&styles,"panel");
        assert_eq!(panel.padding,[Length::Px(6.0),Length::Px(10.0),Length::Px(6.0),Length::Px(10.0)]);
        assert_eq!(panel.border_width,[const { Length::Px(2.0) }; 4]);assert_eq!(panel.border_solid,[true;4]);assert_eq!(panel.border_color,[Some(0x003366);4]);
    }
    #[test]
    fn custom_box_cascade_finishes_before_use_and_inherits_computed_aliases() {
        let(doc,styles)=styles("#p{--x:4px;--alias:var(--x);--Priority:3px!important}#c{padding:var(--later);--later:var(--alias);--x:9px;border-width:var(--Priority);border-style:solid}#c{--later:var(--alias)}",
            "<div id=p><div id=c style='--Priority:8px'></div><div id=other style='padding:var(--alias)'></div></div>");
        assert_eq!(at(&doc,&styles,"c").padding,[const { Length::Px(4.0) }; 4]);
        // A child declaration wins over an inherited value regardless of the
        // parent's priority; importance is applied on the declaring element.
        assert_eq!(at(&doc,&styles,"c").border_width,[const { Length::Px(8.0) }; 4]);
        assert_eq!(at(&doc,&styles,"other").padding,[const { Length::Px(4.0) }; 4]);
    }
    #[test]
    fn custom_box_same_element_priority_specificity_and_inline_remain_ordered() {
        let(doc,styles)=styles("div{--p:1px}#c{--p:2px!important;--p:7px}#c{padding:var(--p)}",
            "<div id=c style='--p:8px'></div><div id=d style='--p:3px!important;padding:var(--p)'></div>");
        assert_eq!(at(&doc,&styles,"c").padding,[const { Length::Px(2.0) }; 4]);assert_eq!(at(&doc,&styles,"d").padding,[const { Length::Px(3.0) }; 4]);
    }
    #[test]
    fn custom_box_cycles_include_unused_fallbacks_and_invalid_dependencies_can_fall_back() {
        let(doc,styles)=styles("#c{--a:var(--b);--b:var(--a);padding:var(--a,5px)}#self{--x:var(--x,9px);padding:var(--x,4px)}#unused{--ok:2px;--x:var(--ok,var(--x));padding:var(--x,6px)}#dependent{--bad:var(--bad);--good:var(--bad,7px);padding:var(--good)}",
            "<div id=c></div><div id=self></div><div id=unused></div><div id=dependent></div>");
        for(name,value)in[("c",5.0),("self",4.0),("unused",6.0),("dependent",7.0)] {assert_eq!(at(&doc,&styles,name).padding,std::array::from_fn(|_| Length::Px(value)),"{name}");}
    }
    #[test]
    fn custom_box_overlapping_cycle_invalidates_the_entire_strong_component() {
        let(doc,styles)=styles("#c{--a:var(--b) var(--c);--b:var(--a);--c:var(--b,7px);padding:var(--c,5px)}#outside{--a:var(--b) var(--c);--b:var(--a);--c:var(--b,7px);--d:var(--c,6px);padding:var(--d)}",
            "<div id=c></div><div id=outside></div>");
        assert_eq!(at(&doc,&styles,"c").padding,[const { Length::Px(5.0) }; 4],"c is part of a->c->b->a, even after DFS finishes b");
        assert_eq!(at(&doc,&styles,"outside").padding,[const { Length::Px(6.0) }; 4],"a dependent outside the SCC may still use its fallback");
    }
    #[test]
    fn custom_box_empty_values_initial_inherit_unset_and_nested_fallback_are_distinct() {
        let(doc,styles)=styles("#p{--x:3px}#empty{--x:;padding:var(--x,9px)}#initial{--x:initial;padding:var(--x,4px)}#inherit{--x:inherit;padding:var(--x)}#unset{--x:unset;padding:var(--x)}#nested{padding:var(--missing,var(--other,2px 5px));border:var(--missing,2px solid #123456)}#blank{padding:var(--missing,)}",
            "<div id=p><div id=empty></div><div id=initial></div><div id=inherit></div><div id=unset></div><div id=nested></div><div id=blank></div></div>");
        for(name,value)in[("empty",0.0),("initial",4.0),("inherit",3.0),("unset",3.0),("blank",0.0)] {assert_eq!(at(&doc,&styles,name).padding,std::array::from_fn(|_| Length::Px(value)),"{name}");}
        assert_eq!(at(&doc,&styles,"nested").padding,[Length::Px(2.0),Length::Px(5.0),Length::Px(2.0),Length::Px(5.0)]);
        assert_eq!(at(&doc,&styles,"nested").border_color,[Some(0x123456);4]);
    }
    #[test]
    fn custom_box_substitution_cannot_join_tokens_or_revive_lower_cascade() {
        let(doc,styles)=styles("#c{--n:2;padding:9px;padding:var(--n)px;padding-left:3px;border:7px solid red;border:var(--missing)}#wrong{--x:solid;padding:8px;padding:var(--x)}#malformed{padding:9px;padding:var(not-custom)}#wide{padding:8px;padding:var(--missing,initial)}",
            "<div id=c></div><div id=wrong></div><div id=malformed></div><div id=wide></div>");
        let c=at(&doc,&styles,"c");assert_eq!(c.padding,[Length::Px(0.0),Length::Px(0.0),Length::Px(0.0),Length::Px(3.0)]);
        assert_eq!(c.border_width,[const { Length::Px(3.0) }; 4]);assert_eq!(c.border_solid,[false;4]);assert_eq!(c.border_color,[const { None }; 4]);
        assert_eq!(at(&doc,&styles,"wrong").padding,[const { Length::Px(0.0) }; 4]);assert_eq!(at(&doc,&styles,"malformed").padding,[const { Length::Px(9.0) }; 4]);assert_eq!(at(&doc,&styles,"wide").padding,[const { Length::Px(0.0) }; 4]);
    }
    #[test]
    fn custom_box_scanner_preserves_quoted_case_and_checks_nested_grammar() {
        let declarations=parse_declarations("--Case:'Mixed var(--missing)';--case:2px;--empty:;");
        let mut budget=Budget::default();let variables=Variables::cascade(&Variables::default(),declarations.iter(),&mut budget);
        assert_eq!(variables.read("--Case").unwrap(),Some("'Mixed var(--missing)'"));assert_eq!(variables.read("--empty").unwrap(),Some(""));
        for text in ["var(--x", "var(--x, var(no))", "var(--x])", "var(--x, [)"] {assert!(!valid_syntax(text),"{text}");}
        assert!(valid_syntax("var(--x, rgb(1,2,3))"));assert!(!has_var("'var(--x)'"));
    }
    #[test]
    fn large_theme_styles_components_with_local_overrides_and_inherited_aliases() {
        let palette = (0..2048).map(|n| format!("--tone-{n}:#123456;")).collect::<String>();
        let sheet = format!(":root{{{palette}--accent:var(--tone-2047);--pad:8px}}
            .card{{--tone-2047:#fedcba;--local:var(--accent);color:var(--local);background-color:var(--tone-2047);padding:var(--pad)}}
            #after{{color:var(--tone-2047);padding:var(--absent,7px)}}");
        let body = format!("{}<div id=after></div>", "<div class=card></div>".repeat(256));
        let (doc, computed) = styles(&sheet, &body);
        let cards = computed.iter().enumerate().filter(|(i,_)| doc.attr(*i, "class") == Some("card"));
        assert_eq!(cards.clone().count(), 256);
        for (_, card) in cards {
            assert_eq!(card.color, 0x123456);
            assert_eq!(card.background, Some(0xfedcba));
            assert_eq!(card.padding, [const { Length::Px(8.0) }; 4]);
        }
        assert_eq!(at(&doc,&computed,"after").color, 0x123456);
        assert_eq!(at(&doc,&computed,"after").padding, [const { Length::Px(7.0) }; 4]);
    }

    #[test]
    fn inherited_theme_work_is_local_and_layer_compaction_keeps_invalid_shadows() {
        let mut budget = Budget::default();
        let theme = (0..2048).map(|n| format!("--v{n}:1px;")).collect::<String>();
        let root = Variables::cascade(&Variables::default(),parse_declarations(&theme).iter(),&mut budget);
        let before = budget.remaining();
        let mut child = Variables::cascade(&root,parse_declarations("--v0:initial;--v1:var(--v1);--alias:var(--v2);").iter(),&mut budget);
        assert!(before.0 - budget.remaining().0 < theme.len());
        assert!(before.1 - budget.remaining().1 < theme.len());
        for i in 0..(MAX_DEPTH * 2) {
            let edit = parse_declarations(&format!("--v2:{i}px;--v3:unset;--v4:inherit;"));
            child = Variables::cascade(&child,edit.iter(),&mut budget);
            assert!(child.layer.as_ref().unwrap().depth <= MAX_DEPTH);
            assert_eq!(child.read("--v0"), Ok(None));
            assert_eq!(child.read("--v1"), Ok(None));
            assert_eq!(child.read("--alias").unwrap().unwrap().trim(), "1px");
            assert_eq!(child.read("--v2").unwrap().unwrap(), format!("{i}px"));
            for name in ["--v3","--v4","--v2047"] { assert_eq!(child.read(name), Ok(Some("1px"))); }
        }
        assert_eq!(root.read("--v0"), Ok(Some("1px")));
        assert_eq!(root.read("--v1"), Ok(Some("1px")));
    }

    #[test]
    fn custom_box_depth_output_map_and_job_allowances_fail_closed() {
        let decl=Declaration{name:"--x".into(),value:"2px".into(),important:false,stylesheet:None};
        let mut exhausted=Budget::with_remaining(0,0);
        assert!(Variables::cascade(&Variables::default(),[&decl].into_iter(),&mut exhausted).blocked);
        let many=overflowing_map();
        let declarations=parse_declarations(&many);assert!(Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default()).blocked);
        // A long chain of uses costs one step for each of them.
        let mut chain=String::new();for index in 0..3000 {chain.push_str(&format!("--n{index:04}:var(--n{:04});",index+1));}chain.push_str("--n3000:1px;");
        let declarations=parse_declarations_bounded(&chain,4000);let variables=Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default());
        assert_eq!(variables.read("--n0000"),Ok(Some("1px")));
        // A value that doubles without end has none, and the others stay.
        let mut doubling=String::from("--n0:1px;--other:2px;");for index in 1..=40 {doubling.push_str(&format!("--n{index}:var(--n{0}) var(--n{0});",index-1));}
        let declarations=parse_declarations(&doubling);let variables=Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default());
        assert_eq!(variables.read("--n10").unwrap().unwrap().len(),4*1024-1);assert_eq!(variables.read("--n19").unwrap().unwrap().len(),2*1024*1024-1);
        assert_eq!(variables.read("--n20"),Ok(None));assert_eq!(variables.read("--n40"),Ok(None));assert_eq!(variables.read("--other"),Ok(Some("2px")));
        let mut large=String::new();for index in 0..40 {large.push_str(&format!("--n{index}:{};","x".repeat(2000)));}
        let declarations=parse_declarations(&large);
        assert!(Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::with_remaining(8 * 1024 * 1024, 64 * 1024)).blocked);
        assert!(!Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default()).blocked);
        let mut budget=Budget::with_remaining(10000,0);assert!(Variables::default().substitute("var(--missing,2px)",&mut budget).is_err());
    }

    #[test]
    fn background_variable_exhausted_and_blocked_allowances_reset_without_resource_growth() {
        let declaration=Declaration{name:"background-color".into(),value:"var(--missing,#0d6efd)".into(),important:false,stylesheet:None};
        let mut style=Style::default();style.background=Some(0xff0000);style.background_current_color=true;style.padding=[const { Length::Px(7.0) }; 4];style.border_alpha=[51;4];
        assert!(apply_box(&mut style,&Style::default(),&declaration,&Variables::default(),&mut Budget::with_remaining(0,0)));
        assert_eq!(style.background,None);assert!(!style.background_current_color);assert_eq!(style.padding,[const { Length::Px(7.0) }; 4]);assert_eq!(style.border_alpha,[51;4]);
        let many=overflowing_map();
        let declarations=parse_declarations(&many);let blocked=Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default());
        assert!(blocked.blocked);style.background=Some(0xff0000);
        assert!(apply_box(&mut style,&Style::default(),&declaration,&blocked,&mut Budget::default()));assert_eq!(style.background,None);
        let mut parent=Style::default();parent.background=Some(0x112233);
        parent.background_image=Some(BackgroundImage{url:"ParentCase".repeat(128),stylesheet:Some(17)});parent.background_repeat=[false;2];parent.background_size=BackgroundSize::Cover;
        let inherit=Declaration{name:"background".into(),value:"var(--missing,inherit)".into(),important:false,stylesheet:None};
        style.background=Some(0xff0000);style.background_current_color=true;style.background_image=Some(BackgroundImage{url:"OldCase.ppm".into(),stylesheet:Some(9)});
        assert!(apply_box(&mut style,&parent,&inherit,&Variables::default(),&mut Budget::with_remaining(10000,64)));
        assert_eq!(style.background,None);assert!(!style.background_current_color);assert_eq!(style.background_image,None);assert_eq!(style.background_repeat,[true;2]);assert_eq!(style.background_size,BackgroundSize::Auto);
        assert_eq!(parent.background_image.as_ref().unwrap().url,"ParentCase".repeat(128));
    }

    #[test]
    fn color_variable_consumer_limits_inherit_without_mutating_other_style_components() {
        let declaration=Declaration{name:"color".into(),value:"var(--missing,#ffffff)".into(),important:false,stylesheet:None};
        let mut parent=Style::default();parent.color=0x112233;
        let mut style=Style::default();style.color=0xff0000;style.background=Some(0x0d6efd);style.background_current_color=true;
        style.background_image=Some(BackgroundImage{url:"KeptCase.ppm".into(),stylesheet:Some(17)});style.background_size=BackgroundSize::Contain;
        style.padding=[const { Length::Px(7.0) }; 4];style.border_color=[Some(0);4];style.border_alpha=[51;4];style.font_families=vec!["monospace".into()];style.font_size=19.0;
        let snapshot=style.clone();
        assert!(apply_box(&mut style,&parent,&declaration,&Variables::default(),&mut Budget::with_remaining(0,0)));assert_eq!(style.color,0x112233);
        let many=overflowing_map();
        let declarations=parse_declarations(&many);let blocked=Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default());assert!(blocked.blocked);
        style.color=0xff0000;assert!(apply_box(&mut style,&parent,&declaration,&blocked,&mut Budget::default()));assert_eq!(style.color,0x112233,"Blocked maps cannot revive author red or use an unbudgeted white fallback");
        style.color=0xff0000;assert!(apply_box(&mut style,&parent,&declaration,&Variables::default(),&mut Budget::with_remaining(10000,0)));assert_eq!(style.color,0x112233);
        assert_eq!(style.background,snapshot.background);assert_eq!(style.background_current_color,snapshot.background_current_color);assert_eq!(style.background_image,snapshot.background_image);assert_eq!(style.background_size,snapshot.background_size);
        assert_eq!(style.padding,snapshot.padding);assert_eq!(style.border_color,snapshot.border_color);assert_eq!(style.border_alpha,snapshot.border_alpha);assert_eq!(style.font_families,snapshot.font_families);assert_eq!(style.font_size,snapshot.font_size);
        assert_eq!(parent.color,0x112233);
    }

    #[test]
    fn font_size_variable_existing_allowances_inherit_without_growing_other_style_state() {
        let declaration=Declaration{name:"font-size".into(),value:"var(--missing,24px)".into(),important:false,stylesheet:None};
        let mut parent=Style::default();parent.font_size=18.0;
        let mut style=Style::default();style.font_size=99.0;style.root_font_size=32.0;style.font_families=vec!["Geometry".into()];style.font_weight=700;style.italic=true;style.line_height=LineHeight::Factor(2.0);
        style.color=0x123456;style.background=Some(0x0d6efd);style.background_image=Some(BackgroundImage{url:"KeptCase.ppm".into(),stylesheet:Some(17)});style.padding=[const { Length::Px(7.0) }; 4];style.border_alpha=[51;4];
        let snapshot=style.clone();
        for mut budget in [Budget::with_remaining(0,0),Budget::with_remaining(10000,0)] {
            style.font_size=99.0;assert!(apply_box(&mut style,&parent,&declaration,&Variables::default(),&mut budget));assert_eq!(style.font_size,18.0);
        }
        let many=overflowing_map();
        let declarations=parse_declarations(&many);let blocked=Variables::cascade(&Variables::default(),declarations.iter(),&mut Budget::default());assert!(blocked.blocked);
        style.font_size=99.0;assert!(apply_box(&mut style,&parent,&declaration,&blocked,&mut Budget::default()));assert_eq!(style.font_size,18.0,"Blocked variable maps cannot revive author99px or an unbudgeted24px fallback");
        assert_eq!(style.root_font_size,snapshot.root_font_size);assert_eq!(style.font_families,snapshot.font_families);assert_eq!(style.font_weight,snapshot.font_weight);assert_eq!(style.italic,snapshot.italic);assert!(matches!(style.line_height,LineHeight::Factor(value)if value==2.0));
        assert_eq!(style.color,snapshot.color);assert_eq!(style.background,snapshot.background);assert_eq!(style.background_image,snapshot.background_image);assert_eq!(style.padding,snapshot.padding);assert_eq!(style.border_alpha,snapshot.border_alpha);assert_eq!(parent.font_size,18.0);
    }
}

#[cfg(test)]
mod font_readback_tests {
    use super::*;
    #[test]
    fn computed_font_size_substitution_refusal_and_relative_availability_recover_truthfully() {
        let mut parent=Style::default();parent.font_size=18.0;let mut style=Style::default();let mut known=true;
        let mut declaration=Declaration{name:"font-size".into(),value:"var(--missing,24px)".into(),important:false,stylesheet:None};
        apply_font_size(&mut style,&parent,&declaration,&Variables::default(),&mut Budget::with_remaining(0,0),&mut known,true,true);
        assert!(!known);assert_eq!(style.font_size,18.0);
        for (value,parent_known,root_known,expected) in [("2em",false,true,false),("1rem",false,true,true),("1rem",true,false,false),("24px",false,false,true),("inherit",false,true,false)] {
            declaration.value=value.into();apply_font_size(&mut style,&parent,&declaration,&Variables::default(),&mut Budget::default(),&mut known,parent_known,root_known);assert_eq!(known,expected,"{value}");
        }
        declaration.value="var(--missing,24px)".into();apply_font_size(&mut style,&parent,&declaration,&Variables::default(),&mut Budget::default(),&mut known,true,true);
        assert!(known);assert_eq!(style.font_size,24.0);
    }
}
