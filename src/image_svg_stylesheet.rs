//! Style sheets, declarations and custom properties of SVG images.
//! Invalid rules are dropped as https://www.w3.org/TR/css-syntax-3/ defines,
//! and nothing that a sheet names is fetched.
use super::*;
use crate::css::{selector_names::Namespaces, syntax};
use super::selector::{Key, Place, Selector, Stop};

const MAX_RULES: usize = 4096;
const MAX_BLOCKS: usize = 16;
const MAX_DECLARATIONS: usize = 256;
const MAX_VARIABLE_DEPTH: usize = 32;
const MAX_VARIABLE_TEXT: usize = 64 * 1024;

#[derive(Clone)]
pub(super) struct SvgDeclaration {
    pub(super) key: String,
    pub(super) value: String,
    pub(super) important: bool,
}
pub(super) type Block = Arc<[SvgDeclaration]>;

pub(super) fn declarations(text: &str) -> ImageResult<Vec<SvgDeclaration>> {
    let text = crate::css::without_comments(text);
    let mut out = Vec::new();
    for declaration in crate::css::declaration_items(&text) {
        // CSS drops an invalid declaration and keeps the others.
        let Some((key, value)) = syntax::declaration_parts(declaration) else {
            continue;
        };
        if out.len() >= MAX_DECLARATIONS {
            return Err("SVG style declaration limit reached (256).".into());
        }
        let key = syntax::plain(key);
        let custom = key.starts_with("--");
        let key = if custom { key.into_owned() } else { key.to_ascii_lowercase() };
        // The end of the text closes what is open in the last value.
        let last = syntax::offset(&text, declaration) + declaration.len() == text.len();
        let value = if last { syntax::closed(value) } else { value.into() };
        let value = if custom { value } else { syntax::plain(&value).into_owned().into() };
        let (value, important) = crate::css::declaration_priority(&value);
        if !syntax::whole(value) { continue; }
        out.push(SvgDeclaration { key, value: value.into(), important });
    }
    Ok(out)
}

struct Rule {
    selector: Selector,
    block: Block,
    layer: usize,
    /// The important declarations, if layers put them into an order of their own.
    important: Option<Block>,
}

/// All usable rules from the lowest to the highest precedence.
#[derive(Default)]
struct Sheet {
    rules: Vec<Rule>,
    layers: crate::css::Layers,
}

/// The offset of the first wanted character outside strings and brackets.
pub(super) fn find(text: &str, wanted: &[char]) -> Option<usize> {
    let at = syntax::find(text, 0, |byte| wanted.contains(&char::from(byte)));
    (at != text.len()).then_some(at)
}

