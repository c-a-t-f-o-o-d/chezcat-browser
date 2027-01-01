//! Content that style sheets put before and behind that of an element, in
//! boxes of their own that are no part of the document.
//! https://www.w3.org/TR/css-content-3/
//! https://www.w3.org/TR/css-pseudo-4/#generated-content
use super::*;
use super::pseudo_elements::{stands_alone, Asked, Sources};
use crate::html::Namespace;
use std::sync::Arc;

pub(super) fn property(name: &str) -> bool { matches!(name, "content" | "quotes") }

/// One part of a value of `content`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Text(Arc<str>),
    /// The value of an attribute, or the text that stands in for it.
    Attribute { name: Arc<str>, other: Option<Arc<str>> },
    OpenQuote,
    CloseQuote,
    NoOpenQuote,
    NoCloseQuote,
    /// What is in the element. It shows there already, so nothing of it is
    /// left for a box beside it.
    Contents,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    None,
    /// What shows, and the words that stand for it where nothing is seen.
    List { items: Vec<Item>, words: Vec<Item> },
}

/// Nothing for the value `normal`.
pub(crate) type Own = Option<Arc<Content>>;

/// The quotation marks of an element.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Quotes {
    /// Those of the language around the element.
    Auto,
    /// Those of a language that was around an element further out.
    Language(Option<crate::text_language::Tag>),
    /// The same as for the parent. No computed value has this.
    Parent,
    None,
    Pairs(Arc<[[Arc<str>; 2]]>),
}

fn string(item: &str) -> Option<Arc<str>> {
    if !item.starts_with(['"', '\'']) { return None; }
    syntax::string_at(item, 0).filter(|&(_, end)| end == item.len()).map(|(text, _)| text.into())
}

/// The inside of a function with this name.
fn function<'a>(item: &'a str, name: &str) -> Option<&'a str> {
    let inside = item.get(name.len()..)?.strip_prefix('(')?.strip_suffix(')')?;
    item[..name.len()].eq_ignore_ascii_case(name).then_some(inside)
}

/// `attr()` with the name of an attribute, and a string for the case that the
/// element does not have it.
/// https://www.w3.org/TR/css-values-5/#attr-notation
fn attribute(inside: &str) -> Option<Item> {
    let text = inside.trim_start();
    // A bar without a prefix is for names without a namespace.
    let text = text.strip_prefix('|').unwrap_or(text);
    let (name, end) = syntax::name_at(text, 0)?;
    let mut rest = text[end..].trim();
    for word in ["raw-string", "string"] {
        if let Some(behind) = rest.get(word.len()..).filter(|_| rest[..word.len()].eq_ignore_ascii_case(word)) {
            if behind.is_empty() || behind.trim_start().starts_with(',') { rest = behind.trim_start(); }
        }
    }
    let other = match rest.strip_prefix(',') {
        Some(other) => Some(string(other.trim())?),
        None if rest.is_empty() => None,
        None => return None,
    };
    Some(Item::Attribute { name: name.into(), other })
}

fn item(item: &str) -> Option<Item> {
    if let Some(text) = string(item) { return Some(Item::Text(text)); }
    if let Some(inside) = function(item, "attr") { return attribute(inside); }
    Some(match item.to_ascii_lowercase().as_str() {
        "open-quote" => Item::OpenQuote,
        "close-quote" => Item::CloseQuote,
        "no-open-quote" => Item::NoOpenQuote,
        "no-close-quote" => Item::NoCloseQuote,
        "contents" => Item::Contents,
        _ => return None,
    })
}

/// The parts of a value with the slash as one of its own.
fn parts(text: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for part in text_emphasis::items(text)? {
        if part.starts_with(['"', '\'']) || part.ends_with(')') && !part.starts_with('/') { parts.push(part); continue; }
        let mut rest = part;
        while let Some(at) = rest.find('/') {
            if at > 0 { parts.push(&rest[..at]); }
            parts.push(&rest[at..at + 1]);
            rest = &rest[at + 1..];
        }
        if !rest.is_empty() { parts.push(rest); }
    }
    Some(parts)
}

