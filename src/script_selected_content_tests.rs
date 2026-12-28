//! The copies in `selectedcontent` elements after changes of the choice.
use super::*;

const LIST: &str = "<select id=s><button><selectedcontent id=c></selectedcontent></button><option id=a value=1><b>A</b><option id=b value=2><i class=x>B</i><script>1</script><option id=d value=3>D</select>";

fn page(body: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(&format!("<!doctype html><body><form id=f>{body}</form>"));
    doc.scripting_enabled = true;
    let (mut forms, mut page) = (Forms::new(&doc), Page::for_test());
    page.set_location(&crate::navigation::Location::home());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    run(&mut doc, &mut forms, &mut page, "for(const e of document.querySelectorAll('[id]'))globalThis[e.id]=e;var now=()=>c.innerHTML");
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) -> String {
    page.begin_job();
    match page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }) {
        Ok(Value::String(text)) => text.to_string(),
        Ok(other) => format!("{other:?}"),
        Err(error) => panic!("{source}\n{error}"),
    }
}

/// The value of the script, and what the copy holds after the microtasks.
fn text(body: &str, source: &str) -> (String, String) {
    let (mut doc, mut forms, mut page) = page(body);
    let value = run(&mut doc, &mut forms, &mut page, source);
    page.microtask_checkpoint(&mut doc, &mut forms);
    let after = run(&mut doc, &mut forms, &mut page, "now()");
    assert_eq!(page.state.errors, 0, "{source}\n{}", page.report());
    (value, after)
}

fn at_once(body: &str, source: &str, expected: &str) {
    assert_eq!(text(body, &format!("{source};now()")), (expected.into(), expected.into()), "{source}");
}

#[test]
fn the_copy_follows_the_setters_of_a_list_at_once() {
    assert_eq!(text(LIST, "now()").0, "<b>A</b>");
    for (source, expected) in [
        ("s.value='2'", "<i class=\"x\">B</i>"), ("s.selectedIndex=2", "D"), ("s.selectedIndex=-1", ""), ("s.value='none'", ""),
        ("d.selected=true", "D"), ("b.setAttribute('selected','')", "<i class=\"x\">B</i>"), ("b.defaultSelected=true", "<i class=\"x\">B</i>"),
        ("s.value='3';f.reset()", "<b>A</b>"), ("s.setAttribute('multiple','');d.selected=true;if(now()!=='<b>A</b>')throw now();s.removeAttribute('multiple')", "D"),
    ] { at_once(LIST, source, expected); }
}

#[test]
fn a_change_inside_of_the_option_alone_does_not_change_the_copy() {
    at_once(LIST, "a.textContent='new'", "<b>A</b>");
    // The same choice again copies again.
    at_once(LIST, "a.textContent='new';s.value='1'", "new");
    at_once(LIST, "c.textContent='own'", "own");
    at_once(LIST, "s.setAttribute('multiple','');b.selected=true", "<b>A</b>");
}

#[test]
fn options_that_come_in_are_shown_at_once_and_those_that_go_in_a_microtask() {
    at_once(LIST, "var o=document.createElement('option');o.textContent='N';o.setAttribute('selected','');s.append(o)", "N");
    at_once(LIST, "s.append(document.createElement('option'))", "<b>A</b>");
    at_once(LIST, "s.innerHTML='<button><selectedcontent id=n></selectedcontent></button><option>Q<option selected><u>H</u>';c=document.getElementById('n')", "<u>H</u>");
    assert_eq!(text(LIST, "a.remove();now()"), ("<b>A</b>".into(), "<i class=\"x\">B</i>".into()));
    assert_eq!(text(LIST, "d.remove();now()"), ("<b>A</b>".into(), "<b>A</b>".into()));
    assert_eq!(text(LIST, "a.remove();b.remove();d.remove();now()"), ("<b>A</b>".into(), "".into()));
    // A later setter does the work of the microtask.
    at_once(LIST, "a.remove();s.value='3'", "D");
}

