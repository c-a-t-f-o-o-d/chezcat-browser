use crate::html::{parse_loaded_document_with_scripting, Document, NodeKind};

fn load(source: &str) -> Document { parse_loaded_document_with_scripting(source, true, &|| Ok(())).unwrap() }

/// The tree with the number of each node, its attributes and its text.
fn show(doc: &Document) -> String {
    fn node(doc: &Document, at: usize, out: &mut String) {
        match &doc.nodes[at].kind {
            NodeKind::Text(text) => { out.push_str(&format!("{at}'{}'", text.as_str())); return; }
            NodeKind::Element { tag, attrs, .. } => {
                out.push_str(&format!("{at}{tag}"));
                for attr in attrs { out.push_str(&format!("[{}={}]", attr.name.qualified.as_str(), attr.value.as_str())); }
            }
            other => { out.push_str(&format!("{at}{other:?}")); return; }
        }
        out.push('(');
        for (position, &child) in doc.nodes[at].children.iter().enumerate() {
            assert_eq!((doc.nodes.parent(child), doc.nodes.position(child)), (Some(at), Some(position)));
            node(doc, child, out);
        }
        out.push(')');
    }
    let mut out = String::new();
    node(doc, 0, &mut out);
    out
}

fn scripts(doc: &Document) -> Vec<usize> { (0..doc.nodes.len()).filter(|&node| doc.nodes.logs_script(node)).collect() }

/// The names and texts in tree order, without node numbers.
fn outline(doc: &Document) -> String { show(doc).chars().filter(|c| !c.is_ascii_digit()).collect() }

const SOURCES: &[&str] = &[
    "<!doctype html><title>t</title><script>a</script><p>one<script>b</script>two<b>x</b><script>c</script><i>last",
    // Moves of formatting elements across a script.
    "<p><b>1<i>2<script>a</script>3</b>4</i>5<a>6<div>7<script>b</script>8</a>9</div>",
    // Content that leaves a table, with text that grows on both sides.
    "<table><tr><td>1<script>a</script></table>x<table>y<tr>z<script>b</script>w<tr>v<td>u</table>t",
    // Attributes of repeated tags.
    "<body a=1><script>a</script><html lang=x a=2><body b=2 a=3 id=q><script>b</script><body c=3 b=4>",
    // Scripts in foreign content, a template and a select.
    "<svg><script>a</script><g><script href=x /><circle/></g></svg><template><script>b</script><p>in</template><select><script>c</script><option>o</select>",
    "<b><script>a</script><table><b><td><script>b</script></b></table>after</b>",
];

#[test]
fn every_script_sees_the_document_that_ends_with_it() {
    for source in SOURCES {
        let mut doc = load(source);
        let (whole, all) = (show(&doc), scripts(&doc));
        assert!(all.len() > 1, "{source}");
        doc.nodes.rewind_to_script(all[0]);
        let mut at = 0;
        for &script in &all {
            doc.nodes.replay_to_script(Some(script), &mut |_, _| {});
            // The parser gives the same tree for markup that ends there.
            at += ["</script>", "href=x />"].iter().filter_map(|end| source[at..].find(end)).min().unwrap() + 9;
            let before = load(&source[..at]);
            // The end of the input creates a body, the end of a script does not.
            let mut expected = outline(&before);
            if !outline(&doc).contains("body") { expected = expected.replace("body()", ""); }
            assert_eq!(outline(&doc), expected, "{source} at {at}");
        }
        assert!(doc.nodes.replay_to_script(None, &mut |_, _| {}), "{source}");
        assert_eq!(show(&doc), whole, "{source}");
        assert!(!doc.nodes.replay_to_script(None, &mut |_, _| panic!("nothing is left")));
    }
}

#[test]
fn only_a_script_that_can_run_starts_a_log() {
    for source in ["<p>1<p>2", "<script>a", "<textarea></script></textarea>"] { assert!(scripts(&load(source)).is_empty(), "{source}"); }
    let source = "<p>1<script>a</script><p>2";
    assert_eq!(scripts(&load(source)).len(), 1);
    assert!(scripts(&parse_loaded_document_with_scripting(source, false, &|| Ok(())).unwrap()).is_empty());
    // Without a log nothing is taken back.
    let mut doc = load("<p>1<p>2");
    let whole = show(&doc);
    doc.nodes.rewind_to_script(1);
    assert!(!doc.nodes.replay_to_script(Some(1), &mut |_, _| {}));
    assert_eq!(show(&doc), whole);
}