impl Sheet {
    /// Read the rules of one block. `text` has no comments.
    fn read(&mut self, text: &str, names: &Namespaces, environment: crate::css::MediaEnvironment, (depth, layer): (usize, usize), work: &mut Work<'_>) -> ImageResult<()> {
        let mut at = 0;
        while let Some(rule) = syntax::rule(text, at, depth != 0) {
            let (start, open) = match rule {
                // Imports and character sets have no block, and namespaces are read before.
                syntax::Rule::Close(behind) => {
                    work.tick(behind - at + 1)?;
                    at = behind;
                    continue;
                }
                syntax::Rule::Statement(start, end, behind) => {
                    work.tick(behind - at + 1)?;
                    at = behind;
                    for path in crate::css::layer_names(&text[start..end], true).unwrap_or_default() {
                        self.layers.register(layer, &path);
                    }
                    continue;
                }
                syntax::Rule::Block(start, open, _) => (start, open),
            };
            let (end, behind) = syntax::block(text, open);
            work.tick(behind - at)?;
            at = behind;
            let body = &text[open + 1..end];
            let prelude = text[start..open].trim();
            let at_rule = prelude.starts_with('@');
            let prelude = if at_rule { syntax::plain(prelude) } else { prelude.into() };
            let prelude = &*prelude;
            if at_rule {
                let name_end = prelude[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(prelude.len(), |end| end + 1);
                match prelude[1..name_end].to_ascii_lowercase().as_str() {
                    name @ ("media" | "supports") => {
                        if depth >= MAX_BLOCKS {
                            return Err("SVG style sheet nesting limit reached.".into());
                        }
                        let query = prelude[name_end..].trim();
                        let applies = if name == "media" {
                            crate::css::media_query_list_matches(query, Some(environment))
                        } else {
                            work.tick(query.len() * 4)?;
                            supports::holds(query, names)
                        };
                        if applies {
                            self.read(body, names, environment, (depth + 1, layer), work)?;
                        }
                    }
                    "layer" => {
                        if depth >= MAX_BLOCKS {
                            return Err("SVG style sheet nesting limit reached.".into());
                        }
                        // One with an invalid name is dropped as a whole.
                        if let Some(paths) = crate::css::layer_names(&text[start..open], false) {
                            let layer = self.layers.register(layer, &paths[0]);
                            self.read(body, names, environment, (depth + 1, layer), work)?;
                        }
                    }
                    name @ ("container" | "scope" | "starting-style") => {
                        return Err(format!("SVG style sheet rule @{name} is not implemented."));
                    }
                    // Fonts, animations and unknown rules do not style elements.
                    _ => {}
                }
                continue;
            }
            let selectors = match selector::parse(prelude, names) {
                Ok(selectors) => selectors,
                Err(Stop::Invalid) => continue,
                Err(Stop::Unsupported(message)) => return Err(message.into()),
            };
            if find(body, &['{']).is_some() {
                return Err("SVG nested style rules are not implemented.".into());
            }
            let block: Block = declarations(body)?.into();
            for selector in selectors {
                if self.rules.len() >= MAX_RULES {
                    return Err("SVG stylesheet rule limit reached (4096).".into());
                }
                self.rules.push(Rule { selector, block: block.clone(), layer, important: None });
            }
        }
        Ok(())
    }

    /// Bring the rules into the order of their layers. Normal declarations of
    /// later layers win, and important ones of earlier layers.
    /// https://www.w3.org/TR/css-cascade-5/#layer-ordering
    fn order(&mut self) {
        let ranks = std::mem::take(&mut self.layers).ranks();
        if !ranks.is_empty() {
            for rule in &mut self.rules {
                rule.layer = ranks[rule.layer];
                if !rule.block.iter().any(|declaration| declaration.important) { continue; }
                let (important, normal): (Vec<_>, Vec<_>) = rule.block.iter().cloned().partition(|declaration| declaration.important);
                (rule.block, rule.important) = (normal.into(), Some(important.into()));
            }
        }
        self.rules.sort_by_key(|rule| (rule.layer, rule.selector.specificity));
    }
}

/// The style elements whose rules apply.
pub(super) fn sheets(nodes: &[Node], environment: crate::css::MediaEnvironment) -> impl Iterator<Item = usize> + '_ {
    nodes.iter().enumerate().filter(move |(_, node)| {
        let kind = node.attr("type").unwrap_or("").trim();
        node.name == "style" && (kind.is_empty() || kind.eq_ignore_ascii_case("text/css"))
            && crate::css::media_query_list_matches(node.attr("media").unwrap_or("").trim(), Some(environment))
    }).map(|(index, _)| index)
}

/// The declaration blocks of the style sheets that match each element, from
/// the lowest to the highest precedence.
pub(super) fn matched(nodes: &[Node], environment: crate::css::MediaEnvironment, work: &mut Work<'_>) -> ImageResult<Vec<Vec<Block>>> {
    let mut sheet = Sheet::default();
    for index in sheets(nodes, environment) {
        let text = crate::css::without_comments(&syntax::prepared(nodes[index].text.as_str().into()));
        work.tick(text.len() / 16)?;
        sheet.read(&text, &Namespaces::of(&text), environment, (0, 0), work)?;
    }
    let mut out = vec![Vec::new(); nodes.len()];
    if sheet.rules.is_empty() {
        return Ok(out);
    }
    sheet.order();
    let mut names = HashMap::<(u8, &str), Vec<usize>>::new();
    let mut general = Vec::new();
    for (at, rule) in sheet.rules.iter().enumerate() {
        let key = match rule.selector.key() {
            Key::Id(name) => (b'#', name),
            Key::Class(name) => (b'.', name),
            Key::Type(name) => (b' ', name),
            Key::Any => {
                general.push(at);
                continue;
            }
        };
        names.entry(key).or_default().push(at);
    }
    let places: Vec<Place> = selector::places(nodes);
    work.tick(nodes.len() * 4)?;
    let mut candidates = Vec::new();
    for (index, node) in nodes.iter().enumerate().filter(|(_, node)| node.name != "#text") {
        candidates.clear();
        candidates.extend_from_slice(&general);
        let classes = node.attr("class").unwrap_or("").split_ascii_whitespace().map(|name| (b'.', name));
        let id = node.attr("id").map(|name| (b'#', name));
        for key in classes.chain(id).chain([(b' ', node.name.rsplit_once('|').map_or(node.name.as_str(), |(_, local)| local))]) {
            work.tick(1)?;
            if let Some(rules) = names.get(&key) {
                work.tick(rules.len())?;
                candidates.extend_from_slice(rules);
            }
        }
        candidates.sort_unstable();
        // A repeated class name must not repeat its rules.
        candidates.dedup();
        let mut important = Vec::new();
        for &at in &candidates {
            let rule = &sheet.rules[at];
            if rule.selector.matches(nodes, &places, index, work)? {
                out[index].push(rule.block.clone());
                important.extend(rule.important.as_ref().map(|block| (std::cmp::Reverse(rule.layer), at, block)));
            }
        }
        important.sort_by_key(|&(layer, at, _)| (layer, at));
        out[index].extend(important.into_iter().map(|(_, _, block)| block.clone()));
    }
    Ok(out)
}

