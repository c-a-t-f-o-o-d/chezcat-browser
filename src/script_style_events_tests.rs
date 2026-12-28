//! `load` and `error` of style elements.
use super::*;

const HELP: &str = "<!doctype html><html><head><script>var log=[];function add(css){var style=document.createElement('style');style.append(css);style.onload=function(event){log.push('new '+event.type+event.bubbles+event.cancelable+event.isTrusted)};document.head.append(style);return style}</script>";

struct Shown { doc: Document, forms: Forms, page: Page }

impl Shown {
    /// The page up to the event `load` of the window.
    fn open(markup: &str, policy: &str) -> Self { Self::open_at("https://style.test/", markup, policy) }

    fn open_at(address: &str, markup: &str, policy: &str) -> Self {
        let mut doc = crate::html::parse_loaded_document_with_scripting(&format!("{HELP}{markup}"), true, &|| Ok(())).unwrap();
        let sources: Vec<Script> = (0..doc.nodes.len()).filter(|&node| doc.nodes.logs_script(node)).map(|node| {
            let source = doc.nodes[node].children.iter().map(|&child| match &doc.nodes[child].kind { NodeKind::Text(text) => text.as_str(), _ => "" }).collect();
            Script { node, source, label: format!("inline node {node}").into() }
        }).collect();
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        let home = crate::navigation::Location::home();
        page.set_location(&if address.is_empty() { crate::navigation::Location { path: Some("C:/pages/page.html".into()), url: None, ..home } } else { crate::navigation::address(address, &home).unwrap() });
        let mut set = crate::csp::PolicySet::default();
        if !policy.is_empty() { set.add_header(policy); }
        doc.style_policy = set.clone();
        page.start_before_load(&mut doc, &mut forms, &sources, &set);
        page.finish_loading(&mut doc, &mut forms);
        assert_eq!(page.state.errors, 0, "{markup}\n{}", page.report());
        Self { doc, forms, page }
    }

    fn eval(&mut self, source: &str) {
        assert_eq!(self.page.console_eval(&mut self.doc, &mut self.forms, source).errors, 0, "{source}\n{}", self.page.report());
    }

    fn log(&mut self) -> String {
        self.eval("document.documentElement.setAttribute('data-log',log.join(' '));log=[]");
        let root = (0..self.doc.nodes.len()).find(|&node| tag(&self.doc, node) == "html" && self.doc.nodes.connected(node)).unwrap();
        self.doc.attr(root, "data-log").unwrap().to_owned()
    }

    fn turn(&mut self) -> bool { self.page.poll_timer(&mut self.doc, &mut self.forms).is_some() }
    fn turns(&mut self) { for _ in 0..100 { if !self.turn() { return; } } panic!("The page does not get quiet."); }
}

const EVENTS: &str = "<script>document.addEventListener('DOMContentLoaded',function(){log.push('content')});window.onload=function(){log.push('load')};document.addEventListener('load',function(event){log.push('seen '+event.target.id)},true)</script>";

#[test]
fn a_style_element_of_the_markup_hears_load_before_the_next_script() {
    let mut page = Shown::open(&format!("{EVENTS}<style id=a onload=\"log.push('a '+event.type+(this===event.target))\">i{{}}</style><script>log.push('one')</script>\
        <style id=b media=print onload=\"log.push('b')\">b{{color:red}}</style><style id=c onload=\"log.push('c')\"></style><script>log.push('two')</script>\
        <body><style id=d onload=\"log.push('d')\">not a rule</style><p>x"), "");
    page.turns();
    assert_eq!(page.log(), "seen a a loadtrue one seen b b seen c c two seen d d content load");
}