#[test]
fn later_nodes_find_their_place_after_a_script_changed_the_tree() {
    let source = "<div><b>1</b><script>a</script>2<i>3</i></div><p>4";
    let find = |doc: &Document, name: &str| doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == name)).unwrap();
    // The open element left the document; its content still goes into it.
    let mut doc = load(source);
    let (div, script) = (find(&doc, "div"), find(&doc, "script"));
    doc.nodes.rewind_to_script(script);
    assert!(doc.nodes[div].children.len() == 2 && doc.nodes.parent(find(&doc, "i")).is_none());
    doc.nodes.take_out(div);
    doc.nodes.replay_to_script(None, &mut |_, _| {});
    assert_eq!(doc.nodes[div].children.len(), 4);
    assert!(!doc.nodes.connected(find(&doc, "i")) && doc.nodes.connected(find(&doc, "p")));
    // Foster parenting puts text in front of the table. A script moved the table.
    let mut doc = load("<div></div><table><tr><td><script>a</script></td>x</table>");
    let (div, table, body) = (find(&doc, "div"), find(&doc, "table"), find(&doc, "body"));
    doc.nodes.rewind_to_script(find(&doc, "script"));
    doc.nodes.place_before(table, div, None);
    doc.nodes.replay_to_script(None, &mut |_, _| {});
    let last = *doc.nodes[body].children.last().unwrap();
    assert!(matches!(&doc.nodes[last].kind, NodeKind::Text(text) if text.as_str() == "x"));
}

#[test]
fn taking_back_long_text_is_not_quadratic() {
    // Each cell end adds to the one text in front of the table.
    let mut source = String::from("<script>a</script><table>");
    for _ in 0..20_000 { source.push_str("x<tr>"); }
    let mut doc = load(&source);
    let whole = show(&doc);
    let started = std::time::Instant::now();
    doc.nodes.rewind_to_script(scripts(&doc)[0]);
    doc.nodes.replay_to_script(None, &mut |_, _| {});
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(show(&doc), whole);
}

/// Run the scripts of this markup at their places. Each gives its result to
/// `log`, and the last word is the title of the window.
fn run(source: &str) -> (Vec<String>, String) {
    let mut doc = load(source);
    let sources: Vec<_> = (0..doc.nodes.len()).filter(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "script"))
        .map(|node| {
            let text = doc.nodes[node].children.iter().map(|&child| doc.nodes[child].kind.character_data().unwrap()).collect::<String>();
            crate::loader::Script { node, label: "inline".into(), source: text }
        }).collect();
    let mut forms = crate::forms::Forms::new(&doc);
    let mut page = crate::scripting::Page::new();
    page.start(&mut doc, &mut forms, &sources);
    let title = doc.title.clone();
    page.console_eval(&mut doc, &mut forms, "document.title = log.join('|');");
    assert_eq!(page.error_count(), 0, "{source}: {}", page.report());
    (doc.title.split('|').map(str::to_owned).collect(), title)
}