#[test]
fn a_new_selectedcontent_element_gets_its_copy_when_it_is_connected() {
    at_once(LIST, "var n=document.createElement('selectedcontent');s.firstChild.append(n);c=n", "<b>A</b>");
    at_once(LIST, "var r=document.createRange();r.selectNode(s);var g=r.createContextualFragment('<selectedcontent id=n>old</selectedcontent>');s.firstChild.append(g);c=document.getElementById('n')", "<b>A</b>");
    at_once(LIST, "b.lastChild.remove();s.remove();c.textContent='old';f.append(s)", "<b>A</b>");
    // One in an option or in another copy shows nothing of its own.
    at_once(LIST, "var n=document.createElement('selectedcontent');d.append(n);c=n;s.value='2'", "");
}

#[test]
fn a_whole_list_in_new_markup_shows_its_choice() {
    at_once("<div id=v></div><p id=c></p>", "v.innerHTML='<select><button><selectedcontent id=n>old</selectedcontent></button><option>Q<option selected><u>H</u></select>';c=document.getElementById('n')", "<u>H</u>");
}

#[test]
fn observers_and_events_get_the_copy() {
    assert_eq!(text(LIST, "var w=new MutationObserver(()=>{});w.observe(c,{childList:true});var old=c.firstChild;s.value='3';var r=w.takeRecords();[r.length,r[0].target===c,r[0].removedNodes[0]===old,r[0].addedNodes.length,r[0].addedNodes[0]===c.firstChild].join()").0, "1,true,true,1,true");
    let (mut doc, mut forms, mut page) = page(LIST);
    run(&mut doc, &mut forms, &mut page, "var seen='';s.addEventListener('input',()=>{seen+=now()})");
    let list = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "select").unwrap();
    assert!(forms.select_option(list, 2).unwrap());
    page.begin_job();
    page.dispatch(&mut doc, &mut forms, list, "input", false);
    assert_eq!(run(&mut doc, &mut forms, &mut page, "seen"), "D");
}

#[test]
fn the_copy_leaves_out_scripts_and_frames() {
    at_once(LIST, "ran=0;var p=document.createElement('p'),q=document.createElement('script');q.textContent='ran++';p.append(q,'x');b.replaceChildren(p);ran=0;s.value='2';if(ran||c.querySelector('script'))throw 'script'", "<p>x</p>");
    assert_eq!(text(LIST, "Object.prototype.toString.call(c)+(c instanceof HTMLSelectedContentElement)").0, "[object HTMLSelectedContentElement]true");
}

#[test]
fn written_lists_and_options_are_copied() {
    for (markup, expected) in [
        ("<script>document.write('<select><button><selectedcontent id=c></selectedcontent></button><option>A<option selected><b>B</b></select>');got=c()</script>", "<b>B</b>"),
        ("<select><button><selectedcontent id=c></selectedcontent></button><option>A</option><script>document.write('<option selected><i>W</i></option>');got=c()</script></select>", "<i>W</i>"),
    ] {
        let markup = format!("<!doctype html><body><script>var got,c=()=>document.getElementById('c').innerHTML</script>{markup}");
        let mut doc = crate::html::parse_loaded_document_with_scripting(&markup, true, &|| Ok(())).unwrap();
        let sources: Vec<_> = (0..doc.nodes.len()).filter(|&node| doc.nodes.logs_script(node)).map(|node| {
            let source = doc.nodes[node].children.iter().map(|&child| match &doc.nodes[child].kind { NodeKind::Text(text) => text.as_str(), _ => "" }).collect();
            Script { node, source, label: "inline".into() }
        }).collect();
        let (mut forms, mut page) = (Forms::new(&doc), Page::new());
        page.set_location(&crate::navigation::address("https://write.test/", &crate::navigation::Location::home()).unwrap());
        assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{markup}\n{}", page.report());
        assert_eq!(run(&mut doc, &mut forms, &mut page, "got+'|'+c()"), format!("{expected}|{expected}"), "{markup}");
    }
}