/// A valid value of `content` as it is written.
fn read_content(text: &str) -> Option<Own> {
    if text.eq_ignore_ascii_case("normal") { return Some(None); }
    if text.eq_ignore_ascii_case("none") { return Some(Some(Arc::new(Content::None))); }
    let parts = parts(text)?;
    let (shown, words) = match parts.iter().position(|part| *part == "/") {
        Some(at) => (&parts[..at], Some(&parts[at + 1..])),
        None => (&parts[..], None),
    };
    if shown.is_empty() || words.is_some_and(<[_]>::is_empty) { return None; }
    let items = shown.iter().map(|part| item(part)).collect::<Option<_>>()?;
    let words = words.unwrap_or_default().iter().map(|part| item(part).filter(|item| matches!(item, Item::Text(_) | Item::Attribute { .. }))).collect::<Option<_>>()?;
    Some(Some(Arc::new(Content::List { items, words })))
}

/// A valid value of `quotes` as it is written.
fn read_quotes(text: &str) -> Option<Quotes> {
    Some(match text.to_ascii_lowercase().as_str() {
        "auto" => Quotes::Auto,
        "none" => Quotes::None,
        "match-parent" => Quotes::Parent,
        _ => {
            let marks = text_emphasis::items(text)?.into_iter().map(string).collect::<Option<Vec<_>>>()?;
            if marks.is_empty() || marks.len() % 2 != 0 { return None; }
            Quotes::Pairs(marks.chunks_exact(2).map(|pair| [pair[0].clone(), pair[1].clone()]).collect())
        }
    })
}

pub(super) fn valid(name: &str, text: &str) -> bool {
    if name == "content" { read_content(text).is_some() } else { read_quotes(text).is_some() }
}

pub(super) fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    if name == "content" { style.content = None; } else { style.quotes = parent.map_or(Quotes::Auto, |parent| parent.quotes.clone()); }
}

/// Set a value as it is written. The content of a string keeps its letters.
pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, text: &str) -> bool {
    let text = text.trim();
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    if word("initial") { reset(style, None, name); return true; }
    if word("unset") { reset(style, parent, name); return true; }
    if word("inherit") {
        if name == "content" { style.content = parent.and_then(|parent| parent.content.clone()); } else { reset(style, parent, name); }
        return true;
    }
    if name == "content" { read_content(text).map(|content| style.content = content).is_some() }
    else { read_quotes(text).map(|quotes| style.quotes = quotes).is_some() }
}

/// Give a style the marks of its parent if it asks for them. `around` is the
/// language around the parent, which decides what `auto` is there.
pub(super) fn computed(style: &mut Style, parent: &Style, around: Option<crate::text_language::Tag>) {
    if style.quotes != Quotes::Parent { return; }
    style.quotes = match &parent.quotes { Quotes::Auto => Quotes::Language(around), quotes => quotes.clone() };
}

/// The value that scripts read.
pub(super) fn content_text(own: Option<&Content>) -> String {
    let Some(content) = own else { return "normal".into() };
    let Content::List { items, words } = content else { return "none".into() };
    let one = |item: &Item| match item {
        Item::Text(text) => text_emphasis::written(text),
        Item::Attribute { name, other: None } => format!("attr({})", syntax::written_name(name)),
        Item::Attribute { name, other: Some(other) } => format!("attr({}, {})", syntax::written_name(name), text_emphasis::written(other)),
        Item::OpenQuote => "open-quote".into(),
        Item::CloseQuote => "close-quote".into(),
        Item::NoOpenQuote => "no-open-quote".into(),
        Item::NoCloseQuote => "no-close-quote".into(),
        Item::Contents => "contents".into(),
    };
    let all = |items: &[Item]| items.iter().map(one).collect::<Vec<String>>().join(" ");
    if words.is_empty() { all(items) } else { format!("{} / {}", all(items), all(words)) }
}

pub(super) fn quotes_text(own: &Quotes) -> String {
    match own {
        Quotes::Auto => "auto".into(),
        Quotes::None => "none".into(),
        Quotes::Language(_) | Quotes::Parent => "match-parent".into(),
        Quotes::Pairs(pairs) => pairs.iter().flatten().map(|mark| text_emphasis::written(mark)).collect::<Vec<String>>().join(" "),
    }
}

