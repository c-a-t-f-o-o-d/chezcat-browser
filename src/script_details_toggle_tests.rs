use super::*;

fn fixture(markup: &str, source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let location = crate::navigation::address(
        "https://disclosure.test/toggles", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    let script = crate::loader::Script { node: 0, label: "Native details toggle".into(), source: source.into() };
    let outcome = page.start(&mut doc, &mut forms, &[script]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    page.begin_job();
    page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }).unwrap();
}

#[test]
fn details_toggle_coalesces_at_the_queue_tail_and_allows_a_later_reentrant_task() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><details id=a></details><details id=b></details>",
        r#"
        var a=document.getElementById('a'), b=document.getElementById('b'), kept=[];
        function capture(event) {
            if (!(event instanceof ToggleEvent) || !event.isTrusted || event.source!==null ||
                event.bubbles || event.cancelable || event.composed || event.target!==this ||
                event.currentTarget!==this) throw 'genuine native toggle';
            kept.push(event);
            document.title+=':'+this.id+':'+event.oldState+'>'+event.newState;
            if (this===a && kept.length===2) {
                this.open=true;
                Promise.resolve().then(function(){document.title+=':reentry microtask';});
            }
        }
        a.addEventListener('toggle',capture);
        b.ontoggle=capture;
        if (b.ontoggle!==capture) throw 'toggle handler property';
        document.addEventListener('toggle',function(){throw 'toggle must not bubble';});
        a.open=true;
        b.open=true;
        a.open=false;
        b.setAttribute('open','legacy');
        Promise.resolve().then(function(){document.title+=':microtask';});
        "#,
    );
    assert_eq!(doc.title, "ready:microtask");
    let prefixes = [
        "ready:microtask:b:closed>open",
        "ready:microtask:b:closed>open:a:closed>closed:reentry microtask",
        "ready:microtask:b:closed>open:a:closed>closed:reentry microtask:a:closed>open",
    ];
    for title in prefixes {
        let outcome = page.poll_timer(&mut doc, &mut forms).expect("queued toggle");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, title);
    }
    assert!(page.state.details_toggles.deadline().is_none());
    run(&mut doc, &mut forms, &mut page, r#"
        if (kept.length!==3 || kept[1]===kept[2] || kept[0].currentTarget!==null ||
            kept[0].target!==b || kept[0].oldState!=='closed' || kept[0].newState!=='open' ||
            b.getAttribute('open')!=='legacy' || !a.open) throw 'retained distinct event data';
    "#);
}

#[test]
fn details_toggle_event_constructor_keeps_dom_strings_and_brands() {
    let (mut doc, mut forms, mut page) = fixture("<!doctype html><details id=d></details>", "");
    run(&mut doc, &mut forms, &mut page, r#"
        var d=document.getElementById('d'), reads=[];
        var e=new ToggleEvent('x',{
            get oldState(){reads.push('old');return '\ud800';},
            get newState(){reads.push('new');return 'open';},
            get source(){reads.push('source');return d;}
        });
        if (reads.join()!=='new,old,source' || !(e instanceof ToggleEvent) ||
            !(e instanceof Event) || e.isTrusted || e.type!=='x' || e.oldState!=='\ud800' ||
            e.newState!=='open' || e.source!==d) throw 'ToggleEvent constructor';
        var base=new ToggleEvent('toggle');
        if (base.oldState!=='' || base.newState!=='' || base.source!==null) throw 'ToggleEvent defaults';
        var getter=Object.getOwnPropertyDescriptor(ToggleEvent.prototype,'oldState').get;
        var typed=false;
        try { getter.call(new Event('x')); } catch (error) { typed=error instanceof TypeError; }
        if(!typed) throw 'ToggleEvent brand';
        typed=false;
        try { new ToggleEvent('x',{source:document.createTextNode('not element')}); }
        catch (error) { typed=error instanceof TypeError; }
        if(!typed) throw 'ToggleEvent source brand';
    "#);
}

#[test]
fn details_toggle_retained_refusal_is_atomic_then_retirement_discards_pending_event() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><details id=d open=legacy></details>",
        "document.getElementById('d').addEventListener('toggle',function(){document.title='toggle';});",
    );
    let node = (0..doc.nodes.len()).find(|&node| doc.is_details(node)).unwrap();
    let retained = page.state.retained;
    let limit = page.state.retained_limit;
    let generation = page.dom_commit_generation();
    page.begin_job();
    page.state.retained_limit = retained;
    let error = (Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state })
        .attribute(node, "open", None).unwrap_err();
    assert!(error.contains("Details toggle queue"), "{error}");
    assert_eq!(doc.attr(node, "open"), Some("legacy"));
    assert_eq!(page.dom_commit_generation(), generation);
    assert_eq!(page.state.retained, retained);
    assert!(page.state.details_toggles.deadline().is_none());

    page.state.retained_limit = limit;
    run(&mut doc, &mut forms, &mut page, "document.getElementById('d').open=false;");
    assert!(doc.is_closed_details(node));
    assert!(page.state.details_toggles.deadline().is_some());
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.state.details_toggles.deadline().is_none());
    assert!(page.poll_details_toggle(&mut doc, &mut forms).is_none());
    assert_eq!(doc.title, "ready");
}
