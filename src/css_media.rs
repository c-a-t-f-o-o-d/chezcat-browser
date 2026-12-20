//! Finite screen-media evaluation and a checked, nonrecursive conditional walk.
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

/// An unsupported/malformed expression is not silently broadened. The finite
/// grammar supports media types, comma alternatives, type-level not/only,
/// conjunctions and simple parenthesized features. No general CSS evaluator.
pub(super) fn matches(source: &str, environment: Option<MediaEnvironment>) -> bool {
    let environment = environment.filter(|env| env.valid());
    let mut any = false;
    list_items(source, |item| any |= query(item, environment).unwrap_or(false));
    any
}

fn list_items(source: &str, mut visit: impl FnMut(&str)) {
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote = 0u8;
    let mut escaped = false;
    for (at, byte) in source.bytes().enumerate() {
        if quote != 0 {
            if escaped { escaped = false; }
            else if byte == b'\\' { escaped = true; }
            else if byte == quote { quote = 0; }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = byte,
            b'(' => { depth += 1; }
            b')' => { depth = depth.saturating_sub(1); }
            b',' if depth == 0 => {
                visit(trim(&source[start..at]));
                start = at + 1;
            }
            _ => {}
        }
    }
    visit(if depth == 0 && quote == 0 { trim(&source[start..]) } else { "" });
}

pub(super) fn serialize_list(source: &str) -> String {
    if trim(source).is_empty() { return String::new(); }
    let mut output = String::new();
    // The viewport here is only used to recognize the shared finite grammar.
    // Every live matches read uses the document's actual CSS environment.
    let syntax_environment = Some(MediaEnvironment::desktop_viewport(1, 1, 1.0));
    list_items(source, |item| {
        if !output.is_empty() { output.push_str(", "); }
        if query(item, syntax_environment).is_none() {
            output.push_str("not all");
            return;
        }
        let mut rest = item;
        let mut prior = false;
        while let Some((prefix, feature)) = rest.split_once('(') {
            for word in prefix.split_ascii_whitespace() {
                if prior { output.push(' '); }
                output.push_str(&word.to_ascii_lowercase());
                prior = true;
            }
            if prior { output.push(' '); }
            let (body, next) = feature.split_once(')').unwrap();
            output.push('(');
            if let Some((name, value)) = body.split_once(':') {
                output.push_str(&trim(name).to_ascii_lowercase());
                output.push_str(": ");
                output.push_str(&trim(value).to_ascii_lowercase());
            } else if let Some((left, op, right)) = comparison(body) {
                // The query above has already validated the operands.
                output.push_str(&left.to_ascii_lowercase());
                output.push(' ');
                output.push_str(op);
                output.push(' ');
                if let Some((axis, second, upper)) = comparison(right) {
                    output.push_str(&axis.to_ascii_lowercase());
                    output.push(' ');
                    output.push_str(second);
                    output.push(' ');
                    output.push_str(&upper.to_ascii_lowercase());
                } else {
                    output.push_str(&right.to_ascii_lowercase());
                }
            } else {
                output.push_str(&trim(body).to_ascii_lowercase());
            }
            output.push(')');
            prior = true;
            rest = next;
        }
        for word in rest.split_ascii_whitespace() {
            if prior { output.push(' '); }
            output.push_str(&word.to_ascii_lowercase());
            prior = true;
        }
    });
    output
}

