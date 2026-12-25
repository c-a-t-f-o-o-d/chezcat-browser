//! HTML tree construction for documents and fragments.
//! https://html.spec.whatwg.org/multipage/parsing.html#tree-construction
//!
//! One builder owns the open elements, the active formatting elements and the
//! insertion modes. Documents and every fragment context use the same rules.
use super::*;
use tokenizer::{Token, Tokenizer};

#[path = "html_tree_body.rs"]
mod body;
#[path = "html_tree_formatting.rs"]
mod formatting;
#[path = "html_live_parser.rs"]
mod live;
pub(crate) use live::LiveParser;
#[path = "html_tree_modes.rs"]
mod modes;
#[path = "html_tree_nodes.rs"]
mod nodes;
pub(super) use nodes::{empty_document, text_fragment};
use nodes::{Place, Tree};

/// A form element that contains the fragment context but not the new nodes.
const OUTER_FORM: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Initial, BeforeHtml, BeforeHead, InHead, InHeadNoscript, AfterHead,
    InBody, Text, InTable, InTableText, InCaption, InColumnGroup, InTableBody,
    InRow, InCell, InTemplate, AfterBody, InFrameset, AfterFrameset,
    AfterAfterBody, AfterAfterFrameset,
}

/// Element lists that end a search through the open elements.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope { Element, ListItem, Button, Table }

/// The element that receives a parsed fragment.
#[derive(Clone, Copy)]
pub(crate) struct FragmentContext<'a> {
    pub(crate) name: &'a str,
    pub(crate) namespace: Namespace,
    /// The `encoding` attribute, which matters for MathML annotation-xml.
    pub(crate) encoding: Option<&'a str>,
    pub(crate) mode: DocumentMode,
    /// Whether the context is a form element or inside one.
    pub(crate) in_form: bool,
}

impl<'a> FragmentContext<'a> {
    pub(crate) fn html(name: &'a str) -> Self {
        Self { name, namespace: Namespace::Html, encoding: None, mode: DocumentMode::NoQuirks, in_form: false }
    }
    fn html_name(&self) -> &'a str { if self.namespace == Namespace::Html { self.name } else { "" } }
}

pub(super) struct Options<'a> {
    pub(super) context: Option<FragmentContext<'a>>,
    pub(super) scripting: bool,
    pub(super) nodes: usize,
    /// Refuse a tree that reaches a limit. Otherwise keep the part before it.
    pub(super) strict: bool,
    /// Apply the rule that one open details element stays in a named group.
    pub(super) details: bool,
    pub(super) check: &'a dyn Fn() -> Result<(), String>,
}

struct Builder<'a> {
    options: Options<'a>,
    doc: Tree,
    tokenizer: Tokenizer,
    /// Open elements. A document starts with its html element, a fragment with
    /// the root record, which stands for the html element of the algorithm.
    stack: Vec<usize>,
    mode: Mode,
    original: Mode,
    templates: Vec<Mode>,
    head: Option<usize>,
    form: Option<usize>,
    formatting: formatting::Formatting,
    frameset_ok: bool,
    foster: bool,
    /// Characters whose place in a table depends on the characters after them.
    table_text: String,
    skip_line_feed: bool,
    acknowledged: bool,
    doctype: Option<usize>,
    titled: bool,
    named_details: bool,
    /// Physical depth or order may differ from the order of insertion.
    moved: bool,
    /// Some nodes may no longer be in the tree.
    dropped: bool,
    /// A node or depth limit stopped construction.
    full: bool,
    /// Stop when body content turns out to be a document.
    plain: bool,
    structured: bool,
    /// Write down the changes after the first script.
    log_scripts: bool,
    /// Stop at the end tag of a script, and at which script it stopped.
    pauses: bool,
    paused: Option<usize>,
    /// The distance from a position in the present input to the same position
    /// in the source of the document.
    shift: Option<isize>,
    /// The elements that an earlier parse made, by the end of their tags.
    known: live::Known,
}

/// Build a tree and report which node is the document type.
pub(super) fn build(input: &str, options: Options<'_>) -> Result<(Document, Option<usize>), String> {
    let mut builder = Builder::new(options)?;
    builder.run(input, true)?;
    builder.finish()
}

