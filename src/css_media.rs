//! Media of the screen and a checked, nonrecursive conditional walk.
//! No DOM/JavaScript API or network request is created by this module.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover { Unknown, None, Hover }

/// Host-owned CSS-pixel viewport captured for this document. The Windows App's
/// current desktop-mouse profile selects Hover; tests can select None. This is
/// a declared primary-input profile, not detection of attached touch hardware.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaEnvironment {
    pub width: f64,
    pub height: f64,
    pub hover: Hover,
}

impl MediaEnvironment {
    pub fn desktop_viewport(width: i32, height: i32, zoom: f32) -> Self {
        let zoom = if zoom.is_finite() { zoom.clamp(0.25, 5.0) } else { 1.0 };
        let css = |pixels: i32| f64::from(pixels.clamp(1, 16_384)) / f64::from(zoom);
        Self { width: css(width), height: css(height), hover: Hover::Hover }
    }
    /// Whether the `media` of a source of a picture matches at this density, or
    /// nothing if no query does and one of them cannot be read.
    pub(crate) fn picture_media(self, value: &str, density: f64) -> Option<bool> {
        let (mut empty, mut any, mut unread) = (true, false, false);
        condition::queries_at(value, Some(self).filter(|window| window.valid()), Some(density), false, |now, _, _| {
            empty = false;
            any |= now == Some(true);
            unread |= now.is_none();
        });
        if empty || any { Some(true) } else if unread { None } else { Some(false) }
    }
    /// Whether a condition of `sizes` is true, or nothing if it cannot be read.
    pub(crate) fn picture_condition(self, value: &str, density: f64) -> Option<bool> { condition::condition(value, self, density) }
    pub(super) fn valid(self) -> bool {
        self.width.is_finite() && self.height.is_finite() && self.width >= 0.0 && self.height >= 0.0
    }
}

use super::selector_names::Namespaces;
use super::supports;
use super::syntax::{self, space, trim};

fn word(text: &str) -> Option<(&str, &str)> {
    let end = text.bytes().take_while(|byte| byte.is_ascii_alphabetic() || *byte == b'-').count();
    (end != 0).then(|| (&text[..end], &text[end..]))
}

#[path = "css_media_condition.rs"]
mod condition;

pub(super) fn serialize_list(source: &str) -> String {
    let mut output = String::new();
    condition::queries(source, None, true, |_, _, text| {
        if !output.is_empty() { output.push_str(", "); }
        output.push_str(text);
    });
    output
}

/// Whether a list of queries, of a rule, script or `media` attribute, matches in
/// this window. One without a query matches always.
pub(super) fn matches(value: &str, environment: Option<MediaEnvironment>) -> bool {
    let mut empty = true;
    let mut any = false;
    condition::queries(value, environment.filter(|window| window.valid()), false, |now, _, _| { empty = false; any |= now == Some(true); });
    empty || any
}

/// Whether it would match in some window.
pub(crate) fn media_can_match(value: &str) -> bool {
    let mut empty = true;
    let mut any = false;
    condition::queries(value, None, false, |_, ever, _| { empty = false; any |= ever; });
    empty || any
}

pub(super) fn is_media(prelude: &str) -> Option<&str> {
    let text = trim(prelude).strip_prefix('@')?;
    let (name, rest) = word(text)?;
    name.eq_ignore_ascii_case("media").then(|| trim(rest))
}

/// Layer identities span the document's author sheets. Zero is the implicit
/// outer layer. Each parent keeps its children in first-declaration order.
#[derive(Default)]
pub(crate) struct Layers {
    names: std::collections::HashMap<(usize, String), usize>,
    children: Vec<Vec<usize>>,
}

impl Layers {
    fn child(&mut self, parent: usize, name: Option<&str>) -> usize {
        if self.children.is_empty() {
            self.children.push(Vec::new());
        }
        let next = self.children.len();
        if let Some(name) = name {
            let id = *self.names.entry((parent, name.to_owned())).or_insert(next);
            if id != next {
                return id;
            }
        }
        self.children[parent].push(next);
        self.children.push(Vec::new());
        next
    }