#[test]
fn a_style_element_without_a_sheet_hears_nothing() {
    let quiet = "onload=\"log.push('load '+id)\" onerror=\"log.push('error '+id)\"";
    let markup = format!("<style id=a type='text/css; charset=utf-8' {quiet}>i{{}}</style><style id=b type=TEXT/CSS {quiet}>i{{}}</style><style id=c type=text/plain {quiet}>i{{}}</style>\
        <style id=d type='' {quiet}>i{{}}</style><template><style id=e {quiet}>i{{}}</style></template><p>x");
    let mut page = Shown::open(&markup, "");
    page.turns();
    assert_eq!(page.log(), "load b load d");
    // The policy refuses the one without the right nonce.
    let mut page = Shown::open("<p>x", "style-src 'nonce-right'");
    page.eval("add('i{}');var style=document.createElement('style');style.setAttribute('nonce','right');style.append('i{}');style.onload=function(){log.push('admitted')};document.head.append(style)");
    page.turns();
    assert_eq!(page.log(), "admitted");
}

#[test]
fn every_update_by_a_script_is_a_task_of_its_own() {
    let mut page = Shown::open("<p>x", "");
    page.eval("var style=add('i{}');log.push('end of the script');Promise.resolve().then(function(){log.push('microtask')})");
    assert_eq!(page.log(), "end of the script microtask");
    assert!(page.turn());
    assert_eq!(page.log(), "new loadfalsefalsetrue");
    assert!(!page.turn());
    for change in ["style.append('b{}')", "style.textContent='u{}'", "style.firstChild.data='s{}'", "style.innerHTML='p{}'", "style.firstChild.remove()", "document.body.append(style)"] {
        page.eval(change);
        assert_eq!(page.log(), "", "{change}");
        page.turns();
        assert_eq!(page.log(), "new loadfalsefalsetrue", "{change}");
    }
    // Two changes are two updates, and the element can leave before its event.
    page.eval("style.textContent='a{}';style.textContent='b{}';style.remove()");
    page.turns();
    assert_eq!(page.log(), "new loadfalsefalsetrue new loadfalsefalsetrue");
    page.eval("style.textContent='i{}'");
    page.turns();
    assert_eq!(page.log(), "", "outside of the document it has no sheet");
}

#[test]
fn a_style_element_that_a_script_adds_while_loading_comes_before_the_event_of_the_window() {
    let mut page = Shown::open(&format!("{EVENTS}<script>add('i{{}}').id='x';log.push('one')</script><script>log.push('two')</script><p>x"), "");
    page.turns();
    assert_eq!(page.log(), "one two content seen x new loadfalsefalsetrue load");
}

#[test]
fn a_written_style_element_hears_load_once_and_before_the_next_script() {
    let mut page = Shown::open("<body><script>document.write('<style id=w onload=\"log.push(id)\">i{}</style><i>x</i>');log.push('writer')</script><style id=after onload=\"log.push(id)\">i{}</style><script>log.push('next')</script>", "");
    page.turns();
    assert_eq!(page.log(), "writer w after next");
}

#[test]
fn a_script_can_write_in_the_event_of_a_parsed_style_element() {
    let mut page = Shown::open("<body><style onload=\"document.write('<b id=b>b</b>')\">i{}</style><script>log.push(document.getElementById('b')?'written':'missing')</script><p id=p>x", "");
    page.turns();
    page.eval("log.push(document.getElementById('b').nextElementSibling.id)");
    assert_eq!(page.log(), "written p");
}

#[test]
fn a_style_element_of_a_drawing_hears_load() {
    let mut page = Shown::open("<body><svg><style id=drawing onload=\"log.push('drawing')\">i{}</style></svg>", "");
    page.turns();
    page.eval("document.getElementById('drawing').addEventListener('load',function(){log.push('listener')});document.getElementById('drawing').textContent='b{}'");
    page.turns();
    assert_eq!(page.log(), "drawing drawing listener");
}

#[test]
fn an_event_that_changes_its_element_again_leaves_turns_for_the_page() {
    let mut page = Shown::open("<p>x", "");
    page.eval("var count=0,style=add('i{}');style.onload=function(){count++;style.textContent='i{}'};setTimeout(function(){log.push(count<50)},0)");
    for _ in 0..40 { page.turn(); }
    assert_eq!(page.log(), "true");
    page.eval("style.onload=null");
    page.turns();
}

