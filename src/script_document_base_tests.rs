//! The address of the page after scripts add, change, move and remove `base`.
use super::*;

fn page(head: &str, body: &str) -> (Document, Forms, Page) {
    let markup = format!("<!doctype html><html><head>{head}</head><body><div id=box></div><a id=link href=x.html>x</a>{body}</body></html>");
    let mut doc = crate::html::parse_loaded_document_with_scripting(&markup, true, &|| Ok(())).unwrap();
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let own = crate::navigation::address("https://site.test/dir/page.html", &crate::navigation::Location::home()).unwrap();
    page.set_location(&own);
    let named = doc.first_base().map(|node| crate::navigation::resolve(doc.attr(node, "href").unwrap(), &own).unwrap());
    page.set_resource_base(named.as_ref().unwrap_or(&own));
    page.set_history_context(crate::session_history::Data::Null, named.is_none(), 1);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    assert!(!page.take_base_change());
    (doc, forms, page)
}

/// Runs script and gives the address of the relative link afterwards.
fn link(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) -> String {
    page.begin_job();
    let source = format!("{source};if(document.baseURI!==document.body.baseURI)throw 'one base';document.getElementById('link').href");
    match page.runtime.execute(&source, &mut Bridge { doc, forms, state: &mut page.state }) {
        Ok(Value::String(text)) => text.to_string(),
        other => panic!("{source}: {other:?}\n{}", page.report()),
    }
}

/// What the window is told: a change, the address and whether it is the page's.
fn told(page: &mut Page) -> (bool, String, bool) {
    let (base, own) = page.document_base().unwrap();
    (page.take_base_change(), base.display(), own)
}

#[test]
fn the_next_base_or_the_page_takes_over_when_a_base_leaves() {
    for way in ["base.remove()", "base.parentNode.removeChild(base)", "base.parentNode.textContent=''", "base.parentNode.innerHTML=''", "base.parentNode.replaceChildren()",
        "base.replaceWith('x')", "base.parentNode.replaceChild(document.createElement('i'),base)", "document.createElement('p').appendChild(base)", "new DocumentFragment().append(base)"] {
        let (mut doc, mut forms, mut page) = page("<base id=one href=/one/>", "<base target=_top><template><base href=/apart/></template><p><base id=two href=two/></p><base href=/three/>");
        assert_eq!(link(&mut doc, &mut forms, &mut page, "var base=document.getElementById('one')"), "https://site.test/one/x.html");
        assert_eq!(link(&mut doc, &mut forms, &mut page, way), "https://site.test/dir/two/x.html", "{way}");
        assert_eq!(told(&mut page), (true, "https://site.test/dir/two/".into(), false), "{way}");
        assert_eq!(link(&mut doc, &mut forms, &mut page, "document.body.lastChild.remove()"), "https://site.test/dir/two/x.html", "{way}");
        assert!(!page.take_base_change(), "{way}");
        assert_eq!(link(&mut doc, &mut forms, &mut page, "document.getElementById('two').parentNode.remove()"), "https://site.test/dir/x.html", "{way}");
        assert_eq!(told(&mut page), (true, "https://site.test/dir/page.html".into(), true), "{way}");
    }
}

#[test]
fn a_created_base_counts_from_its_place_in_the_document() {
    let (mut doc, mut forms, mut page) = page("<title>t</title>", "");
    let mut at = |source: &str| link(&mut doc, &mut forms, &mut page, source);
    assert_eq!(at("var late=document.createElement('base'),early=document.createElement('base');late.setAttribute('href','/late/');early.setAttribute('href','https://other.test/early/')"), "https://site.test/dir/x.html");
    assert_eq!(at("document.body.append(late)"), "https://site.test/late/x.html");
    assert_eq!(at("document.head.appendChild(early)"), "https://other.test/early/x.html");
    // Moving the first behind the second gives the second the lead.
    assert_eq!(at("document.body.appendChild(early)"), "https://site.test/late/x.html");
    assert_eq!(at("document.body.moveBefore(early,late)"), "https://other.test/early/x.html");
    assert_eq!(at("late.remove();early.replaceWith(late)"), "https://site.test/late/x.html");
    assert_eq!(at("var part=new DocumentFragment();part.append(early,'text');document.head.append(part)"), "https://other.test/early/x.html");
    assert_eq!(at("early.remove();late.remove()"), "https://site.test/dir/x.html");
}

