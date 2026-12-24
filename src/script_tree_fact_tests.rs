//! Baselines of the document tree: whether the kept facts about nodes match
//! the child lists after each kind of change, and the cost of building a tree.
//! The node store keeps the parent and position of a node, and the script
//! state keeps the order and the list of detached nodes.
use super::*;

struct Realm { doc: Document, forms: Forms, page: Page }

impl Realm {
    fn new(limits: crate::javascript::limits::Limits) -> Self {
        let mut doc = crate::html::parse("<!DOCTYPE html><html><head><title>t</title></head><body><div id=a><p id=b>one<b>two</b></p><p id=c>three</p></div>\
            <ul id=l><li>1<li>2<li>3</ul><template id=t><i>x</i><i>y</i></template><p id=z>end</p></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(limits);
        page.set_location(&crate::navigation::address("https://example.test/page", &crate::navigation::Location::home()).unwrap());
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let mut realm = Self { doc, forms, page };
        assert!(realm.run("function id(name){return document.getElementById(name)} function make(name,text){var e=document.createElement(name);if(text)e.textContent=text;return e}"));
        realm
    }

    fn run(&mut self, source: &str) -> bool { self.page.clear_console(); self.page.console_eval(&mut self.doc, &mut self.forms, source).errors == 0 }

    fn last_log(&self) -> String { self.page.state.logs.last().cloned().unwrap_or_default() }
}

/// What the child lists alone say about every node.
struct Derived { parents: Vec<Option<usize>>, slots: Vec<usize>, connected: Vec<bool>, order: Vec<usize>, faults: Vec<String> }

fn derive(doc: &Document) -> Derived {
    let count = doc.nodes.len();
    let mut derived = Derived { parents: vec![None; count], slots: vec![usize::MAX; count], connected: vec![false; count], order: Vec::new(), faults: Vec::new() };
    for (parent, node) in doc.nodes.iter().enumerate() {
        for (slot, &child) in node.children.iter().enumerate() {
            if child >= count { derived.faults.push(format!("{parent} lists the missing node {child}")); continue; }
            if let Some(other) = derived.parents[child].replace(parent) { derived.faults.push(format!("{child} is a child of {other} and {parent}")); }
            derived.slots[child] = slot;
        }
    }
    let mut stack = vec![(0, false)];
    while let Some((node, inert)) = stack.pop() {
        if std::mem::replace(&mut derived.connected[node], true) { derived.faults.push(format!("{node} is reached twice")); continue; }
        let inert_children = doc.inert_children(node);
        if !inert && (!inert_children || dom_tree::exposes_query_host(tag(doc, node), doc.nodes[node].namespace)) { derived.order.push(node); }
        stack.extend(doc.nodes[node].children.iter().rev().filter(|&&child| child < count).map(|&child| (child, inert || inert_children)));
    }
    derived
}

/// Every kept fact that differs from the child lists. The order counts
/// only while the tree is not marked for a rebuild.
fn differences(doc: &Document, state: &State) -> Vec<String> {
    let derived = derive(doc);
    let mut found = derived.faults.clone();
    let name = |node: usize| match &doc.nodes[node].kind { NodeKind::Element { tag, .. } => format!("{tag} {node}"), NodeKind::Text(_) => format!("text {node}"), _ => format!("node {node}") };
    for node in 0..doc.nodes.len() {
        let parent = doc.nodes.parent(node);
        if parent != derived.parents[node] { found.push(format!("{}: parent {parent:?}, listed by {:?}", name(node), derived.parents[node])); }
        let connected = doc.nodes.connected(node);
        if connected != derived.connected[node] { found.push(format!("{}: connected {connected}", name(node))); }
        // A node of another document is neither in this tree nor detached here.
        let elsewhere = state.inert_documents.owns(node);
        if !elsewhere && state.detached_nodes.contains(&node) == derived.connected[node] { found.push(format!("{}: {}", name(node), if derived.connected[node] { "listed as detached" } else { "not listed as detached" })); }
        if derived.parents[node].is_some() && doc.nodes.position(node) != Some(derived.slots[node]) {
            found.push(format!("{}: position {:?}, listed at {}", name(node), doc.nodes.position(node), derived.slots[node]));
        }
    }
    if !state.dirty && state.tree.order != derived.order { found.push(format!("order {:?}, listed as {:?}", state.tree.order, derived.order)); }
    found
}

/// One example of each kind of change.
const CHANGES: &[(&str, &str)] = &[
    ("appendChild new", "id('a').appendChild(make('i'))"),
    ("appendChild subtree", "var s=make('section');s.appendChild(make('i','x'));id('a').appendChild(s)"),
    ("appendChild move", "id('a').appendChild(id('b'))"),
    ("insertBefore", "id('a').insertBefore(make('i','x'),id('c'))"),
    ("insertBefore move", "id('l').insertBefore(id('l').lastChild,id('l').firstChild)"),
    ("removeChild", "id('a').removeChild(id('b'))"),
    ("removeChild then insert", "var n=id('a').removeChild(id('b'));id('z').appendChild(n)"),
    ("replaceChild", "id('a').replaceChild(make('i','x'),id('b'))"),
    ("replaceChild move", "id('a').replaceChild(id('z'),id('b'))"),
    ("append", "id('a').append(make('i'),'text',id('z'))"),
    ("prepend", "id('a').prepend(make('i','x'),'text')"),
    ("replaceChildren", "id('a').replaceChildren('text',make('i'))"),
    ("before", "id('c').before(make('i'),'text')"),
    ("after", "id('b').after(make('i'),id('z'))"),
    ("replaceWith", "id('b').replaceWith('text',make('i'))"),
    ("remove", "id('b').remove()"),
    ("textContent", "id('b').textContent='new'"),
    ("textContent empty", "id('a').textContent=''"),
    ("innerText", "id('b').innerText='new'"),
    ("innerHTML", "id('b').innerHTML='<i>x<u>y</u></i>z'"),
    ("outerHTML", "id('b').outerHTML='<p id=n>x</p>'"),
    ("insertAdjacentHTML", "id('b').insertAdjacentHTML('afterend','<p>x</p>')"),
    ("insertAdjacentElement", "id('b').insertAdjacentElement('beforebegin',make('p','x'))"),
    ("insertAdjacentText", "id('b').insertAdjacentText('beforeend','x')"),
    ("cloneNode", "var n=id('a').cloneNode(true)"),
    ("cloneNode insert", "document.body.appendChild(id('a').cloneNode(true))"),
    ("importNode", "id('a').appendChild(document.importNode(id('t').content,true))"),
    ("adoptNode", "var n=document.adoptNode(id('b'))"),
    ("adopt from another document", "var o=document.implementation.createHTMLDocument('');var n=o.createElement('p');n.textContent='x';o.body.appendChild(n);id('a').appendChild(n)"),
    ("move to another document", "var o=document.implementation.createHTMLDocument('');o.body.appendChild(o.adoptNode(id('b')))"),
    ("normalize", "id('b').firstChild.after('x');id('b').normalize()"),
    ("splitText", "id('b').firstChild.splitText(1)"),
    ("fragment", "var f=document.createDocumentFragment();f.append(make('i'),'x');id('a').appendChild(f)"),
    ("fragment move", "var f=document.createDocumentFragment();f.append(id('b'),id('z'));id('a').appendChild(f)"),
    ("template content", "id('a').appendChild(id('t').content.cloneNode(true))"),
    ("template content move", "id('a').appendChild(id('t').content)"),
    ("detached subtree", "var d=make('div');d.append(make('i'),make('b'));d.firstChild.remove();d.appendChild(id('b'))"),
    ("range deleteContents", "var r=document.createRange();r.setStart(id('b').firstChild,1);r.setEnd(id('c').firstChild,2);r.deleteContents()"),
    ("range extractContents", "var r=document.createRange();r.setStart(id('b').firstChild,1);r.setEnd(id('c').firstChild,2);var f=r.extractContents()"),
    ("range insertNode", "var r=document.createRange();r.setStart(id('b').firstChild,1);r.insertNode(make('i'))"),
    ("range surroundContents", "var r=document.createRange();r.selectNodeContents(id('c'));r.surroundContents(make('i'))"),
    ("title", "document.title='new'"),
    ("select options", "var s=make('select');id('a').appendChild(s);s.appendChild(make('option','x'));s.appendChild(make('option','y'));s.firstChild.remove()"),
    ("table rows", "var t=make('table');id('a').appendChild(t);t.insertRow().insertCell()"),
    ("moveBefore", "id('l').moveBefore(id('b'),id('l').firstChild)"),
    ("document root child", "document.documentElement.after(document.createComment('x'))"),
    ("head element", "document.head.appendChild(make('style','p{color:red}'))"),
];

#[test]
fn tree_facts_are_right_after_each_kind_of_change() {
    let parsed = Realm::new(crate::javascript::limits::BROWSER);
    assert_eq!(differences(&parsed.doc, &parsed.page.state), Vec::<String>::new(), "a parsed document");
    let (mut unsupported, mut reported) = (Vec::new(), Vec::new());
    for &(name, source) in CHANGES {
        // Once on an up-to-date tree and once on a tree that waits for its rebuild.
        for stale in [false, true] {
            let mut realm = Realm::new(crate::javascript::limits::BROWSER);
            realm.page.state.rebuild_dom_tree(&realm.doc).unwrap();
            realm.page.state.dirty = stale;
            let name = format!("{name}{}", if stale { " on a stale tree" } else { "" });
            if !realm.run(source) { unsupported.push(format!("{name}: {}", realm.last_log().lines().next().unwrap_or_default())); continue; }
            let marked = if realm.page.state.dirty { "waits for a rebuild" } else { "claims to be current" };
            let found = differences(&realm.doc, &realm.page.state);
            if !found.is_empty() { reported.push(format!("{name}, {marked}: {}", found.join("; "))); }
            realm.page.state.dirty = true;
            realm.page.state.rebuild_dom_tree(&realm.doc).unwrap();
            let found = differences(&realm.doc, &realm.page.state);
            if !found.is_empty() { reported.push(format!("{name}, after a rebuild: {}", found.join("; "))); }
        }
    }
    println!("changes {}, unsupported runs {}, with differences {}", CHANGES.len(), unsupported.len(), reported.len());
    unsupported.iter().for_each(|line| println!("UNSUPPORTED {line}"));
    assert_eq!(reported, Vec::<String>::new());
}

/// Seconds to build trees of three shapes and sizes, and the count at which a
/// page that creates and drops nodes meets its limit.
#[cfg(chezcat_probes)]
#[test]
fn tree_time_of_script_construction() {
    let shapes = [
        ("children of one parent", "p.appendChild(document.createElement('i'))"),
        ("items with a child", "var e=document.createElement('p');e.appendChild(document.createElement('i'));p.appendChild(e)"),
        ("insertion at the front", "p.insertBefore(document.createElement('i'),p.firstChild)"),
    ];
    for (name, step) in shapes {
        for count in [5_000, 10_000, 20_000] {
            let mut limits = crate::javascript::limits::BROWSER;
            limits.host.extra_nodes = 65_536;
            let mut realm = Realm::new(limits);
            assert!(realm.run("var p=document.createElement('div');document.body.appendChild(p);"));
            let start = Instant::now();
            // Several jobs, so that no limit on the work of one job is met.
            for _ in 0..count / 500 {
                if !realm.run(&format!("for(var i=0;i<500;i++){{{step}}} p.firstChild.nextSibling;")) { println!("PROBE {name}, {count}: stopped, {}", realm.last_log()); break; }
            }
            println!("PROBE {name}, {count}: {:?}, nodes {}", start.elapsed(), realm.doc.nodes.len());
        }
    }
    let mut realm = Realm::new(crate::javascript::limits::BROWSER);
    assert!(realm.run("var made=0,p=document.body;"));
    let start = Instant::now();
    while realm.run("for(var i=0;i<100;i++){var e=document.createElement('i');p.appendChild(e);p.removeChild(e);made++}") && realm.doc.nodes.len() < 200_000 {}
    println!("PROBE create and remove: {:?}, nodes {}, {}", start.elapsed(), realm.doc.nodes.len(), realm.last_log());
}