/// The marks that texts in a language use, outer and inner ones.
fn marks(language: Option<crate::text_language::Tag>) -> [[&'static str; 2]; 2] {
    let Some(language) = language else { return [["“", "”"], ["‘", "’"]] };
    match &language {
        b"DEU " | b"CSY " | b"SKY " | b"SLV " | b"ISL " | b"HRV " | b"LTH " | b"MKD " | b"BGR " | b"LSB " | b"USB " | b"LTZ " => [["„", "“"], ["‚", "‘"]],
        b"PLK " | b"ROM " => [["„", "”"], ["«", "»"]],
        b"HUN " => [["„", "”"], ["»", "«"]],
        b"ETI " => [["„", "“"], ["«", "»"]],
        b"SRB " | b"BOS " => [["„", "”"], ["’", "’"]],
        b"NLD " => [["‘", "’"], ["“", "”"]],
        b"FRA " => [["«\u{202f}", "\u{202f}»"], ["‹\u{202f}", "\u{202f}›"]],
        b"ITA " | b"ESP " | b"CAT " | b"GAL " | b"ELL " => [["«", "»"], ["“", "”"]],
        b"RUS " | b"UKR " | b"BEL " => [["«", "»"], ["„", "“"]],
        b"NOR " | b"NYN " => [["«", "»"], ["‘", "’"]],
        b"FAR " | b"HYE " | b"HYE0" => [["«", "»"], ["‹", "›"]],
        b"SVE " | b"FIN " | b"IWR " => [["”", "”"], ["’", "’"]],
        b"ARA " => [["”", "“"], ["’", "‘"]],
        b"JAN " | b"ZHT " | b"ZHH " => [["「", "」"], ["『", "』"]],
        _ => [["“", "”"], ["‘", "’"]],
    }
}

/// The open or the closing mark at a depth. The last pair is for all deeper
/// ones too.
fn mark(quotes: &Quotes, around: Option<crate::text_language::Tag>, depth: usize, side: usize) -> Arc<str> {
    let of = |language| { let marks = marks(language); marks[depth.min(1)][side].into() };
    match quotes {
        Quotes::Auto | Quotes::Parent => of(around),
        Quotes::Language(language) => of(*language),
        Quotes::None => "".into(),
        Quotes::Pairs(pairs) => pairs[depth.min(pairs.len() - 1)][side].clone(),
    }
}

/// The box before or behind the content of an element.
#[derive(Clone, Debug)]
pub(crate) struct Generated {
    pub(crate) element: usize,
    pub(crate) after: bool,
    pub(crate) style: Arc<Style>,
    pub(crate) text: String,
}

impl Generated {
    /// How many nodes it has: its box, and the text in it if there is one.
    pub(crate) fn nodes(&self) -> usize { 1 + usize::from(!self.text.is_empty()) }

    /// The style of its text, which does not turn or fade a second time.
    pub(crate) fn text_style(&self) -> Arc<Style> {
        let style = &self.style;
        if style.transform.is_none() && style.translate.is_none() && style.opacity == 1. { return style.clone(); }
        Arc::new(Style { transform: Transform::None, translate: Transform::None, opacity: 1., ..Style::clone(style) })
    }

    /// The number of its background picture. Nodes that scripts add to the
    /// document change the places of the boxes behind them, but not this.
    pub(crate) fn picture(element: usize, after: bool) -> usize { (1 << 40) + element * 2 + usize::from(after) }

    pub(crate) fn tag(&self) -> &'static str { if self.after { "::after" } else { "::before" } }
}

/// The rules for the boxes of an element, by their order with the highest
/// specificity of their selectors.
pub(super) type AskedBoxes = (usize, [Rules; 2]);
type Rules = Vec<(usize, (u16, u16, u16))>;

/// Whether an element has the marks of a quotation in the style sheet of the
/// browser.
/// https://html.spec.whatwg.org/multipage/rendering.html#phrasing-content-3
pub(super) fn quotation(doc: &Document, node: usize) -> bool {
    doc.nodes[node].namespace == Namespace::Html && matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "q")
}

/// Whether a rule gives content to the boxes on one side.
pub(super) fn filled(rules: &[Rule], target: SelectorTarget) -> bool {
    rules.iter().any(|rule| rule.selectors.iter().any(|selector| selector.target == target) && rule.declarations.iter().any(|declaration| declaration.name == "content"))
}

