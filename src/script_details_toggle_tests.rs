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
fn details_toggle_parser_initial_batch_coalesces_with_startup_scripts() {
    let (mut doc, mut forms, mut page) = fixture(
        r#"<!doctype html><title>ready</title><details id=a open></details>
            <template><details id=quiet open></details></template>
            <details id=b open ontoggle="document.title+=':inline';"></details>"#,
        r#"
        document.addEventListener('toggle',function (event) {
            if (!(event instanceof ToggleEvent) || !event.isTrusted) throw 'initial native event';
            document.title+=':'+event.target.id+':'+event.oldState+'>'+event.newState;
        },true);
        document.getElementById('a').open=false;
        Promise.resolve().then(function(){document.title+=':startup';});
        "#,
    );
    assert_eq!(doc.title, "ready:startup");
    for expected in [
        "ready:startup:b:closed>open:inline",
        "ready:startup:b:closed>open:inline:a:closed>closed",
    ] {
        let event = page.poll_timer(&mut doc, &mut forms).expect("initial disclosure task");
        assert_eq!(event.errors, 0, "{}", page.report());
        assert_eq!(doc.title, expected);
    }
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}

#[test]
fn details_toggle_parser_initial_groups_report_the_coalesced_closed_state() {
    let mut doc = crate::html::parse_loaded_document_with_scripting(
        "<!doctype html><title>ready</title><details id=a name=g open></details><details id=b name=g open></details>",
        true, &|| Ok(()),
    ).unwrap();
    assert_eq!(doc.initial_details_closed.len(), 1);
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let source = crate::loader::Script { node: 0, label: "Named parser disclosure".into(), source: r#"
        var a=document.getElementById('a'), b=document.getElementById('b');
        if (!a.open || b.open || b.hasAttribute('open') || a.name!=='g' || b.name!=='g')
            throw 'initial group state';
        document.addEventListener('toggle',function(event){
            document.title+=':'+event.target.id+':'+event.oldState+'>'+event.newState;
        },true);
    "#.into() };
    let outcome = page.start(&mut doc, &mut forms, &[source]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(doc.initial_details_closed.is_empty());
    assert_eq!(doc.title, "ready");
    for expected in ["ready:a:closed>open", "ready:a:closed>open:b:closed>closed"] {
        let outcome = page.poll_timer(&mut doc, &mut forms).expect("group toggle");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, expected);
    }
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}

#[test]
fn details_name_reflection_preserves_dom_strings_and_attribute_identity() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><details id=d name=seed></details><div id=x></div>", "",
    );
    run(&mut doc, &mut forms, &mut page, r#"
        var d=document.getElementById('d'), x=document.getElementById('x');
        var attr=d.getAttributeNode('name'), watch=new MutationObserver(function(){});
        watch.observe(d,{attributes:true,attributeOldValue:true});
        d.name='A\ud800Z';
        var records=watch.takeRecords();
        if (d.name!=='A\ud800Z' || attr.value!==d.name || d.getAttributeNode('name')!==attr ||
            records.length!==1 || records[0].attributeName!=='name' || records[0].oldValue!=='seed')
            throw 'exact reflected name';
        d.setAttributeNS('urn:test','x:name','foreign');
        d.removeAttribute('name');
        if(d.name!=='' || attr.ownerElement!==null || d.getAttributeNS('urn:test','name')!=='foreign')
            throw 'name namespace';
        var desc=Object.getOwnPropertyDescriptor(HTMLDetailsElement.prototype,'name'), branded=false;
        try { desc.set.call(x,'bad'); } catch(error){branded=error instanceof TypeError;}
        if (!branded || x.hasAttribute('name')) throw 'name receiver';
        d.name=null;
        if(d.name!=='null' || d.getAttribute('name')!=='null') throw 'ordinary DOMString';
    "#);
}

#[test]
fn details_toggle_parser_initial_batch_respects_script_disabled_document() {
    let mut doc = crate::html::parse("<!doctype html><details open></details>");
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    assert!(!doc.scripting_enabled);
    let outcome = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(outcome.errors, 0);
    assert!(page.state.details_toggles.deadline().is_none());
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}

#[test]
fn details_toggle_parser_initial_batch_refusal_keeps_all_tasks_unpublished() {
    let (doc, _, mut page) = fixture(
        "<!doctype html><details id=a open></details><details id=b open=legacy></details>", "",
    );
    page.clear_details_toggles();
    let retained = page.state.retained;
    let limit = page.state.retained_limit;
    page.state.retained_limit = retained + size_of::<ToggleTask>();
    page.begin_job();
    let error = page.state.queue_initial_details_toggles(&doc).unwrap_err();
    assert!(error.contains("Initial details toggle queue"), "{error}");
    assert_eq!(page.state.retained, retained);
    assert!(page.state.details_toggles.deadline().is_none());
    page.state.retained_limit = limit;
    page.begin_job();
    page.state.queue_initial_details_toggles(&doc).unwrap();
    assert_eq!(page.state.details_toggles.0.len(), 2);
    assert_eq!(page.state.retained, retained + page.state.details_toggles.retained_bytes());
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
        "<!doctype html><title>ready</title><details id=d open=legacy></details>", "",
    );
    assert!(page.poll_timer(&mut doc, &mut forms).is_some());
    run(&mut doc, &mut forms, &mut page,
        "document.getElementById('d').addEventListener('toggle',function(){document.title='toggle';});");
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
