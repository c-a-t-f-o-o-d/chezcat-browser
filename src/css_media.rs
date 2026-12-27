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

fn space(byte: u8) -> bool { matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c) }
fn trim(text: &str) -> &str { text.trim_matches(|c: char| c.is_ascii() && space(c as u8)) }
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
pub(super) struct Layers {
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

    fn register(&mut self, parent: usize, name: &str) -> usize {
        if name.is_empty() {
            return self.child(parent, None);
        }
        name.split('.').fold(parent, |layer, part| self.child(layer, Some(part)))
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
    pub(super) fn ranks(self) -> Vec<usize> {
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

fn layer_names(prelude: &str, statement: bool) -> Option<&str> {
    let text = trim(prelude);
    if !text.get(..6)?.eq_ignore_ascii_case("@layer") {
        return None;
    }
    let rest = &text[6..];
    if rest.as_bytes().first().is_some_and(|b| !space(*b)) {
        return None;
    }
    let names = trim(rest);
    if names.is_empty() {
        return (!statement).then_some(names);
    }
    if !statement && names.contains(',') {
        return None;
    }
    for part in names.split(',').flat_map(|name| trim(name).split('.')) {
        let first = part.strip_prefix('-').unwrap_or(part).as_bytes().first()?;
        if !(first.is_ascii_alphabetic() || matches!(*first, b'_' | b'-') || !first.is_ascii())
            || !part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_') || !b.is_ascii())
            || ["initial", "inherit", "unset", "revert", "revert-layer", "default"]
                .iter().any(|word| part.eq_ignore_ascii_case(word))
        {
            return None;
        }
    }
    Some(names)
}

// A dotted path or statement can introduce many layers without another
// opening brace. Charge every component to the same document rule budget.
fn charge_layers(names: &str, blocks: &mut usize, maximum: usize, block: bool) -> Result<(), String> {
    let count = names.bytes().filter(|b| matches!(*b, b'.' | b',')).count() + usize::from(!block);
    *blocks = blocks.checked_add(count).filter(|n| *n <= maximum)
        .ok_or_else(|| format!("Complete stylesheet refused: document parser block allowance {maximum} reached."))?;
    Ok(())
}

/// Admission visits every container and leaf, including inactive rules,
/// without needing a registry of layer names.
pub(super) fn walk(source: &str, maximum_blocks: usize, environment: Option<MediaEnvironment>,
    mut visit: impl FnMut(&str, &str, bool) -> bool) -> Result<usize, String> {
    walk_layered(source, maximum_blocks, environment, None, |prelude, body, active, _| {
        visit(prelude, body, active)
    })
}

pub(super) fn walk_layered(source: &str, maximum_blocks: usize, environment: Option<MediaEnvironment>,
    mut layers: Option<&mut Layers>,
    mut visit: impl FnMut(&str, &str, bool, usize) -> bool) -> Result<usize, String> {
    let mut layer = 0;
    // A sheet repeats a few conditions many times.
    let mut known = std::collections::HashMap::new();
    let text = source;
    let bytes = text.as_bytes();
    let mut at = 0usize;
    let mut blocks = 0usize;
    let mut parents = Vec::new();
    let mut active = true;
    while at < bytes.len() {
        loop {
            while bytes.get(at).is_some_and(|b| space(*b)) { at += 1; }
            if !super::selector_comments::skip(bytes, &mut at) { break; }
        }
        if at == bytes.len() { break; }
        if bytes[at] == b'}' {
            if let Some(parent) = parents.pop() { (active, layer) = parent; }
            at += 1;
            continue;
        }
        let start = at;
        let mut quote = 0u8;
        let mut parentheses = 0usize;
        let mut brackets = 0usize;
        while at < bytes.len() {
            let byte = bytes[at];
            if quote != 0 {
                if byte == b'\\' { at = (at + 2).min(bytes.len()); continue; }
                if byte == quote { quote = 0; }
            } else if super::selector_comments::skip(bytes, &mut at) { continue; }
            else if byte == b'\\' { at = (at + 2).min(bytes.len()); continue; }
            else if matches!(byte, b'\'' | b'"') { quote = byte; }
            else if byte == b'(' { parentheses = parentheses.checked_add(1).ok_or("CSS media parenthesis overflow.")?; }
            else if byte == b')' { parentheses = parentheses.saturating_sub(1); }
            else if byte == b'[' { brackets = brackets.checked_add(1).ok_or("CSS media bracket overflow.")?; }
            else if byte == b']' { brackets = brackets.saturating_sub(1); }
            else if parentheses == 0 && brackets == 0 && matches!(byte, b'{' | b';' | b'}') { break; }
            at += 1;
        }
        if bytes.get(at) != Some(&b'{') {
            // A statement may end at EOF or at the end of its parent block.
            // Leave the closing brace for the parent stack on the next pass.
            let semicolon = bytes.get(at) == Some(&b';');
            if bytes[start] == b'@' && (semicolon || at == bytes.len() || !parents.is_empty()) {
                let header = super::without_comments(&text[start..at]);
                if let Some(names) = layer_names(&header, true) {
                    charge_layers(names, &mut blocks, maximum_blocks, false)?;
                    if let Some(registry) = layers.as_deref_mut().filter(|_| active) {
                        for name in names.split(',') {
                            registry.register(layer, trim(name));
                        }
                    }
                }
            }
            if semicolon { at += 1; }
            continue;
        }
        let prelude = &text[start..at];
        at += 1;
        blocks = blocks.checked_add(1).filter(|count| *count <= maximum_blocks)
            .ok_or_else(|| format!("Complete stylesheet refused: document parser block allowance {maximum_blocks} reached."))?;
        let media_prelude = prelude.starts_with('@').then(|| super::without_comments(prelude));
        let condition = media_prelude.as_deref().and_then(is_media);
        let name = media_prelude.as_deref().and_then(|p| layer_names(p, false));
        if condition.is_some() || name.is_some() {
            if !visit(prelude, "", active, layer) { return Ok(blocks); }
            parents.try_reserve(1).map_err(|_| "CSS conditional stack allocation failed.")?;
            parents.push((active, layer));
            if let Some(condition) = condition {
                active = active && match known.get(condition) {
                    Some(&matched) => matched,
                    None => {
                        let matched = matches(condition, environment);
                        known.insert(condition.to_owned(), matched);
                        matched
                    }
                };
            } else if let Some(name) = name {
                charge_layers(name, &mut blocks, maximum_blocks, true)?;
                if let Some(registry) = layers.as_deref_mut().filter(|_| active) {
                    layer = registry.register(layer, name);
                }
            }
            continue;
        }
        let body_start = at;
        let mut depth = 1usize;
        quote = 0;
        while at < bytes.len() && depth != 0 {
            let byte = bytes[at];
            if quote != 0 {
                if byte == b'\\' { at = (at + 2).min(bytes.len()); continue; }
                if byte == quote { quote = 0; }
            } else if super::selector_comments::skip(bytes, &mut at) { continue; }
            else if byte == b'\\' { at = (at + 2).min(bytes.len()); continue; }
            else if matches!(byte, b'\'' | b'"') { quote = byte; }
            else if byte == b'{' { depth = depth.checked_add(1).ok_or("CSS block nesting overflow.")?; }
            else if byte == b'}' { depth -= 1; }
            if depth != 0 { at += 1; }
        }
        let body_end = at;
        at = at.saturating_add(1).min(bytes.len());
        if !visit(prelude, &text[body_start..body_end], active, layer) { return Ok(blocks); }
    }
    Ok(blocks)
}