#[test]
fn scripts_find_what_the_parser_has_reached() {
    let (log, _) = run("<!doctype html><p id=a>1<script>var log = [];
        function look() { return ['a', 'b', 'c'].filter(function (id) { return document.getElementById(id); }).join('') + document.querySelectorAll('p').length + document.body.childNodes.length; }
        log.push(look()); document.addEventListener('DOMContentLoaded', function () { log.push('ready ' + look()); });
        </script><p id=b>2<script>log.push(look());</script><p id=c>3");
    assert_eq!(log, ["a11", "ab22", "ready abc33"]);
}

#[test]
fn a_script_before_the_title_reads_none_and_can_write_one() {
    let read = "<head><script>var log = []; log.push('[' + document.title + ']' + document.getElementsByTagName('title').length);</script><title>later</title><script>log.push(document.title);</script>";
    assert_eq!(run(read), (vec!["[]0".into(), "later".into()], "later".into()));
    let write = "<head><script>var log = []; document.title = ' own  title '; log.push(document.title + document.getElementsByTagName('title').length);</script><title>later</title><script>log.push(document.title + document.getElementsByTagName('title').length);</script>";
    assert_eq!(run(write), (vec!["own title1".into(), "own title2".into()], "own title".into()));
}

#[test]
fn event_handler_attributes_start_with_their_element() {
    // The window has no handler of the body before there is a body, which
    // then replaces the one of an earlier script.
    let (log, _) = run("<head><script>var log = []; log.push(typeof window.onload); window.onload = function () { log.push('old'); };</script></head>
        <body onload=\"log.push('new')\"><script>log.push(document.body.onload === window.onload);</script><button id=p onclick=\"log.push('click')\"></button><script>log.push(typeof document.getElementById('p').onclick);</script>");
    assert_eq!(log, ["object", "true", "function", "new"]);
    // A repeated tag only adds what is not there, also after a script.
    let (log, _) = run("<body onload=\"log.push('first')\"><script>var log = []; log.push(typeof window.onpageshow);</script>
        <body onload=\"log.push('second')\" onhashchange=\"1\"><script>log.push(typeof window.onhashchange);</script>");
    assert_eq!(log, ["object", "function", "first"]);
}

#[test]
fn a_script_can_change_the_elements_that_the_parser_works_in() {
    // Later elements come after one that a script added at the end.
    let (log, _) = run("<div id=d><script>var log = []; var d = document.getElementById('d'); d.appendChild(document.createElement('u'));</script><i>x</i></div>
        <script>log.push(d.childNodes.length + ':' + d.childNodes[1].tagName + ':' + d.lastChild.tagName + ':' + (d.childNodes[1].nextSibling === d.lastChild));</script>");
    assert_eq!(log, ["3:U:I:true"]);
    // An offset of a range counts what a script put in front.
    let (log, _) = run("<table id=t><tr><td><script>var log = []; var r = document.createRange(); r.setStart(document.body, 1); r.setEnd(document.body, 1);</script></td>x</tr></table><script>log.push(r.startOffset + ':' + document.body.firstChild.nodeType);</script>");
    assert_eq!(log, ["2:3"]);
}

#[test]
fn an_observer_hears_of_the_nodes_that_the_parser_adds() {
    let (log, _) = run("<head><script>var log = [], seen = [];
        new MutationObserver(function (records) { records.forEach(function (record) {
            record.addedNodes.forEach(function (node) { seen.push((record.target.id || record.target.nodeName) + '>' + (node.id || node.nodeName) + (record.previousSibling ? '+' : '')); });
        }); }).observe(document, { childList: true, subtree: true });</script></head>
        <body id=b><p id=p>x</p><template><i id=no></i></template><script id=s>log.push(seen.join()); seen = [];</script><u id=u></u>");
    // The script and its text come before its end tag.
    assert_eq!(log, ["HTML>#text+,HTML>b+,b>p,p>#text,b>TEMPLATE+,b>s+,s>#text"]);
    let (log, _) = run(&format!("<script>var log = [], parts = 0, nodes = 0; new MutationObserver(function (records) {{ parts++; nodes += records.length; }}).observe(document, {{ childList: true, subtree: true }});</script>{}<script>log.push(nodes > 9000, parts > 1);</script>", "<p>".repeat(9000)));
    assert_eq!(log, ["true", "true"]);
}

#[test]
fn an_empty_title_of_a_script_stays() {
    let source = "<head><script>var log = []; document.title = '';</script><title>later</title><script>log.push('[' + document.title + ']');</script>";
    assert_eq!(run(source), (vec!["[]".into()], String::new()));
}

#[test]
fn a_script_that_never_ends_does_not_cut_the_document_short() {
    let source = "<p>1<script>for (;;) {}</script><p onclick='1'>2<script>later</script><p>3";
    let mut doc = load(source);
    let whole = show(&doc);
    let all = scripts(&doc);
    let sources = all.iter().map(|&node| crate::loader::Script { node, label: "inline".into(), source: "for (;;) {}".into() }).collect::<Vec<_>>();
    let mut forms = crate::forms::Forms::new(&doc);
    let mut page = crate::scripting::Page::for_test();
    page.start(&mut doc, &mut forms, &sources);
    assert!(page.error_count() > 0);
    assert_eq!(show(&doc), whole);
}