    /// The layer with this path inside of another one. Without a name it is a
    /// new one each time.
    pub(crate) fn register(&mut self, parent: usize, path: &[String]) -> usize {
        if path.is_empty() {
            return self.child(parent, None);
        }
        path.iter().fold(parent, |layer, part| self.child(layer, Some(part)))
    }

    // A layer's own rules follow all its nested layers. Assign compact
    // priorities without recursion, even for deeply nested dotted names.
    pub(super) fn finish(self, rules: &mut [super::Rule]) {
        let ranks = self.ranks();
        if ranks.is_empty() { return; }
        for rule in rules {
            rule.layer = ranks[rule.layer];
        }
    }

    /// The priority of each layer, or nothing if there is only the outer one.
    pub(crate) fn ranks(self) -> Vec<usize> {
        if self.children.is_empty() {
            return Vec::new();
        }
        let mut ranks = vec![0; self.children.len()];
        let mut stack = vec![(0, false)];
        let mut rank = 0;
        while let Some((id, done)) = stack.pop() {
            if done {
                ranks[id] = rank;
                rank += 1;
            } else {
                stack.push((id, true));
                stack.extend(self.children[id].iter().rev().map(|&child| (child, false)));
            }
        }
        ranks
    }
}

/// The paths of the layers that a rule names, or nothing for another or an
/// invalid rule. A block without a name has one empty path.
pub(crate) fn layer_names(header: &str, statement: bool) -> Option<Vec<Vec<String>>> {
    let text = trim(header);
    let (_, end) = syntax::name_at(text.strip_prefix('@')?, 0).filter(|(name, _)| name.eq_ignore_ascii_case("layer"))?;
    listed_names(&text[end + 1..], statement)
}

/// The one name of the layer of an import.
pub(super) fn import_layer(text: &str) -> Option<&str> {
    listed_names(text, false).filter(|paths| !paths[0].is_empty()).map(|_| trim(text))
}

fn listed_names(text: &str, statement: bool) -> Option<Vec<Vec<String>>> {
    let gap = |mut at: usize| loop {
        at += text[at..].bytes().take_while(|&byte| space(byte)).count();
        match syntax::comment_end(text.as_bytes(), at) { Some(end) => at = end, None => return at }
    };
    let comments = |mut at: usize| { while let Some(end) = syntax::comment_end(text.as_bytes(), at) { at = end; } at };
    let mut at = gap(0);
    let mut paths = vec![Vec::new()];
    if at == text.len() { return (!statement).then_some(paths); }
    loop {
        let (name, end) = syntax::name_at(text, at)?;
        // Every keyword that all properties take is reserved.
        if ["initial", "inherit", "unset", "revert", "revert-layer"].iter().any(|word| name.eq_ignore_ascii_case(word)) { return None; }
        paths.last_mut()?.push(name.into_owned());
        at = comments(end);
        if text.as_bytes().get(at) == Some(&b'.') { at = comments(at + 1); continue; }
        at = gap(at);
        match text.as_bytes().get(at) {
            None => return Some(paths),
            Some(b',') if statement => { at = gap(at + 1); paths.push(Vec::new()); }
            _ => return None,
        }
    }
}

// A dotted path or statement can introduce many layers without another
// opening brace. Charge every component to the same document rule budget.
fn charge_layers(paths: &[Vec<String>], blocks: &mut usize, maximum: usize, block: bool) -> Result<(), String> {
    let count = paths.iter().map(Vec::len).sum::<usize>().saturating_sub(usize::from(block));
    *blocks = blocks.checked_add(count).filter(|n| *n <= maximum)
        .ok_or_else(|| format!("Complete stylesheet refused: document parser block allowance {maximum} reached."))?;
    Ok(())
}

/// Admission visits every container and leaf, including inactive rules,
/// without needing a registry of layer names.
pub(super) fn walk(source: &str, maximum_blocks: usize, environment: Option<MediaEnvironment>,
    mut visit: impl FnMut(&str, &str, bool) -> bool) -> Result<usize, String> {
    walk_layered(source, maximum_blocks, environment, None, |prelude, body, active, _, _| {
        visit(prelude, body, active)
    })
}