fn query(mut text: &str, environment: Option<MediaEnvironment>) -> Option<bool> {
    if text.is_empty() { return None; }
    let mut negate = false;
    let mut value = true;
    let mut has_type = false;
    if !text.starts_with('(') {
        let (mut name, mut rest) = word(text)?;
        if name.eq_ignore_ascii_case("not") || name.eq_ignore_ascii_case("only") {
            negate = name.eq_ignore_ascii_case("not");
            if !rest.as_bytes().first().is_some_and(|byte| space(*byte)) { return None; }
            rest = trim(rest);
            let next = word(rest)?;
            name = next.0;
            rest = next.1;
        }
        if ["not", "only", "and", "or"].iter().any(|reserved| name.eq_ignore_ascii_case(reserved)) { return None; }
        value = name.eq_ignore_ascii_case("screen") || name.eq_ignore_ascii_case("all");
        has_type = true;
        text = trim(rest);
    }
    let mut features = 0usize;
    while !text.is_empty() {
        if has_type || features != 0 {
            let (and, rest) = word(text)?;
            if !and.eq_ignore_ascii_case("and") { return None; }
            // Without separating whitespace `and(` is a CSS function token,
            // not the conjunction followed by a parenthesized feature.
            if !rest.as_bytes().first().is_some_and(|byte| space(*byte)) { return None; }
            text = trim(rest);
        }
        if !text.starts_with('(') { return None; }
        let close = text.find(')')?;
        let body = &text[1..close];
        if body.contains(['(', ')']) { return None; }
        value &= feature(body, environment)?;
        features = features.checked_add(1)?;
        text = trim(&text[close + 1..]);
    }
    if !has_type && features == 0 { return None; }
    Some(if negate { !value } else { value })
}

fn comparison(text: &str) -> Option<(&str, &str, &str)> {
    let at = text.find(['<', '>', '='])?;
    let (left, rest) = text.split_at(at);
    let len = if rest.starts_with("<=") || rest.starts_with(">=") { 2 } else { 1 };
    Some((trim(left), &rest[..len], trim(&rest[len..])))
}

fn viewport_range(text: &str, env: MediaEnvironment) -> Option<bool> {
    let axis = |name: &str| {
        if name.eq_ignore_ascii_case("width") { Some(env.width) }
        else if name.eq_ignore_ascii_case("height") { Some(env.height) }
        else { None }
    };
    let compare = |a: f64, op: &str, b: f64| match op {
        "<" => a < b, "<=" => a <= b, ">" => a > b, ">=" => a >= b, "=" => a == b,
        _ => false,
    };
    let (left, op, right) = comparison(text)?;
    if let Some((middle, second, last)) = comparison(right) {
        // A chain has one central feature and two comparisons in the same
        // direction. Validate both ends even if the first comparison fails.
        if !matches!((op, second), ("<" | "<=", "<" | "<=") | (">" | ">=", ">" | ">=")) {
            return None;
        }
        let (a, value, b) = (pixels(left)?, axis(middle)?, pixels(last)?);
        Some(compare(a, op, value) && compare(value, second, b))
    } else if let Some(value) = axis(left) {
        Some(compare(value, op, pixels(right)?))
    } else {
        Some(compare(pixels(left)?, op, axis(right)?))
    }
}

fn feature(text: &str, environment: Option<MediaEnvironment>) -> Option<bool> {
    // No content color preference is configured. Use the light web default
    // independently of browser chrome, without querying the OS. Neither of
    // the defined color schemes is false in a boolean media context.
    if trim(text).eq_ignore_ascii_case("prefers-color-scheme") { return Some(true); }
    // The renderer preserves author colors. It has no forced-palette mode.
    if trim(text).eq_ignore_ascii_case("forced-colors") { return Some(false); }
    let Some((name, value)) = text.split_once(':') else {
        let env = environment?;
        let feature = trim(text);
        if feature.eq_ignore_ascii_case("width") { return Some(env.width != 0.0); }
        if feature.eq_ignore_ascii_case("height") { return Some(env.height != 0.0); }
        if feature.eq_ignore_ascii_case("orientation") { return Some(true); }
        if feature.eq_ignore_ascii_case("hover") {
            return match env.hover {
                Hover::Hover => Some(true),
                Hover::None => Some(false),
                Hover::Unknown => None,
            };
        }
        return viewport_range(text, env);
    };
    let name = trim(name);
    let value = trim(value);
    if name.is_empty() || value.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || value.contains(':') { return None; }
    if name.eq_ignore_ascii_case("prefers-color-scheme") {
        if value.eq_ignore_ascii_case("light") { return Some(true); }
        if value.eq_ignore_ascii_case("dark") { return Some(false); }
        return None;
    }
    if name.eq_ignore_ascii_case("forced-colors") {
        if value.eq_ignore_ascii_case("none") { return Some(true); }
        if value.eq_ignore_ascii_case("active") { return Some(false); }
        return None;
    }
    if name.eq_ignore_ascii_case("orientation") {
        let env = environment?;
        // Orientation depends on the CSS viewport, including a square as portrait.
        if value.eq_ignore_ascii_case("portrait") { return Some(env.height >= env.width); }
        if value.eq_ignore_ascii_case("landscape") { return Some(env.width > env.height); }
        return None;
    }
    if name.eq_ignore_ascii_case("hover") {
        let expected = if value.eq_ignore_ascii_case("hover") { Hover::Hover }
            else if value.eq_ignore_ascii_case("none") { Hover::None } else { return None };
        let env = environment?;
        if env.hover == Hover::Unknown { return None; }
        return Some(env.hover == expected);
    }
    let mut axis = name;
    let mut comparison = 0;
    if name.len() >= 4 && name[..4].eq_ignore_ascii_case("min-") { axis = &name[4..]; comparison = 1; }
    else if name.len() >= 4 && name[..4].eq_ignore_ascii_case("max-") { axis = &name[4..]; comparison = -1; }
    if !axis.eq_ignore_ascii_case("width") && !axis.eq_ignore_ascii_case("height") { return None; }
    let amount = pixels(value)?;
    if amount < 0.0 { return Some(false); }
    let env = environment?;
    let actual = if axis.eq_ignore_ascii_case("width") { env.width } else { env.height };
    Some(match comparison { 1 => actual >= amount, -1 => actual <= amount, _ => actual == amount })
}

