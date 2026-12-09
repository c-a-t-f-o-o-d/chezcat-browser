use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><details id=disclosure open=legacy></details>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let location = crate::navigation::address("https://disclosure.test/", &crate::navigation::Location::home()).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) -> Result<Value, String> {
    page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state })
}

#[test]
fn details_open_reflects_the_actual_boolean_attribute_and_exact_receiver() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
        var x = document.getElementById('disclosure');
        var p = HTMLDetailsElement.prototype;
        var a = Object.getOwnPropertyDescriptor(p,'open');
        if (!(x instanceof HTMLDetailsElement) || Object.hasOwn(x,'open') ||
            !a.enumerable || !a.configurable || x.open !== true ||
            x.getAttribute('open') !== 'legacy') throw 'canonical open';
        var watch = new MutationObserver(function(){});
        watch.observe(x,{attributes:true,attributeOldValue:true});
        x.open = false;
        if (x.open || x.hasAttribute('open')) throw 'false removes attribute';
        x.open = 'false';
        if (!x.open || x.getAttribute('open') !== '') throw 'truthy means present';
        var records = watch.takeRecords();
        if (records.length !== 2 || records[0].oldValue !== 'legacy' ||
            records[1].attributeName !== 'open') throw 'actual attribute mutation';
        for (var bad of [{}, Object.create(p), document.body,
                         document.createElementNS('urn:foreign','details')]) {
            var typed = false;
            try { a.set.call(bad, true); } catch (error) { typed = error instanceof TypeError; }
            if (!typed) throw 'concrete brand';
        }
        var inert = new Document().createElementNS('http://www.w3.org/1999/xhtml','details');
        inert.setAttributeNS('urn:foreign','open','x');
        inert.setAttributeNS(null,'OPEN','x');
        if (inert.open) throw 'exact inert attribute';
        inert.open = true;
        inert.removeAttributeNS('urn:foreign','open');
        inert.removeAttributeNS(null,'OPEN');
        var clone = inert.cloneNode(false);
        clone.open = false;
        if (!inert.open || clone.open || clone.hasAttribute('open')) throw 'independent clone';
    "#).unwrap();
}

#[test]
fn details_open_budget_refusal_preserves_attribute_and_recovers() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "var x=document.getElementById('disclosure');").unwrap();
    page.begin_job();
    page.state.copy_work = 0;
    assert!(run(&mut doc, &mut forms, &mut page, "x.open=false;").is_err());
    let details = (0..doc.nodes.len()).find(|&node| doc.is_details(node)).unwrap();
    assert_eq!(doc.attr(details, "open"), Some("legacy"));
    page.begin_job();
    run(&mut doc, &mut forms, &mut page, "x.open=false;").unwrap();
    assert_eq!(doc.attr(details, "open"), None);
}