#[test]
fn a_changed_address_counts_at_once() {
    let (mut doc, mut forms, mut page) = page("<base id=one><base id=two href=/two/>", "");
    let mut at = |source: &str| link(&mut doc, &mut forms, &mut page, source);
    assert_eq!(at("var one=document.getElementById('one'),two=document.getElementById('two')"), "https://site.test/two/x.html");
    assert_eq!(at("one.setAttribute('href','one/')"), "https://site.test/dir/one/x.html");
    assert_eq!(at("two.setAttribute('href','/other/')"), "https://site.test/dir/one/x.html");
    assert_eq!(at("one.removeAttribute('href')"), "https://site.test/other/x.html");
    assert_eq!(at("two.getAttributeNode('href').value='/node/'"), "https://site.test/node/x.html");
    assert_eq!(at("two.setAttribute('target','_top')"), "https://site.test/node/x.html");
    assert_eq!(at("two.setAttribute('href','http://[')"), "https://site.test/dir/x.html");
    assert_eq!(at("two.toggleAttribute('href')"), "https://site.test/dir/x.html");
}

#[test]
fn a_base_keeps_the_address_that_it_had_when_it_took_the_lead() {
    let (mut doc, mut forms, mut page) = page("<base id=one href=one/><base id=two href=two/>", "");
    let moved = crate::navigation::address("https://site.test/moved/page.html", &crate::navigation::Location::home()).unwrap();
    page.commit_same_document_location(&mut doc, &mut forms, &moved, false);
    let mut at = |source: &str| link(&mut doc, &mut forms, &mut page, source);
    assert_eq!(at("''"), "https://site.test/dir/one/x.html");
    assert_eq!(at("document.head.append(document.createElement('base'),document.getElementById('two'))"), "https://site.test/dir/one/x.html");
    assert_eq!(at("document.getElementById('one').remove()"), "https://site.test/moved/two/x.html");
    assert_eq!(at("document.getElementById('two').remove()"), "https://site.test/moved/x.html");
    // Without a base element the address of the page counts, also a later one.
    let again = crate::navigation::address("https://site.test/again/page.html", &crate::navigation::Location::home()).unwrap();
    page.commit_same_document_location(&mut doc, &mut forms, &again, false);
    assert_eq!(link(&mut doc, &mut forms, &mut page, "''"), "https://site.test/again/x.html");
}

#[test]
fn a_policy_decides_about_the_base_of_a_script() {
    let (mut doc, mut forms, mut page) = page("", "");
    page.state.dynamic.policy.add_meta("base-uri https://good.test", 1);
    let mut at = |source: &str| link(&mut doc, &mut forms, &mut page, source);
    assert_eq!(at("var base=document.createElement('base');base.setAttribute('href','https://bad.test/');document.head.append(base)"), "https://site.test/dir/x.html");
    assert_eq!(at("base.setAttribute('href','https://good.test/a/')"), "https://good.test/a/x.html");
    assert_eq!(at("base.setAttribute('href','https://bad.test/a/')"), "https://site.test/dir/x.html");
    assert!(page.report().contains("BASE skipped"), "{}", page.report());
}

#[test]
fn a_reached_limit_keeps_the_base_and_the_tree() {
    for change in ["document.getElementById('one').remove();", "document.getElementById('one').setAttribute('href','/new/');"] {
        let (mut doc, mut forms, mut page) = page("<base id=one href=/one/>", "");
        page.begin_job();
        page.state.copy_work = 0;
        assert!(page.runtime.execute(change, &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).is_err(), "{change}");
        assert_eq!(link(&mut doc, &mut forms, &mut page, "if(document.head.firstChild.getAttribute('href')!=='/one/')throw 'changed'"), "https://site.test/one/x.html", "{change}");
        assert!(!page.take_base_change(), "{change}");
    }
}

#[test]
fn a_written_base_counts_when_it_is_the_first() {
    for (head, written, expected) in [
        ("", "<base href=/written/><base href=/second/>", "https://site.test/written/x.html"),
        ("<base href=/one/>", "<base href=/written/>", "https://site.test/one/x.html"),
        ("", "<base target=_top>", "https://site.test/dir/x.html"),
    ] {
        let markup = format!("<!doctype html><html><head>{head}<script>document.write('{written}')</script></head><body><a id=link href=x.html>x</a></body></html>");
        let mut doc = crate::html::parse_loaded_document_with_scripting(&markup, true, &|| Ok(())).unwrap();
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let own = crate::navigation::address("https://site.test/dir/page.html", &crate::navigation::Location::home()).unwrap();
        page.set_location(&own);
        page.set_resource_base(&doc.first_base().map_or_else(|| own.clone(), |node| crate::navigation::resolve(doc.attr(node, "href").unwrap(), &own).unwrap()));
        let node = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "script").unwrap();
        let NodeKind::Text(source) = &doc.nodes[doc.nodes[node].children[0]].kind else { panic!("inline source") };
        let script = Script { node, source: source.to_string().into(), label: "inline".into() };
        assert_eq!(page.start(&mut doc, &mut forms, &[script]).errors, 0, "{}", page.report());
        assert_eq!(link(&mut doc, &mut forms, &mut page, "''"), expected, "{written}");
    }
}