// STYLE and LINK can select a static palette before a viewport is available.
// Keep an inactive supported condition distinct from unsupported syntax for
// live STYLE mutations. Viewport-dependent resource changes need a new fetch
// on resize and remain outside this attribute subset.
pub(crate) fn stylesheet_media(value: &str) -> Option<bool> {
    let value = trim(value);
    if value.is_empty() || value.eq_ignore_ascii_case("all") || value.eq_ignore_ascii_case("screen") {
        return Some(true);
    }
    if value.eq_ignore_ascii_case("print") { return Some(false); }
    let body = value.strip_prefix('(')?.strip_suffix(')')?;
    let name = trim(body.split_once(':').map_or(body, |(name, _)| name));
    if !name.eq_ignore_ascii_case("prefers-color-scheme") && !name.eq_ignore_ascii_case("forced-colors") {
        return None;
    }
    feature(body, None)
}

fn pixels(text: &str) -> Option<f64> {
    // Both em and rem use the initial font size in media queries. Authored
    // root font changes cannot change their own breakpoint.
    let ends = |unit: &str| text.as_bytes().get(text.len().saturating_sub(unit.len())..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case(unit.as_bytes()));
    let (unit, scale) = if ends("rem") { (3, f64::from(super::INITIAL_FONT_SIZE)) }
        else if ends("em") { (2, f64::from(super::INITIAL_FONT_SIZE)) }
        else if ends("px") { (2, 1.0) } else { (0, 1.0) };
    let number = &text[..text.len()-unit];
    let bytes = number.as_bytes();
    let mut at = 0;
    if bytes.first().is_some_and(|b| matches!(*b, b'+' | b'-')) { at += 1; }
    let mut digits = 0usize;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) { at += 1; digits += 1; }
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let beginning = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) { at += 1; digits += 1; }
        if at == beginning { return None; }
    }
    if digits == 0 { return None; }
    if bytes.get(at).is_some_and(|b| matches!(*b, b'e' | b'E')) {
        at += 1;
        if bytes.get(at).is_some_and(|b| matches!(*b, b'+' | b'-')) { at += 1; }
        let beginning = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) { at += 1; }
        if at == beginning { return None; }
    }
    if at != bytes.len() { return None; }
    let value: f64 = number.parse().ok()?;
    let amount=value*scale;
    (value.is_finite() && amount.is_finite() && (unit != 0 || value==0.0)).then_some(amount)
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
        if self.children.is_empty() {
            return;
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
        for rule in rules {
            rule.layer = ranks[rule.layer];
        }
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
                active = active && matches(condition, environment);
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