/// What the browser puts into a box if no rule says it.
pub(super) fn default(doc: &Document, node: usize, after: bool) -> Own {
    quotation(doc, node).then(|| Arc::new(Content::List { items: vec![if after { Item::CloseQuote } else { Item::OpenQuote }], words: Vec::new() }))
}

impl Sources<'_, '_> {
    fn language_around(&self, element: usize) -> Option<crate::text_language::Tag> {
        self.styles[self.parents[element].filter(|&parent| matches!(self.doc.nodes[parent].kind, NodeKind::Element { .. })).unwrap_or(element)].language
    }

    /// The boxes that these rules make, in the order of the document. What is
    /// in them can depend on all boxes before them.
    #[inline(never)]
    pub(super) fn generated(&self, asked: &[AskedBoxes], budget: &mut custom_properties::Budget, mut charge: impl FnMut(usize) -> Result<(), String>) -> Result<Vec<Generated>, String> {
        let asked: HashMap<usize, &[Rules; 2]> = asked.iter().filter(|(node, _)| {
            let NodeKind::Element { tag, .. } = &self.doc.nodes[*node].kind else { return false };
            self.styles[*node].display != Display::None && !stands_alone(self.doc, *node, tag)
        }).map(|(node, rules)| (*node, rules)).collect();
        let mut found = Vec::new();
        if asked.is_empty() { return Ok(found); }
        charge(self.doc.nodes.len().saturating_mul(2))?;
        // Elements that share their style and their rules share these styles.
        let mut known: HashMap<(*const Style, bool, &Rules), Arc<Style>> = HashMap::new();
        let mut depth = 0usize;
        let mut steps = vec![(0, false)];
        while let Some((node, after)) = steps.pop() {
            if !after {
                if self.styles[node].display == Display::None { continue; }
                steps.push((node, true));
                steps.extend(self.doc.nodes[node].children.iter().rev().map(|&child| (child, false)));
            }
            let Some(rules) = asked.get(&node).map(|rules| &rules[usize::from(after)]) else { continue };
            let named = rules.iter().any(|&(rule, _)| self.rules[rule].declarations.iter().any(|declaration| declaration.name == "content"));
            if !named && !quotation(self.doc, node) { continue; }
            let style = match known.get(&(Arc::as_ptr(&self.styles[node]), after, rules)) {
                Some(style) => style.clone(),
                None => {
                    charge(rules.iter().map(|&(rule, _)| self.rules[rule].declarations.len()).sum::<usize>().saturating_mul(8).saturating_add(64))?;
                    let style = Arc::new(self.box_style(&Asked { block: node, rules: rules.clone() }, after, &self.styles[node], budget));
                    known.insert((Arc::as_ptr(&self.styles[node]), after, rules), style.clone());
                    style
                }
            };
            let Some(Content::List { items, .. }) = style.content.as_deref() else { continue };
            if style.display == Display::None { continue; }
            let around = self.language_around(node);
            let mut text = String::new();
            let mut anything = false;
            for item in items {
                anything |= *item != Item::Contents;
                match item {
                    Item::Text(part) => text.push_str(part),
                    Item::Attribute { name, other } => match self.attribute(node, name) {
                        Some(value) => { charge(value.len() / 64 + 1)?; text.push_str(value); }
                        None => text.push_str(other.as_deref().unwrap_or_default()),
                    },
                    Item::OpenQuote => { text.push_str(&mark(&style.quotes, around, depth, 0)); depth += 1; }
                    Item::NoOpenQuote => depth += 1,
                    // A mark that closes nothing does not show.
                    Item::CloseQuote if depth > 0 => { depth -= 1; text.push_str(&mark(&style.quotes, around, depth, 1)); }
                    Item::NoCloseQuote => depth = depth.saturating_sub(1),
                    Item::CloseQuote | Item::Contents => {}
                }
            }
            if anything { found.push(Generated { element: node, after, style, text }); }
        }
        Ok(found)
    }

