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
    Picture(BackgroundImage),
    /// The value of an attribute, or the text that stands in for it.
    Attribute { name: Arc<str>, other: Option<Arc<str>> },
    /// The innermost counter with a name, or all of them with a text between
    /// their values.
    Counter { name: Arc<str>, between: Option<Arc<str>>, style: Arc<str> },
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

/// `counter()`, and `counters()` with the text between the values.
/// https://www.w3.org/TR/css-lists-3/#counter-functions
fn counter(inside: &str, all: bool) -> Option<Item> {
    let parts = syntax::split(inside, |byte| byte == b',')?;
    let mut parts = parts.into_iter().map(syntax::trim);
    let name = counters::name(parts.next()?)?;
    let between = if all { Some(string(parts.next()?)?) } else { None };
    let style = match parts.next() {
        None => "decimal".into(),
        Some(style) => {
            let (style, end) = syntax::name_at(style, 0).filter(|(_, end)| *end == style.len())?;
            let lower = style.to_ascii_lowercase();
            if matches!(lower.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer" | "default") || end == 0 { return None; }
            if list_style_type_value(&lower).is_some() { lower.into() } else { style.into() }
        }
    };
    parts.next().is_none().then_some(Item::Counter { name, between, style })
}

/// One part of a value. `sheet` is the style sheet with the declaration, which
/// addresses are relative to.
fn item(item: &str, sheet: Option<usize>) -> Option<Item> {
    if let Some(text) = string(item) { return Some(Item::Text(text)); }
    if let Some(inside) = function(item, "url") { return css_address(inside).map(|url| Item::Picture(BackgroundImage { url, stylesheet: sheet })); }
    if let Some(inside) = function(item, "attr") { return attribute(inside); }
    for (name, all) in [("counter", false), ("counters", true)] {
        if let Some(inside) = function(item, name) { return counter(inside, all); }
    }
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
    for (at, side) in syntax::split(text, |byte| byte == b'/')?.into_iter().enumerate() {
        if at > 0 { parts.push("/"); }
        for word in syntax::split(side, |byte| byte.is_ascii_whitespace())? {
            // Strings and functions need no space between them.
            let mut rest = word;
            while !rest.is_empty() {
                let end = if rest.starts_with(['"', '\'']) { syntax::string_at(rest, 0)?.1 } else {
                    let end = rest.find(['"', '\'', '(']).unwrap_or(rest.len());
                    if rest[end..].starts_with('(') { rest.len() - css_function(rest)?.2.len() } else { end }
                };
                parts.push(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
    Some(parts)
}

/// A valid value of `content` as it is written.
fn read_content(text: &str, sheet: Option<usize>) -> Option<Own> {
    if text.eq_ignore_ascii_case("normal") { return Some(None); }
    if text.eq_ignore_ascii_case("none") { return Some(Some(Arc::new(Content::None))); }
    let parts = parts(text)?;
    let (shown, words) = match parts.iter().position(|part| *part == "/") {
        Some(at) => (&parts[..at], Some(&parts[at + 1..])),
        None => (&parts[..], None),
    };
    if shown.is_empty() || words.is_some_and(<[_]>::is_empty) { return None; }
    let items = shown.iter().map(|part| item(part, sheet)).collect::<Option<_>>()?;
    let words = words.unwrap_or_default().iter().map(|part| item(part, sheet).filter(|item| matches!(item, Item::Text(_) | Item::Attribute { .. } | Item::Counter { .. }))).collect::<Option<_>>()?;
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
    if name == "content" { read_content(text, None).is_some() } else { read_quotes(text).is_some() }
}

pub(super) fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    if name == "content" { style.content = None; } else { style.quotes = parent.map_or(Quotes::Auto, |parent| parent.quotes.clone()); }
}

/// Set a value as it is written. The content of a string keeps its letters.
pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, text: &str, sheet: Option<usize>) -> bool {
    let text = text.trim();
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    if word("initial") { reset(style, None, name); return true; }
    if word("unset") { reset(style, parent, name); return true; }
    if word("inherit") {
        if name == "content" { style.content = parent.and_then(|parent| parent.content.clone()); } else { reset(style, parent, name); }
        return true;
    }
    if name == "content" { read_content(text, sheet).map(|content| style.content = content).is_some() }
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
        Item::Picture(picture) => format!("url({})", text_emphasis::written(&picture.url)),
        Item::Attribute { name, other: None } => format!("attr({})", syntax::written_name(name)),
        Item::Attribute { name, other: Some(other) } => format!("attr({}, {})", syntax::written_name(name), text_emphasis::written(other)),
        Item::Counter { name, between, style } => {
            let mut text = format!("counter{}({}", if between.is_some() { "s" } else { "" }, syntax::written_name(name));
            if let Some(between) = between { text += &format!(", {}", text_emphasis::written(between)); }
            if &**style != "decimal" { text += &format!(", {}", syntax::written_name(style)); }
            text + ")"
        }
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
    pub(crate) parts: Vec<Part>,
    /// Its number, if it is an item of a list.
    pub(crate) ordinal: i32,
}

/// What is in a box, as anonymous inline boxes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part { Text(String), Picture(BackgroundImage) }

impl Generated {
    /// How many nodes it has: its box and the parts in it.
    pub(crate) fn nodes(&self) -> usize { 1 + self.parts.len() }

    /// The style of one of its nodes.
    pub(crate) fn style_of(&self, part: Option<&Part>) -> Arc<Style> {
        match part {
            None => self.style.clone(),
            Some(Part::Text(_)) => self.text_style(),
            // An anonymous box has only what it inherits.
            Some(Part::Picture(_)) => {
                let style = &self.style;
                let mut own = Style::inherited(style);
                (own.root_font_size, own.spacing_rtl, own.writing) = (style.root_font_size, style.spacing_rtl, style.writing);
                Arc::new(own)
            }
        }
    }

    /// The pictures in it, with their numbers.
    pub(crate) fn pictures(&self) -> impl Iterator<Item = (usize, &BackgroundImage)> {
        self.parts.iter().enumerate().filter_map(|(at, part)| match part {
            Part::Picture(image) => Some((Self::picture(self.element, self.after, Some(at)), image)),
            Part::Text(_) => None,
        })
    }

    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.parts.iter().map(|part| match part { Part::Text(text) => text.clone(), Part::Picture(image) => format!("[{}]", image.url) }).collect()
    }

    /// The style of its text, which does not turn or fade a second time.
    fn text_style(&self) -> Arc<Style> {
        let style = &self.style;
        if style.transform.is_none() && style.translate.is_none() && style.opacity == 1. { return style.clone(); }
        Arc::new(Style { transform: Transform::None, translate: Transform::None, opacity: 1., ..Style::clone(style) })
    }

    /// The number of its background picture, or of that in one of its parts.
    /// Nodes that scripts add to the document change the places of the boxes
    /// behind them, but not this.
    pub(crate) fn picture(element: usize, after: bool, part: Option<usize>) -> usize { ((1 + part.map_or(0, |at| at + 1)) << 40) + element * 2 + usize::from(after) }

    pub(crate) fn tag(&self) -> &'static str { if self.after { "::after" } else { "::before" } }
}

/// Whether a number is that of a picture in the content of a box, and not that
/// of an element or a background.
pub(crate) fn shown(number: usize) -> bool { number >= 2 << 40 }

/// Whether there can be a picture at an address.
fn loadable(url: &str) -> bool { !url.is_empty() && (url.len() <= 2048 || crate::image_data::is_data(url)) && !url.chars().any(char::is_control) }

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

/// Whether an item of a list shows its number.
pub(super) fn numbered(styles: &[Arc<Style>]) -> bool { styles.iter().any(|style| shows_number(style)) }
fn shows_number(style: &Style) -> bool { style.list_item() && !matches!(style.list_style, ListStyle::None | ListStyle::Disc | ListStyle::Circle | ListStyle::Square) }

impl Sources<'_, '_> {
    fn language_around(&self, element: usize) -> Option<crate::text_language::Tag> {
        self.styles[self.parents[element].filter(|&parent| matches!(self.doc.nodes[parent].kind, NodeKind::Element { .. })).unwrap_or(element)].language
    }

    /// The boxes that these rules make, in the order of the document, and the
    /// numbers of list items that show one. What is in the boxes can depend on
    /// all elements and boxes before them.
    #[inline(never)]
    pub(super) fn generated(&self, asked: &[AskedBoxes], budget: &mut custom_properties::Budget, mut charge: impl FnMut(usize) -> Result<(), String>) -> Result<(Vec<Generated>, HashMap<usize, i32>), String> {
        let asked: HashMap<usize, &[Rules; 2]> = asked.iter().filter(|(node, _)| {
            let NodeKind::Element { tag, .. } = &self.doc.nodes[*node].kind else { return false };
            self.styles[*node].display != Display::None && !stands_alone(self.doc, *node, tag)
        }).map(|(node, rules)| (*node, rules)).collect();
        // Elements that share their style and their rules share these styles.
        let mut known: HashMap<(*const Style, bool, &Rules), Arc<Style>> = HashMap::new();
        let mut walk = counters::Walk::default();
        loop {
            let (mut found, mut ordinals) = (Vec::new(), HashMap::new());
            charge(self.doc.nodes.len().saturating_mul(2))?;
            let mut depth = 0usize;
            let mut steps = vec![(0, false)];
            let mut depths = Vec::new();
            while let Some((node, after)) = steps.pop() {
                if !after {
                    let style = &self.styles[node];
                    if style.display == Display::None { continue; }
                    // What has no box of its own changes no counter.
                    if style.display != Display::Contents && matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
                        walk.enter(self.parents[node].unwrap_or(usize::MAX), style);
                        if shows_number(style) { ordinals.insert(node, walk.item()); }
                    }
                    steps.push((node, true));
                    // Skipped contents are contained: what they count and the
                    // marks that they open are not seen outside.
                    // https://www.w3.org/TR/css-contain-2/#containment-style
                    if style.skip_contents { continue; }
                    if counters::boundary(style) { walk.bound(node); depths.push(depth); }
                    steps.extend(self.doc.nodes[node].children.iter().rev().map(|&child| (child, false)));
                }
                if let Some(rules) = asked.get(&node).filter(|_| !self.styles[node].skip_contents).map(|rules| &rules[usize::from(after)]) {
                    let named = rules.iter().any(|&(rule, _)| self.rules[rule].declarations.iter().any(|declaration| declaration.name == "content"));
                    if named || quotation(self.doc, node) {
                        let style = match known.get(&(Arc::as_ptr(&self.styles[node]), after, rules)) {
                            Some(style) => style.clone(),
                            None => {
                                charge(rules.iter().map(|&(rule, _)| self.rules[rule].declarations.len()).sum::<usize>().saturating_mul(8).saturating_add(64))?;
                                let style = Arc::new(self.box_style(&Asked { block: node, rules: rules.clone() }, after, &self.styles[node], budget));
                                known.insert((Arc::as_ptr(&self.styles[node]), after, rules), style.clone());
                                style
                            }
                        };
                        found.extend(self.filled(node, after, style, &mut depth, &mut walk, &mut charge)?);
                    }
                }
                if after {
                    walk.leave(node);
                    if counters::boundary(&self.styles[node]) { if let Some(outside) = depths.pop() { depth = outside; } }
                }
            }
            if !walk.again() { return Ok((found, ordinals)); }
        }
    }

    /// A box with what its style puts into it, or nothing if there is none.
    fn filled(&self, node: usize, after: bool, style: Arc<Style>, depth: &mut usize, walk: &mut counters::Walk, charge: &mut impl FnMut(usize) -> Result<(), String>) -> Result<Option<Generated>, String> {
        let content = style.content.clone();
        let Some(Content::List { items, .. }) = content.as_deref() else { return Ok(None) };
        if style.display == Display::None || items.iter().all(|item| *item == Item::Contents) { return Ok(None); }
        if style.display != Display::Contents { walk.enter(node, &style); }
        let ordinal = walk.item();
        let around = self.language_around(node);
        let (mut parts, mut text) = (Vec::new(), String::new());
        for item in items {
            match item {
                Item::Text(part) => text.push_str(part),
                // An address that leads nowhere leaves nothing.
                Item::Picture(image) => if loadable(&image.url) {
                    if !text.is_empty() { parts.push(Part::Text(std::mem::take(&mut text))); }
                    parts.push(Part::Picture(image.clone()));
                },
                Item::Attribute { name, other } => match self.attribute(node, name) {
                    Some(value) => { charge(value.len() / 64 + 1)?; text.push_str(value); }
                    None => text.push_str(other.as_deref().unwrap_or_default()),
                },
                Item::Counter { name, between, style } => {
                    // A name that nobody has defined stands for plain numbers.
                    let style = list_style_type_value(style).unwrap_or(ListStyle::Decimal);
                    let start = text.len();
                    let mut values = walk.values(node, name);
                    match between {
                        None => text.extend(values.next_back().map(|value| representation(style, value))),
                        Some(between) => for (at, value) in values.enumerate() {
                            if at > 0 { text.push_str(between); }
                            text.push_str(&representation(style, value));
                        },
                    }
                    charge((text.len() - start) / 16 + 1)?;
                }
                Item::OpenQuote => { text.push_str(&mark(&style.quotes, around, *depth, 0)); *depth += 1; }
                Item::NoOpenQuote => *depth += 1,
                // A mark that closes nothing does not show.
                Item::CloseQuote if *depth > 0 => { *depth -= 1; text.push_str(&mark(&style.quotes, around, *depth, 1)); }
                Item::NoCloseQuote => *depth = depth.saturating_sub(1),
                Item::CloseQuote | Item::Contents => {}
            }
        }
        if !text.is_empty() { parts.push(Part::Text(text)); }
        Ok(Some(Generated { element: node, after, style, parts, ordinal }))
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
            styles.extend(std::iter::once(None).chain(made.parts.iter().map(Some)).map(|part| made.style_of(part)));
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

/// Put the boxes of elements into their lists of children. Gives each new node
/// in the order of the nodes: its box, and which part it is if it is not the
/// box itself.
pub(crate) fn insert(nodes: &mut Vec<crate::html::Node>, generated: &[Generated], mut each: impl FnMut(&Generated, Option<usize>)) {
    for made in generated {
        let own = nodes.len();
        let element = |tag: &str, children| {
            let kind = NodeKind::Element { tag: tag.into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
            crate::html::Node { kind, children, namespace: Namespace::Html }
        };
        nodes.push(element(made.tag(), (own + 1..own + made.nodes()).collect()));
        each(made, None);
        for (at, part) in made.parts.iter().enumerate() {
            nodes.push(match part {
                Part::Text(text) => crate::html::Node { kind: NodeKind::Text(text.as_str().into()), children: Vec::new(), namespace: Namespace::None },
                Part::Picture(_) => element("img", Vec::new()),
            });
            each(made, Some(at));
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
        insert(&mut nodes, generated, |made, part| {
            parents.push(Some(part.map_or(made.element, |at| parents.len() - 1 - at)));
            styles.push(made.style_of(part.map(|at| &made.parts[at])));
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
