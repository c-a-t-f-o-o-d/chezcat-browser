//! Document methods that change the input of the parser.
//! https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html
//!
//! While a script of the markup runs, the parser stands at its end tag, and
//! what the script writes is parsed there at once. A script in the written
//! text runs before the next character is parsed, and can write itself.
use super::*;
use crate::html::{LiveParser, NodeStore, Played};
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::{NativeAttributeChange, NativeParserChange, WrittenMarkup};
use script_interface_tables::{Act, Behavior, ChildDocuments, Handles, Refusal};

type Method = fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>;

const fn method(check: fn(&Bridge<'_>, u32, &[Value]) -> Result<(), Refusal>, act: Method) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check, act: Act::Native(act) }
}

const TEXT: Signature = Signature::new(&[Argument::variadic("text", Type::DomString)], Type::Undefined);

/// The other members of Document have no description yet.
pub(super) static INTERFACE: Interface<Handles> = Interface {
    name: "Document",
    parent: Parent::Named("Node"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.document_interface_receiver(object),
    constructor: None,
    mixins: &[],
    members: &[
        Member::read_only("URL", Type::UsvString, method(read, |bridge, object, _| bridge.document_member(object, "URL"))),
        Member::read_only("documentURI", Type::UsvString, method(read, |bridge, object, _| bridge.document_member(object, "documentURI"))),
        Member::read_only("compatMode", Type::DomString, method(read, |bridge, object, _| bridge.document_member(object, "compatMode"))),
        Member::read_only("contentType", Type::DomString, method(read, |bridge, object, _| bridge.document_member(object, "contentType"))),
        Member::read_only("referrer", Type::UsvString, method(read, |bridge, object, _| bridge.document_member(object, "referrer"))),
        Member::read_only("readyState", Type::DomString, method(read, |bridge, object, _| bridge.document_member(object, "readyState"))),
        Member::read_only("head", Type::Nullable(&Type::Interface("HTMLHeadElement")), method(read, |bridge, object, _| bridge.document_member(object, "head"))),
        Member::read_only("defaultView", Type::Any, method(read, |bridge, object, _| bridge.document_member(object, "defaultView"))),
        Member::attribute("title", Type::DomString, method(read, |bridge, object, _| bridge.document_member(object, "title")),
            method(read, |bridge, object, args| bridge.set_document_member(object, "title", &args[0]).map(|()| Value::Undefined))),
        Member::attribute("cookie", Type::DomString, method(read, |bridge, object, _| bridge.document_member(object, "cookie")),
            method(read, |bridge, object, args| bridge.set_document_member(object, "cookie", &args[0]).map(|()| Value::Undefined))),
        Member::operation("write", &[TEXT], method(writable, |bridge, _, args| bridge.document_write(args, ""))),
        Member::operation("writeln", &[TEXT], method(writable, |bridge, _, args| bridge.document_write(args, "\n"))),
        // The overload that opens a window is not described.
        Member::operation("open", &[Signature::new(&[Argument::optional("unused1", Type::Any), Argument::optional("unused2", Type::Any)], Type::Interface("Document"))],
            method(openable, |bridge, object, _| bridge.document_open().map(|()| Value::Host(object)))),
        Member::operation("close", &[Signature::new(&[], Type::Undefined)], method(markup, |bridge, object, _| { bridge.document_close(object); Ok(Value::Undefined) })),
    ],
    live: LiveProperties::NONE,
};

/// Every document has the member, so nothing is refused.
fn read(_: &Bridge<'_>, _: u32, _: &[Value]) -> Result<(), Refusal> { Ok(()) }

fn refused<T>(message: &str) -> Result<T, Refusal> { Err(("NotSupportedError", message.into())) }

fn markup(bridge: &Bridge<'_>, object: u32, _: &[Value]) -> Result<(), Refusal> {
    let xml = if object == DOCUMENT { bridge.doc.kind == crate::html::DocumentKind::Xml } else { bridge.inert_document_kind_for_node(object) == Some(crate::html::DocumentKind::Xml) };
    if xml { return Err(("InvalidStateError", "An XML document has no markup to write into.".into())); }
    Ok(())
}

fn openable(bridge: &Bridge<'_>, object: u32, args: &[Value]) -> Result<(), Refusal> {
    markup(bridge, object, args)?;
    if args.len() > 2 { return refused("Opening a window through a document is not implemented."); }
    if object != DOCUMENT { return refused("Opening a document without a window is not implemented."); }
    Ok(())
}

fn writable(bridge: &Bridge<'_>, object: u32, args: &[Value]) -> Result<(), Refusal> {
    markup(bridge, object, args)?;
    if object != DOCUMENT { return refused("Writing into a document without a window is not implemented."); }
    let writing = &bridge.state.writing;
    match writing.point {
        None => Ok(()),
        // The text has no effect.
        Some(_) if writing.aborted => Ok(()),
        Some(script) if writing.took_over || writing.rest.is_some() && bridge.doc.nodes.logs_script(script) => Ok(()),
        Some(_) => refused("document.write needs the source of the document, which is not kept here."),
    }
}

/// What startup still has to do for the markup after a script.
#[derive(Default)]
pub(super) struct Unparsed {
    /// The parsed title, until its element is in the document.
    pub(super) title: Option<String>,
    placed: HashSet<usize>,
    /// Base elements that the parser has not reached yet.
    pub(super) bases: Vec<usize>,
    /// The same for what names a set of style sheets.
    pub(super) sheet_sets: Vec<usize>,
    /// What the page has asked for ahead of the parser.
    pub(super) files: Option<script_document_base::AskedFiles>,
    /// The base element that took over since the last script, and the address
    /// that counted before it.
    pub(super) new_base: Option<(usize, crate::navigation::Location)>,
    /// Elements whose handler attributes are not compiled yet, or only the
    /// attribute of this name.
    added: Vec<(usize, Option<String>)>,
    handlers_full: bool,
    /// Nodes that the parser placed (true) or moved, and Text nodes that it
    /// extended, since the form controls last followed it.
    touched: Vec<(bool, usize)>,
}

#[derive(Default)]
pub(super) struct Writing {
    /// The parser stands at the end tag of this script, which is running.
    point: Option<usize>,
    /// Where the parser goes on once a script wrote something.
    parser: Option<Box<LiveParser>>,
    /// A script wrote, so the log of the loader's parse is of no more use.
    took_over: bool,
    /// What is written and how much of it is parsed. Each text was written by
    /// a script in the one before it.
    texts: Vec<(String, usize)>,
    pub(super) rest: Option<Box<Unparsed>>,
    /// The script comes from a file or is not part of the parsing, so it must
    /// not replace the document.
    ignored: bool,
    /// Scripts in written text belong to the parser.
    scripts: HashSet<usize>,
    /// Written elements that wait for their end tag.
    open: Vec<usize>,
    /// Elements of the source that the document never got.
    dropped: HashSet<usize>,
    /// How many of the texts were there when the script that runs began. What
    /// it writes comes before the rest of those.
    level: usize,
    /// The parser reached the end tag of this script last.
    ended: Option<usize>,
    /// Scripts in the order in which the parser reached their end tags.
    met: Vec<usize>,
    /// The parser waits for this script, which comes from a file.
    waits: Option<usize>,
    /// That script has no address. It waits for a style sheet and gets no event.
    inline: Option<usize>,
    /// Every script that it has waited for.
    waited: HashSet<usize>,
    /// Written scripts that run after parsing.
    deferred: Vec<usize>,
    /// Writing has no effect after the parser was aborted.
    aborted: bool,
    /// The parser has no source. A script opened the document.
    opened: bool,
    /// A script closed the document that it opened. The parser ends with the
    /// text that it has.
    closed: bool,
    /// Observers have not heard yet that the old content is gone.
    emptied: Vec<NativeChildListChange>,
    /// The states of readiness that the document goes through now.
    readiness: VecDeque<&'static str>,
    /// A script stopped the parser that runs it.
    halted: bool,
    /// Scripts that have arrived and wait for their turn.
    pub(super) answers: HashMap<usize, script_resources::OrderedResult>,
}

impl Writing {
    /// Enter a script or an event of it, or restore the state before it. The
    /// parser waits for the script at `point`. What another one writes comes
    /// after everything else.
    pub(super) fn enter(&mut self, point: Option<usize>, ignored: bool) -> (Option<usize>, bool, usize) {
        let level = if point.is_some() { self.texts.len() } else { 0 };
        (std::mem::replace(&mut self.point, point), std::mem::replace(&mut self.ignored, ignored), std::mem::replace(&mut self.level, level))
    }

    pub(super) fn leave(&mut self, before: (Option<usize>, bool, usize)) { (self.point, self.ignored, self.level) = before; }

    /// The parser waits for this script to arrive.
    pub(super) fn waits(&self) -> Option<usize> { self.waits }

    pub(super) fn go_on(&mut self) { (self.waits, self.ended) = (None, None); }

    /// Whether a script is prepared at its end tag. Only then the parser can
    /// wait for it or keep it for the end.
    pub(super) fn take_ended(&mut self, node: usize) -> bool { self.ended.take_if(|ended| *ended == node).is_some() && self.wrote_script(node) }

    pub(super) fn wait_for(&mut self, node: usize) {
        self.waits = Some(node);
        self.waited.insert(node);
    }

    pub(super) fn wait_with_inline(&mut self, node: usize) {
        self.wait_for(node);
        self.inline = Some(node);
    }

    pub(super) fn take_inline(&mut self, node: usize) -> bool { self.inline.take_if(|inline| *inline == node).is_some() }

    /// The parser will wait for this script of the source.
    pub(super) fn expect(&mut self, node: usize) { self.waited.insert(node); }

    /// Whether a script only runs when its turn in the document comes.
    pub(super) fn owns(&self, node: usize) -> bool { self.waited.contains(&node) || self.deferred.contains(&node) }

    pub(super) fn defer(&mut self, node: usize) { self.deferred.push(node); }

    pub(super) fn deferred(&self) -> &[usize] { &self.deferred }

    /// The place of a script in the order of parsing. Those before the first
    /// write have none and come first.
    pub(super) fn place(&self, node: usize) -> Option<usize> { self.met.iter().position(|met| *met == node) }

    pub(super) fn abort(&mut self) { self.aborted = true; }

    /// Whether a script stopped the parser that runs it.
    pub(super) fn halted(&self) -> bool { self.halted }

    pub(super) fn take_halted(&mut self) -> bool { std::mem::take(&mut self.halted) }

    /// The scripts that have not arrived never will.
    fn give_up_scripts(&mut self) {
        let missing = self.waited.iter().chain(&self.deferred).filter(|node| !self.answers.contains_key(node));
        self.dropped.extend(missing);
    }

    /// Forget the rest of the input. Nothing will continue the parser.
    pub(super) fn abandon(&mut self) {
        (self.waits, self.parser, self.rest) = (None, None, None);
        self.opened = false;
        self.answers.clear();
        self.texts.clear();
    }

    /// Forget the old parser. Its scripts that have not run never will.
    pub(super) fn restart(&mut self, parser: Box<LiveParser>, unparsed: Vec<usize>, aborted: bool) {
        let mut dropped = std::mem::take(&mut self.dropped);
        dropped.extend(unparsed);
        dropped.extend(self.waited.drain());
        dropped.extend(self.deferred.drain(..));
        *self = Self {
            parser: Some(parser), dropped, aborted, scripts: std::mem::take(&mut self.scripts), ignored: self.ignored,
            took_over: true, opened: true, rest: Some(Box::default()), ..Self::default()
        };
    }

    /// Observers have to hear that the old content is gone.
    pub(super) fn emptied_tree(&mut self, change: NativeChildListChange) { self.emptied.push(change); }

    pub(super) fn close(&mut self) { self.closed = true; }

    /// Whether the parser has to wait for a script to write or to close.
    pub(super) fn open_ended(&self) -> bool { self.opened && !self.closed }

    pub(super) fn opened(&self) -> bool { self.opened }

    /// Whether the parser of an opened document has something to do.
    pub(super) fn has_input(&self) -> bool { self.closed || !self.texts.is_empty() }

    /// A script in written text begins, and no other script runs around it.
    pub(super) fn begin_written(&mut self, node: usize) {
        if self.point.is_none() && self.wrote_script(node) { self.point = Some(node); }
    }

    pub(super) fn end_written(&mut self, node: usize) {
        self.point.take_if(|point| *point == node);
    }

    fn reached(&mut self, script: Option<usize>) {
        self.ended = script;
        self.met.extend(script);
    }

    pub(super) fn took_over(&self) -> bool { self.took_over }

    /// Whether the parser made this script from written text.
    pub(super) fn wrote_script(&self, node: usize) -> bool { self.scripts.contains(&node) }

    /// Whether written text took this element of the source out of the page.
    pub(super) fn dropped(&self, node: usize) -> bool { self.dropped.contains(&node) }
}

impl State {
    /// Keep ranges, detached nodes and the handler list in step with a change
    /// that the parser made.
    pub(super) fn follow_parser(&mut self, nodes: &NodeStore, played: Played) -> Option<Played> {
        let subtree = |root: usize| {
            let mut all = vec![root];
            let mut at = 0;
            while let Some(&node) = all.get(at) { all.extend(&nodes[node].children); at += 1; }
            all
        };
        let moved = match played {
            Played::Move(moved) => moved,
            Played::New(_) => return None,
            Played::Attribute(node, name) => {
                if let Some(rest) = &mut self.writing.rest { rest.added.push((node, Some(name.clone()))); }
                return Some(Played::Attribute(node, name));
            }
            Played::Text(node, length) => {
                if let Some(rest) = &mut self.writing.rest { rest.touched.push((false, node)); }
                return Some(Played::Text(node, length));
            }
        };
        if let Some(from) = moved.from.filter(|_| !self.ranges.is_empty()) {
            self.ranges_remove(from.parent, from.position, 1, &subtree(moved.node));
        }
        let Some(to) = moved.to else { return Some(Played::Move(moved)) };
        self.ranges_insert(to.parent, to.position, 1);
        if let Some(rest) = &mut self.writing.rest { rest.touched.push((moved.from.is_none(), moved.node)); }
        if let Some(rest) = self.writing.rest.as_mut().filter(|_| moved.from.is_none()) {
            if rest.placed.insert(moved.node) { rest.added.push((moved.node, None)); }
        }
        // A script may have taken the parent out of the document.
        let detached = self.detached_nodes.contains(&to.parent);
        if detached != self.detached_nodes.contains(&moved.node) {
            for node in subtree(moved.node) {
                if detached { self.detached_nodes.insert(node); } else { self.detached_nodes.remove(&node); }
            }
        }
        Some(Played::Move(moved))
    }

    pub(super) fn take_parsed_title(&mut self) -> Option<String> { self.writing.rest.as_mut()?.title.take() }

    /// Whether the parser put this node into the document after a script.
    pub(super) fn parser_placed(&self, node: usize) -> bool {
        self.writing.rest.as_ref().is_some_and(|rest| rest.placed.contains(&node))
    }
}

/// The records that observers get for changes of the parser.
pub(super) fn parser_records(doc: &Document, changes: Vec<Played>) -> Vec<NativeParserChange> {
    let handle = |node: usize| if node == 0 { DOCUMENT } else { node_handle(node) };
    // The contents of a template are another tree.
    let parked = |node: usize| doc.nodes.ancestors(node).skip(1).any(|ancestor| doc.parked_template(ancestor));
    let mut records = Vec::new();
    let mut new = HashSet::new();
    for change in changes {
        let moved = match change {
            Played::New(_) => continue,
            Played::Move(moved) => moved,
            Played::Attribute(node, name) => {
                records.push(NativeParserChange::Attribute(handle(node), NativeAttributeChange { local_name: name.into(), namespace: None, old_value: None }));
                continue;
            }
            Played::Text(node, length) => {
                // Nobody has seen a new node with less text.
                if new.contains(&node) || parked(node) { continue; }
                let NodeKind::Text(text) = &doc.nodes[node].kind else { continue };
                let old = match text.raw_units() {
                    Some(units) => Value::StringUnits(units[..length.min(units.len())].to_vec()),
                    None => Value::String(text.as_str().get(..length).unwrap_or_default().to_owned()),
                };
                records.push(NativeParserChange::Text(handle(node), old));
                continue;
            }
        };
        if moved.from.is_none() { new.insert(moved.node); }
        if parked(moved.node) { continue; }
        for (place, added) in [(moved.from, false), (moved.to, true)] {
            let Some(place) = place else { continue };
            let nodes = vec![handle(moved.node)];
            let (added, removed) = if added { (nodes, Vec::new()) } else { (Vec::new(), nodes) };
            records.push(NativeParserChange::Children(NativeChildListChange { target: handle(place.parent), added, removed,
                previous: place.previous.map(handle), next: place.next.map(handle) }));
        }
    }
    records
}

impl Bridge<'_> {
    /// Replace the document with an empty one that scripts write into. While a
    /// script of the parser runs this does nothing, nor while the document
    /// is left or after its parser was aborted.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document-open-steps
    fn document_open(&mut self) -> Result<(), String> {
        if self.state.writing.point.is_some() || self.state.writing.aborted || self.leaving() { return Ok(()); }
        self.replace_document()
    }

    fn leaving(&self) -> bool { self.state.retiring || self.state.beforeunload_dispatching }

    fn document_close(&mut self, object: u32) {
        if object != DOCUMENT || !self.state.writing.opened { return; }
        self.state.writing.closed = true;
        self.state.dynamic.ordered_retry = Some(Instant::now());
    }

    /// Tell observers that the old content is gone, and end a closed document
    /// if nothing holds its parser.
    pub(super) fn settle_document(&mut self, observed: bool) -> Vec<NativeParserChange> {
        let mut records: Vec<_> = std::mem::take(&mut self.state.writing.emptied).into_iter().map(NativeParserChange::Children).collect();
        let writing = &self.state.writing;
        if writing.opened && writing.closed && writing.point.is_none() && writing.waits.is_none() && writing.texts.is_empty() {
            records.extend(self.parse_source(observed).records);
            self.state.ready = "interactive";
            self.state.writing.readiness.push_back("interactive");
        }
        records
    }

    pub(super) fn begin_readiness_event(&mut self) -> Result<Option<usize>, String> {
        let Some(ready) = self.state.writing.readiness.pop_front() else { return Ok(None) };
        self.state.ready = ready;
        self.begin_trusted_base_event(DOCUMENT, "readystatechange").map(Some)
    }

    /// Stop loading: cancel the requests of the page and a navigation that
    /// has not begun, and abort the parser. After parsing, the load event no
    /// longer waits for the files.
    /// https://html.spec.whatwg.org/multipage/nav-history-apis.html#dom-window-stop
    pub(super) fn window_stop(&mut self) {
        if self.state.retiring { return; }
        if !self.leaving() { self.state.navigation = None; }
        self.state.xhr.stop();
        self.state.stopped_downloads.extend(self.state.fetch.stop());
        self.state.clear_stylesheet_requests();
        self.state.images.clear_requests();
        self.state.dynamic.stop();
        self.state.stopped = true;
        if self.state.ready != "loading" {
            self.state.writing.give_up_scripts();
            if self.state.startup.is_some() { self.state.dynamic.ordered_retry = Some(Instant::now()); }
            return;
        }
        // A startup that runs has left its place.
        self.state.writing.halted = self.state.startup.take().is_none();
        self.state.writing.abandon();
        self.state.writing.abort();
        self.state.aborted = false;
        self.state.ready = "interactive";
        self.state.writing.readiness.extend(["interactive", "complete"]);
    }

    /// The call was checked. A script that the parser does not wait for opens
    /// the document first, unless it comes from a file.
    fn document_write(&mut self, args: &[Value], end: &str) -> Result<Value, String> {
        if self.state.writing.aborted { return Ok(Value::Undefined); }
        if self.state.writing.point.is_none() && !self.state.writing.opened {
            if self.state.writing.ignored || self.leaving() { return Ok(Value::Undefined); }
            self.replace_document()?;
        }
        let mut text = String::new();
        for value in args {
            let part = self.dom_text(value)?;
            let part = part.as_str();
            if text.len().saturating_add(part.len()) > self.state.limits.host.string_bytes { return Err("Written markup exceeds the host string limit.".into()); }
            text.try_reserve(part.len() + end.len()).map_err(|_| "Cannot reserve written markup.")?;
            text.push_str(part);
        }
        text.push_str(end);
        // The text is parsed once, and its nodes keep about as much.
        self.state.work(text.len())?;
        self.state.copies(text.len())?;
        if text.len() > self.state.retained_limit.saturating_sub(self.state.retained) { return Err("Written markup storage allowance exhausted.".into()); }
        if let Some(script) = self.state.writing.point.filter(|_| !self.state.writing.took_over) { self.take_over_parser(script)?; }
        // What an interrupted script leaves of the text is parsed later.
        if self.state.writing.opened { self.state.dynamic.ordered_retry = Some(Instant::now()); }
        let writing = &mut self.state.writing;
        // While the parser waits, text only follows what the same script wrote
        // before.
        if let Some((kept, _)) = writing.texts.get_mut(writing.level).filter(|_| writing.waits.is_some()) {
            if kept.len().saturating_add(text.len()) > self.state.limits.host.string_bytes { return Err("Written markup exceeds the host string limit.".into()); }
            kept.try_reserve(text.len()).map_err(|_| "Cannot reserve written markup.")?;
            kept.push_str(&text);
            writing.level += 1;
            return Ok(Value::Undefined);
        }
        writing.texts.push((text, 0));
        Ok(Value::Undefined)
    }

    /// Recover the parser at the script that runs. From here on the document
    /// is parsed as scripts write it.
    fn take_over_parser(&mut self, script: usize) -> Result<(), String> {
        self.state.work(self.doc.nodes.len())?;
        let source = self.doc.nodes.end_log().ok_or("The document has no source.")?;
        let writing = &mut self.state.writing;
        writing.took_over = true;
        if let Some(rest) = &mut writing.rest { rest.title = None; }
        writing.parser = Some(Box::new(LiveParser::resume(source, script, self.state.node_limit)?));
        Ok(())
    }

    /// Parse the text that was written last, up to the next script in it. The
    /// script before it has returned.
    pub(super) fn parse_written_text(&mut self, observed: bool) -> Option<WrittenMarkup> {
        if self.state.writing.waits.is_some() {
            self.state.writing.level = self.state.writing.level.saturating_sub(1);
            return None;
        }
        let (text, at) = self.state.writing.texts.pop()?;
        let mut parser = self.state.writing.parser.take()?;
        let result = parser.write(self.doc, &text[at..]);
        self.state.retained = self.state.retained.saturating_add(text.len() - at);
        let script = result.as_ref().ok().copied().flatten().map(|(node, used)| {
            self.state.writing.texts.push((text, at + used));
            node
        });
        self.state.writing.level = self.state.writing.texts.len();
        self.state.writing.reached(script);
        let mut records: Vec<_> = std::mem::take(&mut self.state.writing.emptied).into_iter().map(NativeParserChange::Children).collect();
        records.extend(self.follow_live_parser(&mut parser, observed));
        self.keep_parser(parser, result.map(|_| ()));
        Some(WrittenMarkup { records, script })
    }

    /// Go on after a script that wrote: first with what is left of its texts,
    /// then with the source. No script means that everything is parsed.
    pub(super) fn parse_source(&mut self, observed: bool) -> WrittenMarkup {
        let mut records = Vec::new();
        while let Some(part) = self.parse_written_text(observed) {
            records.extend(part.records);
            if part.script.is_some() { return WrittenMarkup { records, script: part.script }; }
        }
        if self.state.writing.open_ended() { return WrittenMarkup { records, script: None }; }
        self.state.writing.opened = false;
        let Some(mut parser) = self.state.writing.parser.take() else { return WrittenMarkup { records, script: None } };
        let result = parser.advance(self.doc);
        records.extend(self.follow_live_parser(&mut parser, observed));
        let script = result.as_ref().ok().copied().flatten();
        self.state.writing.reached(script);
        self.keep_parser(parser, result.map(|_| ()));
        if script.is_none() { self.end_source(); }
        WrittenMarkup { records, script }
    }

    /// An error ends the parser. The document stays as far as it got.
    fn keep_parser(&mut self, parser: Box<LiveParser>, result: Result<(), String>) {
        if let Err(error) = result {
            self.state.error("document.write", &error);
            self.state.writing.texts.clear();
            self.state.writing.dropped.extend(parser.dropped());
            return;
        }
        self.state.writing.parser = Some(parser);
    }

    fn end_source(&mut self) {
        if let Some(parser) = self.state.writing.parser.take() { self.state.writing.dropped.extend(parser.dropped()); }
        let open = std::mem::take(&mut self.state.writing.open);
        self.connect_written(&open);
        if let Some(script) = self.doc.nodes.cut_script() { self.never_start(script); }
        // An element of the source can have got another form around it.
        if let Err(error) = self.state.work(self.doc.nodes.len()) { return self.state.error("Written form controls", &error); }
        for (node, control) in Forms::new(self.doc).controls {
            match self.forms.controls.get_mut(&node) {
                Some(known) => (known.owner, known.group_root, known.disabled) = (control.owner, control.group_root, control.disabled),
                None => { self.forms.controls.insert(node, control); }
            }
        }
        let dropped = &self.state.writing.dropped;
        self.forms.controls.retain(|node, _| !dropped.contains(node));
    }

    /// Mark a script that the end of the input cut off as started.
    pub(super) fn never_start(&mut self, script: usize) {
        match self.prepare_dynamic_script_start(script, 0) {
            Ok(start) => self.commit_dynamic_script_start(start),
            Err(error) => self.state.error("Unfinished script", &error),
        }
    }

    fn follow_live_parser(&mut self, parser: &mut LiveParser, observed: bool) -> Vec<NativeParserChange> {
        let changes = parser.changes();
        if let Err(error) = self.state.ensure_node_sets(self.doc.nodes.len()) {
            self.state.error("document.write", &error);
            return Vec::new();
        }
        let title = self.doc.title.clone();
        let mut moves = Vec::new();
        for change in changes {
            if let Played::New(node) = change {
                self.state.dom.created.insert(node);
                self.state.retained = self.state.retained.saturating_add(node_bytes(&self.doc.nodes[node]));
                if html_script_element(self.doc, node) { self.state.writing.scripts.insert(node); }
                if matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) { self.state.writing.open.push(node); }
                continue;
            }
            let moved = self.state.follow_parser(&self.doc.nodes, change);
            if observed { moves.extend(moved); }
        }
        self.state.dom_committed();
        self.state.dirty = true;
        self.state.layout_changed();
        // A title that a script made before the parsed one stays.
        if title != self.doc.title && matches!(self.state.title_element(self.doc), Ok(Some(first)) if !self.state.parser_placed(first)) {
            self.doc.title = title;
        }
        let (open, closed) = std::mem::take(&mut self.state.writing.open).into_iter().partition(|&node| parser.is_open(node));
        self.state.writing.open = open;
        self.connect_written(&closed);
        self.follow_parsed_controls();
        self.finish_written_options(&closed);
        self.set_parsed_handlers();
        parser_records(self.doc, moves)
    }

    /// Bring the form controls in step with what the parser placed.
    pub(super) fn follow_parsed_controls(&mut self) {
        let Some(touched) = self.state.writing.rest.as_mut().map(|rest| std::mem::take(&mut rest.touched)) else { return };
        if touched.is_empty() || self.forms.controls.is_empty() { return; }
        self.forms.follow_parser(self.doc, &touched);
        if let Err(error) = self.settle_form_owners(touched.iter().map(|&(_, node)| node)) { self.state.error("Parsed form controls", &error); }
    }

    /// Give the elements that the parser added their event handlers. The text
    /// of a handler becomes a function when it is first needed.
    fn set_parsed_handlers(&mut self) {
        let Some(added) = self.state.writing.rest.as_mut().map(|rest| std::mem::take(&mut rest.added)) else { return };
        for (node, only) in added {
            let connected = self.doc.nodes.connected(node);
            if only.is_none() && connected && self.doc.active(node) { self.state.note_autofocus(self.doc, node); }
            if let Err(error) = self.state.work(1) { return self.state.error("inline handler scan", &error); }
            if connected && !self.doc.active(node) || self.doc.nodes.ancestors(node).skip(1).any(|ancestor| self.doc.inert_children(ancestor)) { continue; }
            self.copied_handlers([node], only.is_some());
        }
    }

    /// Give finished elements of written text what the loader gives those of
    /// the source: images, style sheets, policies and form state. A failure
    /// belongs to the element. It does not stop the parser.
    fn connect_written(&mut self, nodes: &[usize]) {
        let mut controls = Vec::new();
        for &node in nodes {
            if self.doc.nodes[node].namespace != crate::html::Namespace::Html || !self.doc.nodes.connected(node) || !self.doc.active(node) { continue; }
            if forms::kind(self.doc, node).is_some() { controls.push(node); }
            let result = match tag(self.doc, node) {
                "img" => self.prepare_image_connections(&[node], true).map(|plans| self.commit_image_connections(plans)),
                "style" => self.prepare_style_transfers(&[node], &[], true).map(|sheets| {
                    self.commit_inline_sheet_batch(sheets);
                    self.state.parsed_link(self.doc, node);
                    self.state.parsed_style(node);
                }),
                "link" => { let queued = self.queue_dynamic_stylesheet(node); self.state.parsed_link(self.doc, node); queued }
                "meta" => { self.connect_written_meta(node); self.doc.name_sheet_set(node); Ok(()) }
                "base" => {
                    if self.doc.first_base() == Some(node) { self.follow_base(Some(node)); }
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(error) = result {
                let label = format!("Written {} node {node}", tag(self.doc, node));
                self.state.error(&label, &error);
            }
        }
        let (doc, state) = (&*self.doc, &mut *self.state);
        self.forms.add_parsed(doc, &controls, |id| state.document_id(doc, crate::dom_string::DomStringRef::Scalar(id)).ok().flatten());
    }

    fn connect_written_meta(&mut self, node: usize) {
        let Some(content) = self.doc.attr(node, "content") else { return };
        if self.doc.attr(node, "http-equiv").is_some_and(|value| value.trim().eq_ignore_ascii_case("content-security-policy")) {
            let content = content.to_owned();
            self.state.dynamic.policy.add_meta(&content, node);
            self.state.eval_allowed = self.state.dynamic.policy.allows_eval().is_ok();
            self.doc.style_policy = self.state.dynamic.policy.clone();
        } else if self.doc.attr(node, "name").is_some_and(|name| name.eq_ignore_ascii_case("referrer")) {
            let policy = crate::http::script_referrer::Policy::from_meta_content(content);
            self.apply_referrer_meta_change(policy);
        }
    }
}

impl Page {
    /// Compile the handler attributes of elements that the parser added.
    pub(super) fn install_added_handlers(&mut self, doc: &Document) {
        let Some(mut rest) = self.state.writing.rest.take() else { return };
        if !rest.added.is_empty() {
            let policy = self.state.dynamic.policy.clone();
            for (node, only) in std::mem::take(&mut rest.added) {
                if only.is_none() && doc.nodes.connected(node) && doc.active(node) { self.state.note_autofocus(doc, node); }
                if rest.handlers_full { continue; }
                if let Err(error) = self.state.work(1) {
                    self.state.error("inline handler scan", &error);
                    break;
                }
                let apart = doc.nodes.ancestors(node).skip(1).any(|ancestor| doc.inert_children(ancestor));
                if apart || doc.nodes.connected(node) && !doc.active(node) { continue; }
                rest.handlers_full = !self.install_content_handlers(doc, &policy, node, only.as_deref());
            }
        }
        self.state.writing.rest = Some(rest);
    }

    /// Run a script that only exists because of what a script wrote. The
    /// parser waits for one with an address.
    pub(super) fn run_written_script(&mut self, doc: &mut Document, forms: &mut Forms, node: usize) {
        let mut bridge = Bridge { doc: &mut *doc, forms: &mut *forms, state: &mut self.state };
        match bridge.prepare_connected_dynamic_script(node) {
            Ok(Some(inline)) => {
                bridge.state.current_script = inline.previous;
                let script = Script { node, source: inline.source, label: crate::loader::ScriptLabel::parser_inline(format!("inline node {node}")) };
                self.run_script(doc, forms, &script, None);
            }
            Ok(None) => {}
            Err(error) => self.state.error("Written script", &error),
        }
    }
}

#[cfg(test)]
#[path = "script_document_write_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "script_partial_document_tests.rs"]
mod partial_document_tests;