    /// The styles that generated boxes on first lines have there. What is in
    /// the boxes stays the same.
    #[inline(never)]
    pub(super) fn generated_on_lines(&self, asked: &[AskedBoxes], generated: &[Generated], lines: &first_line::Found, styles: &mut Vec<Arc<Style>>, budget: &mut custom_properties::Budget) {
        for made in generated {
            let own = styles.len();
            let style = if lines.wanted[own] {
                let parent = lines.given.get(&made.element).map_or_else(|| styles[made.element].clone(), |given| given.style.clone());
                let rules = asked.iter().find(|asked| asked.0 == made.element).map(|asked| asked.1[usize::from(made.after)].clone()).unwrap_or_default();
                Arc::new(self.box_style(&Asked { block: made.element, rules }, made.after, &parent, budget))
            } else { made.style.clone() };
            let made = Generated { style, ..made.clone() };
            styles.push(made.style.clone());
            if made.nodes() > 1 { styles.push(made.text_style()); }
        }
    }

    fn attribute(&self, node: usize, name: &str) -> Option<&str> {
        // `Document::attr` reads names of any case as those of HTML.
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { return None };
        if self.doc.kind == crate::html::DocumentKind::Html && self.doc.nodes[node].namespace == Namespace::Html { return self.doc.attr(node, name); }
        attrs.iter().find(|attr| attr.name.html_is(name)).map(|attr| attr.value.render_projection())
    }
}

/// A document with the generated boxes behind all of its nodes, for what has
/// to find text there.
pub(super) struct Extended {
    pub(super) doc: Document,
    pub(super) parents: Vec<Option<usize>>,
    pub(super) styles: Vec<Arc<Style>>,
    pub(super) variables: Vec<custom_properties::Variables>,
}

/// Put the boxes of elements into their lists of children. Gives the element
/// around each new node, in the order of the nodes.
pub(crate) fn insert(nodes: &mut Vec<crate::html::Node>, generated: &[Generated], mut each: impl FnMut(&Generated, bool)) {
    for made in generated {
        let own = nodes.len();
        let text = (!made.text.is_empty()).then_some(own + 1);
        let kind = NodeKind::Element { tag: made.tag().into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
        nodes.push(crate::html::Node { kind, children: text.into_iter().collect(), namespace: Namespace::Html });
        each(made, false);
        if text.is_some() {
            nodes.push(crate::html::Node { kind: NodeKind::Text(made.text.as_str().into()), children: Vec::new(), namespace: Namespace::None });
            each(made, true);
        }
        let children = &mut nodes[made.element].children;
        if made.after { children.push(own); } else { children.insert(0, own); }
    }
}

impl<'a> Sources<'a, '_> {
    /// The same for the document with its generated boxes, if that is given.
    pub(super) fn over(mut self, extended: Option<&'a Extended>) -> Self {
        if let Some(Extended { doc, parents, styles, variables }) = extended { (self.doc, self.parents, self.styles, self.variables) = (doc, parents, styles, variables); }
        self
    }
}

impl Extended {
    #[inline(never)]
    pub(super) fn new(doc: &Document, generated: &[Generated], parents: &[Option<usize>], styles: &[Arc<Style>], variables: &[custom_properties::Variables]) -> Result<Self, String> {
        let mut nodes = doc.nodes.iter().map(crate::scripting::copy_layout_node).collect::<Result<Vec<_>, _>>()?;
        let (mut parents, mut styles, mut variables) = (parents.to_vec(), styles.to_vec(), variables.to_vec());
        insert(&mut nodes, generated, |made, text| {
            parents.push(Some(if text { parents.len() - 1 } else { made.element }));
            styles.push(if text { made.text_style() } else { made.style.clone() });
            variables.push(variables[made.element].clone());
        });
        Ok(Self { doc: with_nodes(doc, nodes), parents, styles, variables })
    }
}

/// A document with other nodes, for a layout or a part of the cascade.
pub(crate) fn with_nodes(doc: &Document, nodes: Vec<crate::html::Node>) -> Document {
    let mut tree = crate::html::parse("");
    (tree.kind, tree.mode, tree.media_environment, tree.scripting_enabled) = (doc.kind, doc.mode, doc.media_environment, doc.scripting_enabled);
    tree.title = doc.title.clone();
    tree.native_hover.set(doc.native_hover.get());
    tree.nodes = nodes.into();
    tree
}

#[cfg(test)]
#[path = "css_generated_content_tests.rs"]
mod tests;