#[test]
fn the_queue_gives_its_storage_back_and_ends_with_the_page() {
    let mut page = Shown::open("<p>x", "");
    page.eval("var style=add('i{}')");
    page.turns();
    page.eval("for(var i=0;i<200;i++)style.textContent='i{}'");
    assert_eq!(page.page.state.style_events.tasks.len(), 200);
    let held = page.page.state.style_events.tasks.capacity() * std::mem::size_of::<Task>();
    let before = page.page.state.retained;
    page.page.clear_style_events();
    assert!(page.page.state.style_events.deadline().is_none());
    assert_eq!(page.page.state.retained, before - held);
    // An emptied queue does the same.
    page.log();
    let before = page.page.state.retained;
    page.page.state.queue_style_event(1, "load");
    assert!(page.page.state.retained > before);
    let Shown { doc, forms, page: owner } = &mut page;
    owner.poll_style_event(doc, forms);
    assert_eq!(page.page.state.style_events.tasks.capacity(), 0);
}

#[test]
fn changes_past_the_storage_of_the_page_are_reported() {
    let mut page = Shown::open("<p>x", "");
    page.eval("var style=add('i{}')");
    page.turns();
    page.page.state.retained_limit = page.page.state.retained;
    page.page.state.queue_style_event(1, "load");
    assert!(page.page.state.style_events.tasks.is_empty() && page.page.report().contains("exceed the retained storage"), "{}", page.page.report());
}

#[test]
fn the_answer_for_its_imports_brings_the_event_of_an_element() {
    let mut page = Shown::open("<p>x", "");
    page.eval("var style=add(\"@import 'a.css';\");style.onerror=function(){log.push('error')}");
    page.turns();
    assert_eq!(page.log(), "", "the imports are on their way");
    let request = page.page.take_dynamic_stylesheets().pop_front().unwrap();
    // New text drops the request, and its answer comes too late.
    page.eval("style.textContent=\"@import 'b.css';\"");
    let next = page.page.take_dynamic_stylesheets().pop_front().unwrap();
    let mut answer = |request: &DynamicStylesheet, result| {
        let Shown { doc, forms, page: owner } = &mut page;
        owner.complete_dynamic_stylesheet(doc, forms, &mut HashMap::new(), request, result);
        page.turns();
        page.log()
    };
    assert_eq!(answer(&request, Ok("p{}".into())), "");
    assert_eq!(answer(&next, Ok("p{}".into())), "new loadfalsefalsetrue");
    page.eval("style.textContent=\"@import 'c.css';\"");
    let last = page.page.take_dynamic_stylesheets().pop_front().unwrap();
    let Shown { doc, forms, page: owner } = &mut page;
    owner.complete_dynamic_stylesheet(doc, forms, &mut HashMap::new(), &last, Err("The imports are too large.".into()));
    page.turns();
    assert_eq!(page.log(), "error");
}

#[test]
fn a_refused_request_for_imports_is_an_error_of_the_element() {
    // A page from a file asks for no sheets of the network.
    let mut page = Shown::open_at("", "<p>x", "");
    page.eval("var style=add(\"@import 'a.css';\");style.onerror=function(event){log.push(event.type+event.bubbles)}");
    let request = page.page.take_dynamic_stylesheets().pop_front().unwrap();
    let Shown { doc, forms, page: owner } = &mut page;
    owner.complete_dynamic_stylesheet(doc, forms, &mut HashMap::new(), &request, Err(request.error.clone().unwrap()));
    page.turns();
    assert_eq!(page.log(), "errorfalse");
    // There is no room for the next one.
    let room = std::mem::replace(&mut page.page.state.limits.host.retained_bytes, 64);
    page.eval("style.textContent=\"@import 'b.css';\"");
    page.page.state.limits.host.retained_bytes = room;
    assert!(page.page.take_dynamic_stylesheets().is_empty());
    page.turns();
    assert_eq!(page.log(), "errorfalse");
}