/// Computed custom properties. Elements without their own share the parent's.
pub(super) type Variables = Arc<HashMap<String, String>>;

struct Scope<'a> {
    own: HashMap<&'a str, &'a str>,
    parent: &'a HashMap<String, String>,
    left: usize,
}

impl Scope<'_> {
    fn value(&mut self, name: &str, active: &mut Vec<String>) -> Option<String> {
        let Some(&text) = self.own.get(name) else {
            return self.parent.get(name).cloned();
        };
        match text.to_ascii_lowercase().as_str() {
            "initial" => return None,
            "inherit" | "unset" | "revert" | "revert-layer" => return self.parent.get(name).cloned(),
            _ => {}
        }
        if active.len() >= MAX_VARIABLE_DEPTH || active.iter().any(|open| open == name) {
            return None;
        }
        active.push(name.to_owned());
        let value = self.expand(text, active, 0);
        active.pop();
        // A keyword that comes from var() has its usual meaning too.
        match value.as_deref().map(str::trim).filter(|word| word.len() <= 12).map(str::to_ascii_lowercase).as_deref() {
            Some("initial") => None,
            Some("inherit" | "unset" | "revert" | "revert-layer") => self.parent.get(name).cloned(),
            _ => value,
        }
    }

    /// Replace var() references. None is invalid at computed-value time.
    fn expand(&mut self, text: &str, active: &mut Vec<String>, depth: usize) -> Option<String> {
        self.left = self.left.checked_sub(text.len() + 1)?;
        if depth >= MAX_VARIABLE_DEPTH {
            return None;
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = reference(rest) {
            out.push_str(&rest[..at]);
            let inner = &rest[at + 4..];
            let end = find(inner, &[')'])?;
            if rest.as_bytes()[at].eq_ignore_ascii_case(&b'e') {
                let used = crate::css::environment(&inner[..end])?;
                let value = match used {
                    (Some(value), _) => value.to_owned(),
                    (None, fallback) => self.expand(fallback?.trim(), active, depth + 1)?,
                };
                self.left = self.left.checked_sub(value.len())?;
                out.push_str(&value);
                rest = &inner[end + 1..];
                continue;
            }
            let (name, fallback) = match find(&inner[..end], &[',']) {
                Some(comma) => (&inner[..comma], Some(inner[comma + 1..end].trim())),
                None => (&inner[..end], None),
            };
            let name = name.trim();
            if name.len() < 3 || !name.starts_with("--") {
                return None;
            }
            let value = match self.value(name, active) {
                Some(value) => value,
                None => self.expand(fallback?, active, depth + 1)?,
            };
            self.left = self.left.checked_sub(value.len())?;
            out.push_str(&value);
            rest = &inner[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }
}

/// The offset of the next var() or env() function.
fn reference(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(3)).find(|&at| {
        (bytes[at..at + 4].eq_ignore_ascii_case(b"var(") || bytes[at..at + 4].eq_ignore_ascii_case(b"env("))
            && (at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || matches!(bytes[at - 1], b'-' | b'_')))
    })
}

/// Compute an element's custom properties from its declarations in cascade order.
pub(super) fn variables<'a>(parent: &Variables, declared: impl Iterator<Item = &'a SvgDeclaration> + Clone) -> Variables {
    let mut own = HashMap::new();
    for important in [false, true] {
        for declaration in declared.clone().filter(|d| d.important == important && d.key.starts_with("--")) {
            own.insert(declaration.key.as_str(), declaration.value.as_str());
        }
    }
    if own.is_empty() {
        return parent.clone();
    }
    let names: Vec<&str> = own.keys().copied().collect();
    let mut scope = Scope { own, parent, left: MAX_VARIABLE_TEXT };
    let mut out = HashMap::clone(parent);
    for name in names {
        match scope.value(name, &mut Vec::new()) {
            Some(value) => out.insert(name.to_owned(), value),
            None => out.remove(name),
        };
    }
    Arc::new(out)
}

/// A property value after substitution. An invalid reference unsets the
/// property and does not restore an earlier declaration.
pub(super) fn substituted<'a>(value: &'a str, variables: &Variables) -> std::borrow::Cow<'a, str> {
    if reference(value).is_none() {
        return value.into();
    }
    let mut scope = Scope { own: HashMap::new(), parent: variables, left: MAX_VARIABLE_TEXT };
    scope.expand(value, &mut Vec::new(), 0).map_or("unset".into(), |value| value.trim().to_owned().into())
}

#[cfg(test)]
#[path = "image_svg_layer_tests.rs"]
mod layer_tests;
