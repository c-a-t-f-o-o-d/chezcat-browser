//! Style sheets, declarations and custom properties of SVG images.
//! Invalid rules are dropped as https://www.w3.org/TR/css-syntax-3/ defines,
//! and nothing that a sheet names is fetched.
use super::*;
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
        let Some((key, value)) = declaration.split_once(':') else {
            continue;
        };
        if out.len() >= MAX_DECLARATIONS {
            return Err("SVG style declaration limit reached (256).".into());
        }
        let key = key.trim();
        let key = if key.starts_with("--") { key.to_owned() } else { key.to_ascii_lowercase() };
        if key == "d" {
            return Err("SVG CSS geometry property \"d\" is not implemented.".into());
        }
        let (value, important) = match value.rsplit_once('!') {
            Some((value, priority)) if priority.trim().eq_ignore_ascii_case("important") => (value, true),
            Some(_) if !key.starts_with("--") && !value.contains(['"', '\'']) => continue,
            _ => (value, false),
        };
        out.push(SvgDeclaration { key, value: value.trim().into(), important });
    }
    Ok(out)
}

struct Rule {
    selector: Selector,
    block: Block,
}

/// All usable rules from the lowest to the highest precedence.
#[derive(Default)]
struct Sheet {
    rules: Vec<Rule>,
}

/// The offset of the first wanted character outside strings and brackets.
pub(super) fn find(text: &str, wanted: &[char]) -> Option<usize> {
    let (mut depth, mut quote, mut escaped) = (0usize, None, false);
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if quote.is_some() {
            // An unescaped line break ends a broken string.
            if quote == Some(c) || c == '\n' {
                quote = None;
            }
        } else if depth == 0 && wanted.contains(&c) {
            return Some(at);
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    None
}

impl Sheet {
    /// Read the rules of one block. `text` has no comments.
    fn read(&mut self, mut text: &str, environment: crate::css::MediaEnvironment, depth: usize, work: &mut Work<'_>) -> ImageResult<()> {
        loop {
            text = text.trim_start();
            if text.is_empty() {
                return Ok(());
            }
            let at_rule = text.starts_with('@');
            let Some(open) = find(text, if at_rule { &['{', ';'] } else { &['{'] }) else {
                // An unfinished rule has no effect.
                return Ok(());
            };
            work.tick(open + 1)?;
            let prelude = text[..open].trim();
            if text.as_bytes()[open] == b';' {
                // Imports, character sets and namespaces have no block.
                text = &text[open + 1..];
                continue;
            }
            let rest = &text[open + 1..];
            // The end of the sheet closes open blocks.
            let end = find(rest, &['}']).unwrap_or(rest.len());
            work.tick(end)?;
            let body = &rest[..end];
            text = rest.get(end + 1..).unwrap_or("");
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
                            supports::holds(query)
                        };
                        if applies {
                            self.read(body, environment, depth + 1, work)?;
                        }
                    }
                    name @ ("layer" | "container" | "scope" | "starting-style") => {
                        return Err(format!("SVG style sheet rule @{name} is not implemented."));
                    }
                    // Fonts, animations and unknown rules do not style elements.
                    _ => {}
                }
                continue;
            }
            let selectors = match selector::parse(prelude) {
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
                self.rules.push(Rule { selector, block: block.clone() });
            }
        }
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
        let text = crate::css::without_comments(&nodes[index].text).replace("<!--", " ").replace("-->", " ");
        sheet.read(&text, environment, 0, work)?;
    }
    let mut out = vec![Vec::new(); nodes.len()];
    if sheet.rules.is_empty() {
        return Ok(out);
    }
    sheet.rules.sort_by_key(|rule| rule.selector.specificity);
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
        for key in classes.chain(id).chain([(b' ', node.name.as_str())]) {
            work.tick(1)?;
            if let Some(rules) = names.get(&key) {
                work.tick(rules.len())?;
                candidates.extend_from_slice(rules);
            }
        }
        candidates.sort_unstable();
        // A repeated class name must not repeat its rules.
        candidates.dedup();
        for &at in &candidates {
            let rule = &sheet.rules[at];
            if rule.selector.matches(nodes, &places, index, work)? {
                out[index].push(rule.block.clone());
            }
        }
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
        value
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

/// The offset of the next var() function.
fn reference(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(3)).find(|&at| {
        bytes[at..at + 4].eq_ignore_ascii_case(b"var(")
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