pub(super) fn walk_layered(source: &str, maximum_blocks: usize, environment: Option<MediaEnvironment>,
    mut layers: Option<&mut Layers>,
    mut visit: impl FnMut(&str, &str, bool, usize, &Namespaces) -> bool) -> Result<usize, String> {
    let mut layer = 0;
    let mut names = std::rc::Rc::new(Namespaces::of(source));
    // A sheet repeats a few conditions many times.
    let mut known = std::collections::HashMap::new();
    let mut supported = std::collections::HashMap::new();
    let mut at = 0usize;
    let mut blocks = 0usize;
    let mut parents = Vec::new();
    let mut active = true;
    while let Some(rule) = syntax::rule(source, at, !parents.is_empty()) {
        let (start, open, possible) = match rule {
            syntax::Rule::Close(behind) => {
                if let Some((outer, above, sheet)) = parents.pop() {
                    (active, layer) = (outer, above);
                    if let Some(sheet) = sheet { names = sheet; supported.clear(); }
                }
                at = behind;
                continue;
            }
            // A statement may end with the text or with the block around it.
            syntax::Rule::Statement(start, end, behind) => {
                at = behind;
                if source.as_bytes()[start] == b'@' {
                    if let Some(paths) = layer_names(&source[start..end], true) {
                        charge_layers(&paths, &mut blocks, maximum_blocks, false)?;
                        if let Some(registry) = layers.as_deref_mut().filter(|_| active) {
                            for path in &paths { registry.register(layer, path); }
                        }
                    }
                }
                continue;
            }
            syntax::Rule::Block(start, open, possible) => (start, open, possible),
        };
        // An imported sheet stands here, with namespaces of its own.
        let own = (source.as_bytes()[start] == b'@').then(|| syntax::name_at(source, start + 1)).flatten()
            .and_then(|(name, end)| Namespaces::of_scope(&name, &source[end..open]));
        if let Some(own) = own {
            at = open + 1;
            parents.try_reserve(1).map_err(|_| "CSS conditional stack allocation failed.")?;
            parents.push((active, layer, Some(std::mem::replace(&mut names, own.into()))));
            supported.clear();
            continue;
        }
        blocks = blocks.checked_add(1).filter(|count| *count <= maximum_blocks)
            .ok_or_else(|| format!("Complete stylesheet refused: document parser block allowance {maximum_blocks} reached."))?;
        // The name of an at-rule may have escapes in it.
        let header = (source.as_bytes()[start] == b'@').then(|| syntax::plain(&super::without_comments(&source[start..open])).into_owned());
        let prelude = header.as_deref().unwrap_or(&source[start..open]);
        let condition = header.as_deref().and_then(is_media);
        // What stands in brackets keeps its escapes and strings.
        let feature = header.as_deref().and_then(|_| syntax::name_at(source, start + 1))
            .filter(|(name, _)| name.eq_ignore_ascii_case("supports")).map(|(_, end)| &source[end..open]);
        let name = header.as_deref().and_then(|_| layer_names(&source[start..open], false));
        if condition.is_some() || feature.is_some() || name.is_some() {
            at = open + 1;
            if !visit(prelude, "", active, layer, &names) { return Ok(blocks); }
            parents.try_reserve(1).map_err(|_| "CSS conditional stack allocation failed.")?;
            parents.push((active, layer, None));
            if let Some(condition) = condition {
                active = active && match known.get(condition) {
                    Some(&matched) => matched,
                    None => {
                        let matched = matches(condition, environment);
                        known.insert(condition.to_owned(), matched);
                        matched
                    }
                };
            } else if let Some(feature) = feature {
                active = active && *supported.entry(feature).or_insert_with(|| supports::rule_in(feature, &names));
            } else if let Some(name) = name {
                charge_layers(&name, &mut blocks, maximum_blocks, true)?;
                if let Some(registry) = layers.as_deref_mut().filter(|_| active) {
                    layer = registry.register(layer, &name[0]);
                }
            }
            continue;
        }
        let (end, behind) = syntax::block(source, open);
        at = behind;
        if possible && !visit(prelude, &source[open + 1..end], active, layer, &names) { return Ok(blocks); }
    }
    Ok(blocks)
}