/// Build a document for scripts, which run while only the part before them
/// is in place. The tree is complete and comes with a log of its later part.
pub(super) fn build_document(input: &str, options: Options<'_>) -> Result<Document, String> {
    let mut builder = Builder::new(options)?;
    builder.log_scripts = builder.options.scripting;
    builder.run(input, true)?;
    let mut document = builder.finish()?.0;
    document.nodes.log_source(input);
    Ok(document)
}

/// Build body content without implied elements, or a document when the markup
/// has document structure of its own.
pub(super) fn build_plain(input: &str) -> Result<Document, String> {
    let options = |context| Options { context, scripting: false, nodes: MAX_NODES, strict: false, details: true, check: &|| Ok(()) };
    let mut builder = Builder::new(options(Some(FragmentContext { mode: DocumentMode::Quirks, ..FragmentContext::html("body") })))?;
    builder.plain = true;
    builder.doc = Tree::new("#document", DocumentMode::Quirks)?;
    builder.run(input, true)?;
    Ok(if builder.structured { build(input, options(None))? } else { builder.finish()? }.0)
}

#[cfg(test)]
pub(super) fn build_with_errors(input: &str, options: Options<'_>)
    -> Result<(Document, Vec<tokenizer::ParseError>), String>
{
    let mut builder = Builder::new(options)?;
    builder.tokenizer.record_errors();
    builder.run(input, true)?;
    let errors = builder.tokenizer.errors().to_vec();
    Ok((builder.finish()?.0, errors))
}

fn space(text: &str) -> usize {
    text.bytes().take_while(|&byte| tokenizer::space(byte)).count()
}

/// Elements in the special category. Foreign ones are listed separately.
pub(super) fn special_html(name: &str) -> bool {
    matches!(name, "address" | "applet" | "area" | "article" | "aside" | "base" | "basefont" | "bgsound"
        | "blockquote" | "body" | "br" | "button" | "caption" | "center" | "col" | "colgroup" | "dd" | "details"
        | "dir" | "div" | "dl" | "dt" | "embed" | "fieldset" | "figcaption" | "figure" | "footer" | "form"
        | "frame" | "frameset" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "header" | "hgroup" | "hr"
        | "html" | "iframe" | "img" | "input" | "keygen" | "li" | "link" | "listing" | "main" | "marquee"
        | "menu" | "meta" | "nav" | "noembed" | "noframes" | "noscript" | "object" | "ol" | "p" | "param"
        | "plaintext" | "pre" | "script" | "search" | "section" | "select" | "source" | "style" | "summary"
        | "table" | "tbody" | "td" | "template" | "textarea" | "tfoot" | "th" | "thead" | "title" | "tr"
        | "track" | "ul" | "wbr" | "xmp")
}

fn html_name(doc: &Document, node: usize) -> &str {
    if node == 0 { return "html"; }
    if doc.nodes[node].namespace == Namespace::Html { foreign_content::local(doc, node) } else { "" }
}

/// Elements that end the default scope and every scope that extends it.
pub(super) fn scope_boundary(doc: &Document, node: usize) -> bool {
    foreign_content::special(doc, node) || matches!(html_name(doc, node),
        "applet" | "caption" | "html" | "table" | "td" | "th" | "marquee" | "object" | "select" | "template")
}

fn heading(name: &str) -> bool { matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") }

fn table_section(name: &str) -> bool { matches!(name, "tbody" | "tfoot" | "thead") }

/// Current nodes that send misplaced content in front of the table.
fn table_structure(name: &str) -> bool { matches!(name, "table" | "tbody" | "tfoot" | "thead" | "tr") }

fn implied_end(name: &str) -> bool {
    matches!(name, "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc")
}

/// Elements that may stay open at the end of a document without an error.
fn may_stay_open(name: &str) -> bool {
    implied_end(name) || table_section(name) || matches!(name, "td" | "th" | "tr" | "body" | "html")
}

impl<'a> Builder<'a> {
    fn new(options: Options<'a>) -> Result<Self, String> {
        let context = options.context;
        let mode = context.map_or(DocumentMode::Quirks, |context| context.mode);
        let mut builder = Self {
            doc: Tree::new(context.map_or("#document", |context| context.name), mode)?,
            options,
            tokenizer: Tokenizer::new(),
            stack: Vec::new(),
            mode: Mode::Initial,
            original: Mode::Initial,
            templates: Vec::new(),
            head: None,
            form: None,
            formatting: formatting::Formatting::default(),
            frameset_ok: true,
            foster: false,
            table_text: String::new(),
            skip_line_feed: false,
            acknowledged: false,
            doctype: None,
            titled: false,
            named_details: false,
            moved: false,
            dropped: false,
            full: false,
            plain: false,
            structured: false,
            log_scripts: false,
            pauses: false,
            paused: None,
            shift: None,
            known: live::Known::default(),
        };
        let Some(context) = context else { return Ok(builder) };
        let state = match context.html_name() {
            "title" | "textarea" => tokenizer::State::Rcdata,
            "style" | "xmp" | "iframe" | "noembed" | "noframes" => tokenizer::State::Rawtext,
            "script" => tokenizer::State::Script,
            "noscript" if builder.options.scripting => tokenizer::State::Rawtext,
            "plaintext" => tokenizer::State::Plaintext,
            _ => tokenizer::State::Data,
        };
        builder.tokenizer.set_state(state);
        builder.stack.push(0);
        if context.html_name() == "template" { builder.templates.push(Mode::InTemplate); }
        builder.reset_mode();
        builder.form = context.in_form.then_some(OUTER_FORM);
        Ok(builder)
    }

    /// Process the input to its end or to a pause. Returns how many bytes are
    /// consumed. More input can follow unless this is the `last`.
    fn run(&mut self, input: &str, last: bool) -> Result<usize, String> {
        let check = self.options.check;
        for count in 0usize.. {
            if self.structured { break; }
            if self.paused.is_some() { return Ok(self.tokenizer.leave()); }
            if count % 16 == 0 { check()?; }
            let foreign = !self.stack.is_empty() && self.adjusted_namespace() != Namespace::Html;
            let more = match self.tokenizer.next(input, last, foreign, Some(check)) {
                Ok(Token::Suspended(consumed)) => return Ok(consumed),
                Ok(token) => self.token(token),
                Err(error) => Err(error),
            };
            match more {
                Ok(true) => {}
                Ok(false) => break,
                // The lenient document entry keeps the tree before its limit.
                Err(_) if self.full && !self.options.strict => break,
                Err(error) => return Err(error),
            }
        }
        Ok(input.len())
    }

    /// Process one token. The end of the input returns false.
    fn token(&mut self, token: Token<'_>) -> Result<bool, String> {
        let skip = std::mem::take(&mut self.skip_line_feed);
        if self.mode == Mode::InTableText && !matches!(token, Token::Characters(_)) { self.flush_table_text()?; }
        match token {
            Token::Characters(mut text) => {
                if skip && text.starts_with('\n') {
                    text = match text { Cow::Borrowed(text) => Cow::Borrowed(&text[1..]), Cow::Owned(mut text) => { text.remove(0); Cow::Owned(text) } };
                }
                self.characters(text)?;
            }
            Token::Tag(tag) if tag.closing => self.end_tag(tag)?,
            Token::Tag(mut tag) => {
                tag.end = self.shift.and_then(|shift| self.tokenizer.position().checked_add_signed(shift));
                self.start_tag(tag)?;
            }
            Token::Comment(data) => { let data = tokenizer::owned(data)?; self.markup(NodeKind::Comment(data.into()))?; }
            Token::Instruction { target, data } => self.markup(NodeKind::ProcessingInstruction { target, data: data.into() })?,
            Token::Doctype(token) => self.doctype(token)?,
            Token::End => { self.end_of_file()?; return Ok(false); }
            Token::Suspended(_) => {}
        }
        Ok(true)
    }

    fn error(&mut self, code: &'static str) -> Result<(), String> { self.tokenizer.error(code) }

    // Open elements

    fn current(&self) -> usize { *self.stack.last().expect("the html element stays open") }

    /// The local name of an HTML element, otherwise an empty string.
    fn html(&self, node: usize) -> &str { html_name(&self.doc, node) }

    fn current_html(&self) -> &str { self.html(self.current()) }

    /// The fragment context, while it takes the place of the current node.
    fn outer_context(&self) -> Option<FragmentContext<'a>> { self.options.context.filter(|_| self.stack.len() == 1) }

    fn context_is(&self, name: &str) -> bool { self.options.context.is_some_and(|context| context.html_name() == name) }

    fn adjusted_namespace(&self) -> Namespace {
        self.outer_context().map_or_else(|| self.doc.nodes[self.current()].namespace, |context| context.namespace)
    }

    fn special(&self, node: usize) -> bool { foreign_content::special(&self.doc, node) || special_html(self.html(node)) }

    fn in_scope_where(&self, scope: Scope, found: impl Fn(usize, &str) -> bool) -> bool {
        for &node in self.stack.iter().rev() {
            let name = self.html(node);
            if found(node, name) { return true; }
            if match scope {
                Scope::Table => matches!(name, "html" | "table" | "template"),
                _ => scope_boundary(&self.doc, node)
                    || scope == Scope::ListItem && matches!(name, "ol" | "ul")
                    || scope == Scope::Button && name == "button",
            } { return false; }
        }
        false
    }

    fn in_scope(&self, scope: Scope, target: &str) -> bool { self.in_scope_where(scope, |_, name| name == target) }

    fn is_open(&self, target: &str) -> bool { self.stack.iter().any(|&node| self.html(node) == target) }

    fn in_template(&self) -> bool { self.is_open("template") || self.context_is("template") }

    /// The html element never leaves the stack.
    fn pop(&mut self) -> bool { self.stack.len() > 1 && self.stack.pop().is_some() }

    fn pop_until(&mut self, found: impl Fn(&str) -> bool) {
        loop {
            let done = found(self.current_html());
            if !self.pop() || done { break; }
        }
    }

    fn pop_until_name(&mut self, target: &str) { self.pop_until(|name| name == target); }

    /// Close elements until the current node is one of a table context's.
    fn clear_to(&mut self, found: impl Fn(&str) -> bool) {
        while !matches!(self.current_html(), "template" | "html") && !found(self.current_html()) && self.pop() {}
    }

    fn generate_implied(&mut self, except: &str) {
        while implied_end(self.current_html()) && self.current_html() != except && self.pop() {}
    }

    /// Generate implied end tags, close the target and report open descendants.
    fn close_named(&mut self, target: &str, except: &str) -> Result<(), String> {
        self.generate_implied(except);
        if self.current_html() != target { self.error("end-tag-with-open-elements")?; }
        self.pop_until_name(target);
        Ok(())
    }

    /// Remove an element that may have open descendants.
    fn remove_open(&mut self, node: usize) {
        if let Some(at) = self.stack.iter().rposition(|&open| open == node) {
            // Later children are placed below elements the stack no longer lists.
            if at + 1 != self.stack.len() { self.moved = true; }
            self.stack.remove(at);
        }
    }

    // Insertion

    fn node_limit<T>(&mut self) -> Result<T, String> {
        self.full = true;
        Err(if self.options.context.is_some() { "HTML fragment node limit reached.".into() }
            else { format!("HTML document node limit reached ({} nodes).", self.options.nodes) })
    }

    /// Room for one more open element. Text-only elements close by themselves.
    fn check_depth(&mut self) -> Result<(), String> {
        // The document node counts as one open level above its html element.
        let open = self.stack.len() + usize::from(self.options.context.is_none());
        if open < MAX_DEPTH { return Ok(()); }
        self.full = true;
        Err(self.depth_error())
    }

    fn depth_error(&self) -> String {
        if self.options.context.is_some() { "HTML fragment depth limit reached.".into() }
        else { format!("HTML document nesting limit reached ({MAX_DEPTH} open nodes).") }
    }

    /// The appropriate place for inserting a node, as a parent and the child
    /// that follows. Template content belongs to the template record itself.
    fn place(&self, target: Option<usize>) -> Place {
        let target = target.unwrap_or_else(|| self.current());
        if !self.foster || !table_structure(self.html(target)) { return (target, None); }
        for (at, &node) in self.stack.iter().enumerate().rev() {
            match self.html(node) {
                "template" => return (node, None),
                "table" => return match self.doc.parent(node) {
                    Some(parent) => (parent, Some(node)),
                    None => (self.stack[at.saturating_sub(1)], None),
                },
                _ => {}
            }
        }
        (self.stack[0], None)
    }

    fn allocate(&mut self, kind: NodeKind, namespace: Namespace) -> Result<usize, String> {
        // Text of the source is as before. The rest is new to the document.
        let new = self.shift.is_none() || matches!(kind, NodeKind::Element { .. });
        let node = match self.known.spare() {
            Some(node) => { self.doc.renew(node, kind, namespace); node }
            None if self.doc.nodes.len() >= self.options.nodes => return self.node_limit(),
            None => self.doc.create(kind, namespace)?,
        };
        if new { self.doc.report_new(node)?; }
        Ok(node)
    }

    fn push_open(&mut self, node: usize) -> Result<(), String> {
        self.stack.try_reserve(1).map_err(|_| "Cannot reserve HTML element stack.")?;
        self.stack.push(node);
        Ok(())
    }

    fn create(&mut self, tag: &mut Tag, namespace: Namespace, place: Place) -> Result<usize, String> {
        let unsafe_nonce = tag.duplicate_attributes && matches!(tag.name.as_str(), "script" | "style" | "link");
        let kind = if namespace == Namespace::Html {
            let mut attrs = Vec::new();
            attrs.try_reserve_exact(tag.attrs.len()).map_err(|_| "Cannot reserve HTML element attributes.")?;
            attrs.extend(tag.attrs.drain(..).map(|(name, value)| Attribute::unqualified(name, value)));
            NodeKind::Element { tag: tokenizer::copy(&tag.name)?, expanded_name: Vec::new(), id: tag.id.take(), href: tag.href.take(), attrs }
        } else { foreign_content::element(tag, namespace)? };
        let node = match self.known.take(&self.doc, tag.end, &kind, namespace) {
            Some(node) => node,
            None => self.allocate(kind, namespace)?,
        };
        self.known.note(tag.end, node)?;
        self.doc.insert(node, place)?;
        if unsafe_nonce { self.doc.mark_unsafe_nonce(node)?; }
        if self.options.details && !self.named_details && namespace == Namespace::Html && self.doc.is_details(node) {
            self.named_details = self.doc.dom_attr(node, "open").is_some()
                && self.doc.dom_attr(node, "name").is_some_and(|name| !name.is_empty());
        }
        Ok(node)
    }

    /// Insert an HTML element and make it the current node.
    fn insert(&mut self, tag: &mut Tag) -> Result<usize, String> {
        self.check_depth()?;
        self.insert_text_element(tag)
    }

    /// Insert an element whose content is only text. It has no open descendants.
    fn insert_text_element(&mut self, tag: &mut Tag) -> Result<usize, String> {
        let node = self.create(tag, Namespace::Html, self.place(None))?;
        self.push_open(node)?;
        Ok(node)
    }

    /// Insert an element that never has children.
    fn insert_void(&mut self, tag: &mut Tag) -> Result<(), String> {
        self.acknowledged = true;
        self.create(tag, Namespace::Html, self.place(None)).map(|_| ())
    }

    fn insert_named(&mut self, name: &str) -> Result<usize, String> { self.insert(&mut Tag::bare(name)) }

    fn insert_foreign(&mut self, tag: &mut Tag, namespace: Namespace) -> Result<(), String> {
        if !tag.self_closing { self.check_depth()?; }
        let node = self.create(tag, namespace, self.place(None))?;
        if tag.self_closing { self.acknowledged = true; self.end_script(node) } else { self.push_open(node) }
    }

    fn insert_root(&mut self, tag: &mut Tag) -> Result<(), String> {
        let node = self.create(tag, Namespace::Html, (0, None))?;
        self.push_open(node)
    }

    fn insert_characters(&mut self, text: Cow<'_, str>) -> Result<(), String> {
        if text.is_empty() { return Ok(()); }
        let place = self.place(None);
        if self.doc.extend_text(place, &text)? { return Ok(()); }
        let node = self.allocate(NodeKind::Text(tokenizer::owned(text)?.into()), Namespace::None)?;
        self.doc.insert(node, place)
    }

    /// Insert a comment or processing instruction.
    fn markup(&mut self, kind: NodeKind) -> Result<(), String> {
        let place = match self.mode {
            _ if self.outer_context().is_some() || self.foreign_node() => self.place(None),
            Mode::Initial | Mode::BeforeHtml | Mode::AfterAfterBody | Mode::AfterAfterFrameset => (0, None),
            Mode::AfterBody => (self.stack[0], None),
            _ => self.place(None),
        };
        let node = self.allocate(kind, Namespace::None)?;
        self.doc.insert(node, place)
    }

    fn doctype(&mut self, token: doctype::Token) -> Result<(), String> {
        self.structured = self.plain;
        if self.mode != Mode::Initial { return self.error("unexpected-doctype"); }
        if token.name.as_deref() != Some("html") || token.public.is_some()
            || token.system.as_deref().is_some_and(|system| system != "about:legacy-compat") {
            self.error("non-conforming-doctype")?;
        }
        let (data, mode) = token.into_node();
        let node = self.allocate(NodeKind::DocumentType(data), Namespace::None)?;
        self.doc.insert(node, (0, None))?;
        self.doc.set_mode(mode);
        self.doctype = Some(node);
        self.mode = Mode::BeforeHtml;
        Ok(())
    }

    // Foreign content

    fn foreign_node(&self) -> bool { !self.stack.is_empty() && self.adjusted_namespace() != Namespace::Html }

    fn text_point(&self) -> bool {
        match self.outer_context() {
            Some(context) => context.namespace == Namespace::Other && foreign_content::math_text_name(context.name),
            None => foreign_content::math_text_point(&self.doc, self.current()),
        }
    }

    fn html_point(&self) -> bool {
        match self.outer_context() {
            Some(context) => foreign_content::html_point_name(context.namespace, context.name, context.encoding),
            None => foreign_content::html_point(&self.doc, self.current()),
        }
    }

    fn foreign_start(&self, name: &str) -> bool {
        if !self.foreign_node() || self.html_point() { return false; }
        if self.text_point() && !matches!(name, "mglyph" | "malignmark") { return false; }
        if name != "svg" || self.adjusted_namespace() != Namespace::Other { return true; }
        match self.outer_context() {
            Some(context) => context.name != "annotation-xml",
            None => foreign_content::local(&self.doc, self.current()) != "annotation-xml",
        }
    }

    /// Return to the nearest element that can hold HTML content.
    fn leave_foreign(&mut self) {
        while self.html(self.current()).is_empty() && !foreign_content::math_text_point(&self.doc, self.current())
            && !foreign_content::html_point(&self.doc, self.current()) && self.pop() {}
    }

    fn start_tag(&mut self, mut tag: Tag) -> Result<(), String> {
        if self.plain && matches!(tag.name.as_str(), "html" | "head" | "body" | "frameset") { self.structured = true; return Ok(()); }
        self.acknowledged = false;
        if self.foreign_start(&tag.name) {
            if foreign_content::breakout(&tag) {
                self.error("html-start-tag-in-foreign-content")?;
                self.leave_foreign();
                self.start(&mut tag)?;
            } else {
                let namespace = self.adjusted_namespace();
                self.insert_foreign(&mut tag, namespace)?;
            }
        } else { self.start(&mut tag)?; }
        if tag.self_closing && !self.acknowledged { self.error("non-void-html-element-start-tag-with-trailing-solidus")?; }
        Ok(())
    }

    fn end_tag(&mut self, tag: Tag) -> Result<(), String> {
        if !self.foreign_node() { return self.end(&tag.name); }
        let name = tag.name.as_str();
        if matches!(name, "br" | "p") {
            self.error("html-end-tag-in-foreign-content")?;
            self.leave_foreign();
            return self.end(name);
        }
        // Adjusted SVG names differ from the lowercase token only in case.
        if !foreign_content::local(&self.doc, self.current()).eq_ignore_ascii_case(name) || self.stack.len() == 1 {
            self.error("unexpected-end-tag")?;
        }
        for position in (1..self.stack.len()).rev() {
            let node = self.stack[position];
            if self.doc.nodes[node].namespace == Namespace::Html { return self.end(name); }
            if foreign_content::local(&self.doc, node).eq_ignore_ascii_case(name) {
                self.stack.truncate(position);
                return self.end_script(node);
            }
        }
        // A document always has an open HTML element above its foreign ones.
        Ok(())
    }

    /// The parser reached the end tag of an element. If it is a script, the
    /// script runs with the document as it is now.
    fn end_script(&mut self, node: usize) -> Result<(), String> {
        if !self.log_scripts && !self.pauses || foreign_content::resource_name(&self.doc.nodes[node]) != "script" { return Ok(()); }
        if self.pauses { self.paused = Some(node); return Ok(()); }
        self.doc.log_script(node)
    }

    /// The input ended inside this element. If it is a script, it never runs.
    fn cut_script(&mut self) {
        let node = self.current();
        if self.options.context.is_none() && self.html(node) == "script" { self.doc.cut_script(node); }
    }

    // Characters

    fn characters(&mut self, mut text: Cow<'_, str>) -> Result<(), String> {
        if self.foreign_node() && !self.text_point() && !self.html_point() {
            if text.bytes().any(|byte| byte != 0 && !tokenizer::space(byte)) { self.frameset_ok = false; }
            if text.contains('\0') {
                self.null_errors(&text)?;
                text = Cow::Owned(html_raw_text(&text, Some(self.options.check))?);
            }
            return self.insert_characters(text);
        }
        loop {
            if text.is_empty() { return Ok(()); }
            match self.mode {
                Mode::Text => return self.insert_characters(text),
                Mode::Initial | Mode::BeforeHtml | Mode::BeforeHead => {
                    let leading = space(&text);
                    text = after(text, leading);
                    if text.is_empty() { return Ok(()); }
                    self.leave_early_mode()?;
                }
                Mode::InHead | Mode::InHeadNoscript | Mode::AfterHead => {
                    let leading = space(&text);
                    self.insert_characters(Cow::Borrowed(&text[..leading]))?;
                    text = after(text, leading);
                    if text.is_empty() { return Ok(()); }
                    self.leave_early_mode()?;
                }
                Mode::InColumnGroup => {
                    if self.current_html() != "colgroup" { return self.keep_spaces(&text); }
                    let leading = space(&text);
                    self.insert_characters(Cow::Borrowed(&text[..leading]))?;
                    text = after(text, leading);
                    if text.is_empty() { return Ok(()); }
                    self.pop();
                    self.mode = Mode::InTable;
                }
                Mode::InTable | Mode::InTableBody | Mode::InRow => {
                    if !table_structure(self.current_html()) && self.current_html() != "template" {
                        self.character_errors(&text)?;
                        return self.fostered(|builder| builder.body_characters(text));
                    }
                    self.original = self.mode;
                    self.mode = Mode::InTableText;
                }
                Mode::InTableText => {
                    let text = self.without_nulls(text)?;
                    self.table_text.try_reserve(text.len()).map_err(|_| "Cannot reserve pending table characters.")?;
                    self.table_text.push_str(&text);
                    return Ok(());
                }
                Mode::InBody | Mode::InCaption | Mode::InCell | Mode::InTemplate => return self.body_characters(text),
                Mode::AfterBody | Mode::AfterAfterBody => {
                    let leading = space(&text);
                    self.body_characters(Cow::Borrowed(&text[..leading]))?;
                    text = after(text, leading);
                    if text.is_empty() { return Ok(()); }
                    self.error("content-after-body")?;
                    self.mode = Mode::InBody;
                }
                Mode::InFrameset | Mode::AfterFrameset | Mode::AfterAfterFrameset => return self.keep_spaces(&text),
            }
        }
    }

    /// Only whitespace has a place here. Every other character is ignored.
    fn keep_spaces(&mut self, text: &str) -> Result<(), String> {
        let mut kept = String::new();
        for ch in text.chars() {
            if u8::try_from(ch).is_ok_and(tokenizer::space) {
                kept.try_reserve(1).map_err(|_| "Cannot reserve HTML whitespace.")?;
                kept.push(ch);
            } else { self.error("unexpected-character")?; }
        }
        if self.mode == Mode::AfterAfterFrameset { self.body_characters(Cow::Owned(kept)) } else { self.insert_characters(Cow::Owned(kept)) }
    }

    fn null_errors(&mut self, text: &str) -> Result<(), String> {
        #[cfg(test)]
        for _ in 0..text.bytes().filter(|&byte| byte == 0).count() { self.error("null-character-in-content")?; }
        let _ = text;
        Ok(())
    }

    /// Every character is a token of its own in the algorithm.
    fn character_errors(&mut self, text: &str) -> Result<(), String> {
        #[cfg(test)]
        for _ in text.chars() { self.error("unexpected-character-in-table")?; }
        let _ = text;
        Ok(())
    }

    fn without_nulls<'t>(&mut self, text: Cow<'t, str>) -> Result<Cow<'t, str>, String> {
        if !text.contains('\0') { return Ok(text); }
        self.null_errors(&text)?;
        Ok(Cow::Owned(data_characters::without_nulls(tokenizer::owned(text)?, self.options.check)?))
    }

    fn body_characters(&mut self, text: Cow<'_, str>) -> Result<(), String> {
        let text = self.without_nulls(text)?;
        if text.is_empty() { return Ok(()); }
        self.reconstruct_formatting()?;
        if space(&text) < text.len() { self.frameset_ok = false; }
        self.insert_characters(text)
    }

    /// Place content of a table that does not belong there in front of it.
    fn fostered<T>(&mut self, insert: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        self.foster = true;
        let result = insert(self);
        self.foster = false;
        result
    }

    fn flush_table_text(&mut self) -> Result<(), String> {
        self.mode = self.original;
        let text = std::mem::take(&mut self.table_text);
        if space(&text) == text.len() { return self.insert_characters(Cow::Owned(text)); }
        self.character_errors(&text)?;
        self.fostered(|builder| builder.body_characters(Cow::Owned(text)))
    }

    // Completion

    fn finish(mut self) -> Result<(Document, Option<usize>), String> {
        if self.moved || self.dropped { self.settle()?; }
        if self.named_details { self.doc.close_details_groups(self.options.scripting, self.options.check)?; }
        (self.options.check)()?;
        Ok((self.doc.into_document(), self.doctype))
    }

    /// Fragment consumers expect each parent before its children, and no
    /// consumer expects unlinked nodes.
    fn settle(&mut self) -> Result<(), String> {
        let ordered = self.options.context.is_some();
        if !self.doc.settle(ordered, &mut self.doctype, self.options.check)? {
            return if self.options.strict { Err(self.depth_error()) } else { Ok(()) };
        }
        if self.dropped && self.titled { self.retitle(); }
        Ok(())
    }

    /// Use the first remaining title after its element left the tree.
    fn retitle(&mut self) {
        let mut pending = vec![0];
        while let Some(node) = pending.pop() {
            match self.html(node) {
                "title" => { let title = title_text(&self.doc, node); return self.doc.set_title(title); }
                "template" => {}
                _ => pending.extend(self.doc.nodes[node].children.iter().rev()),
            }
        }
        self.doc.set_title(String::new());
    }
}

/// Keep a useful window title even when the source spans lines.
pub(in crate::html) use nodes::close_details_groups;

/// The words of a title with one space between them.
pub(in crate::html) fn title_text(doc: &Document, node: usize) -> String {
    let mut title = String::new();
    for &child in &doc.nodes[node].children {
        if let NodeKind::Text(text) = &doc.nodes[child].kind {
            for word in text.as_str().split_ascii_whitespace() {
                if !title.is_empty() { title.push(' '); }
                title.push_str(word);
            }
        }
    }
    title
}

fn after(text: Cow<'_, str>, at: usize) -> Cow<'_, str> {
    if at == 0 { return text; }
    match text {
        Cow::Borrowed(text) => Cow::Borrowed(&text[at..]),
        Cow::Owned(mut text) => { text.drain(..at); Cow::Owned(text) }
    }
}

/// Apply one HTML tag rule to given open elements. Elements that the rule adds
/// are removed again, so a test sees only which elements stay open.
#[cfg(test)]
pub(super) fn open_after_tag(doc: &mut Document, stack: &[usize], name: &str, closing: bool) -> Vec<usize> {
    let context = FragmentContext::html("div");
    let mut builder = Builder::new(Options { context: Some(context), scripting: true, nodes: MAX_NODES, strict: true,
        details: false, check: &|| Ok(()) }).unwrap();
    let count = doc.nodes.len();
    builder.doc = Tree::reopen(std::mem::replace(doc, parse_fragment("", "div", true).unwrap()));
    builder.stack = stack.to_vec();
    if closing { builder.end(name).unwrap(); } else { builder.start(&mut Tag::bare(name)).unwrap(); }
    *doc = builder.doc.rewind(count);
    builder.stack.retain(|&node| node < count);
    builder.stack
}

/// Reopen one formatting element when its copies have used all their storage.
#[cfg(test)]
pub(super) fn reopen_without_storage(doc: &mut Document, open: &[usize], element: usize) -> (Result<(), String>, Vec<usize>) {
    let mut builder = Builder::new(Options { context: None, scripting: false, nodes: 100, strict: true, details: false,
        check: &|| Ok(()) }).unwrap();
    builder.doc = Tree::reopen(std::mem::replace(doc, parse_fragment("", "div", true).unwrap()));
    builder.stack = open.to_vec();
    builder.push_formatting(element).unwrap();
    builder.formatting.fill_storage();
    let result = builder.reconstruct_formatting();
    *doc = builder.doc.into_document();
    (result, builder.stack)
}
