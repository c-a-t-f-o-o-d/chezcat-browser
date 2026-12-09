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


#[test]
fn details_group_live_attributes_preserve_native_identity_observers_and_queue_order() {
    let (mut doc, mut forms, mut page) = fixture(
        r#"<!doctype html><title>ready</title><div id=region><details id=a name=g open=legacy></details>
           <details id=b name=g></details><details id=c open name=c></details>
           <template><details id=quiet name=g open></details></template></div>"#,
        "",
    );
    while page.poll_timer(&mut doc, &mut forms).is_some() {}
    run(&mut doc, &mut forms, &mut page, r#"
        var a=document.getElementById('a'), b=document.getElementById('b'), c=document.getElementById('c');
        var aa=a.getAttributeNode('open'), ca=c.getAttributeNode('open'), oldName=c.getAttributeNode('name');
        var watch=new MutationObserver(function(){});
        watch.observe(document.getElementById('region'),{subtree:true,attributes:true,attributeOldValue:true});
        document.addEventListener('toggle',function(e){
            document.title+=':'+e.target.id+':'+e.oldState+'>'+e.newState;
        },true);
        function check(expected) {
            var records=watch.takeRecords(), result=[];
            for(var i=0;i<records.length;i++)
                result.push(records[i].target.id+':'+records[i].attributeName+':'+records[i].oldValue);
            if(result.join()!==expected)throw result.join();
        }
        var opening=document.createAttribute('open'); opening.value='new';
        if(b.attributes.setNamedItem(opening)!==null || !b.open || a.open || aa.ownerElement!==null ||
           aa.value!=='legacy' || b.getAttributeNode('open')!==opening)throw 'peer Attr admission';
        check('b:open:null,a:open:legacy');
        var incoming=document.createAttribute('name'); incoming.value='g';
        if(c.setAttributeNode(incoming)!==oldName || c.open || !b.open ||
           ca.ownerElement!==null || c.getAttributeNode('name')!==incoming || c.name!=='g' ||
           oldName.value!=='c' || oldName.ownerElement!==null)throw 'name Attr admission';
        check('c:name:c,c:open:');
        a.setAttributeNS('urn:other','x:open','foreign');
        if(a.open || !b.open)throw 'foreign namespace toggle';
        check('a:open:null');
    "#);
    for expected in [
        "ready:b:closed>open",
        "ready:b:closed>open:a:open>closed",
        "ready:b:closed>open:a:open>closed:c:open>closed",
    ] {
        let outcome = page.poll_timer(&mut doc, &mut forms).expect("queued group toggle");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, expected);
    }
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
    run(&mut doc, &mut forms, &mut page, r#"
        a.name='X\ud800'; b.name='X\ud801'; a.open=true;
        if(!a.open || !b.open)throw 'distinct raw names';
        var name=b.getAttributeNode('name');
        name.value='X\ud800';
        if(b.open || !a.open || b.name!==a.name || name.ownerElement!==b)throw 'equal raw names';
        a.name=''; b.name=''; b.open=true;
        if(!a.open||!b.open)throw 'empty names do not group';
    "#);
}

#[test]
fn details_group_live_open_admission_refuses_both_tasks_and_attributes_then_recovers() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><details id=a name=g open></details><details id=b name=g class=spare></details>",
        "",
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, "document.getElementById('b').removeAttribute('class');");
    let a = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let b = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("b")).unwrap();
    let retained = page.state.retained;
    let limit = page.state.retained_limit;
    let generation = page.dom_commit_generation();
    page.begin_job();
    page.state.retained_limit = retained + size_of::<ToggleTask>();
    let result = (Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state })
        .attribute(b, "open", Some(String::new()));
    let error = result.unwrap_err();
    assert!(error.contains("Details toggle queue retained allowance"), "{error}");
    assert!(!doc.is_closed_details(a));
    assert!(doc.is_closed_details(b));
    assert_eq!(page.state.retained, retained);
    assert_eq!(page.dom_commit_generation(), generation);
    assert!(page.state.details_toggles.0.is_empty());
    page.state.retained_limit = limit;
    run(&mut doc, &mut forms, &mut page, "document.getElementById('b').open=true;");
    assert!(doc.is_closed_details(a) && !doc.is_closed_details(b));
    let outcomes: Vec<_> = page.state.details_toggles.0.iter()
        .map(|task| (task.node, task.old_open, task.new_open)).collect();
    assert_eq!(outcomes, [(b, false, true), (a, true, false)]);
}

#[test]
fn details_group_live_summary_delivers_observers_before_toggle_tasks() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><div id=region><details id=a name=g open></details><details id=b name=g><summary id=s>Open</summary><p id=reveal>Content</p></details></div>",
        "",
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, r#"
        var watch=new MutationObserver(function(records){
            for(var i=0;i<records.length;i++)document.title+=':'+records[i].target.id;
        });
        watch.observe(document.getElementById('region'),{subtree:true,attributes:true,attributeFilter:['open']});
        document.addEventListener('toggle',function(e){document.title+=':toggle:'+e.target.id;},true);
    "#);
    let summary = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("s")).unwrap();
    page.begin_job();
    let result = page.activate_disclosure_summary(
        &mut doc, &mut forms, summary,
        NativeMouseEvent { input: AnchorMouseInput::default(), detail: 1 },
    );
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(!result.prevented && result.layout_changed);
    assert_eq!(doc.title, "ready:b:a");
    for expected in ["ready:b:a:toggle:b", "ready:b:a:toggle:b:toggle:a"] {
        assert_eq!(page.poll_timer(&mut doc, &mut forms).unwrap().errors, 0, "{}", page.report());
        assert_eq!(doc.title, expected);
    }
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());

    run(&mut doc, &mut forms, &mut page,
        "document.getElementById('a').open=true;watch.takeRecords();document.title='reveal';");
    let target = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("reveal")).unwrap();
    let steps = doc.fragment_reveal_steps(target, || Ok(())).unwrap();
    assert!(page.reveal_fragment_ancestors(&mut doc, &mut forms, &steps, || Ok(())).unwrap());
    assert_eq!(doc.title, "reveal:b:a");
    let expected = [(true, true), (false, false)];
    for (task, states) in page.state.details_toggles.0.iter().zip(expected) {
        assert_eq!((task.old_open, task.new_open), states);
    }
    assert_eq!(page.state.details_toggles.0.len(), 2);
}


#[test]
fn details_group_live_fragment_refusal_delivers_already_committed_observation() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><div id=region><details id=outer><summary>Outer</summary><details id=inner><summary>Inner</summary><p id=target>Content</p></details></details></div>",
        r#"
        var watch=new MutationObserver(function(records){
            for(var i=0;i<records.length;i++) document.title+=':observed:'+records[i].target.id;
        });
        watch.observe(document.getElementById('region'),{subtree:true,attributes:true,attributeFilter:['open']});
        document.addEventListener('toggle',function(e){document.title+=':toggle:'+e.target.id;},true);
        "#,
    );
    let find = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let (target, outer, inner) = (find("target"), find("outer"), find("inner"));
    let steps = doc.fragment_reveal_steps(target, || Ok(())).unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!([steps[0].node(), steps[1].node()], [inner, outer]);
    let checked = std::cell::Cell::new(0);
    let error = page.reveal_fragment_ancestors(&mut doc, &mut forms, &steps, || {
        checked.set(checked.get() + 1);
        if checked.get() == 1 { Ok(()) } else { Err("Reveal refused at the second ancestor.".into()) }
    }).unwrap_err();
    assert!(error.contains("second ancestor"));
    assert!(!doc.is_closed_details(inner) && doc.is_closed_details(outer));
    assert_eq!(doc.title, "ready:observed:inner");
    assert_eq!(page.poll_timer(&mut doc, &mut forms).unwrap().errors, 0, "{}", page.report());
    assert_eq!(doc.title, "ready:observed:inner:toggle:inner");
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}

#[test]
fn details_insertion_preserves_open_attr_identity_and_projected_observer_order() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><details id=peer name=shared open></details><div id=dest></div>",
        r#"
        var peer=document.getElementById('peer'), dest=document.getElementById('dest');
        var donor=new DocumentFragment(), branch=document.createElement('section');
        var entrant=document.createElement('details'); entrant.id='entrant'; entrant.name='shared';
        entrant.setAttribute('open','legacy');
        var attr=entrant.getAttributeNode('open');
        branch.appendChild(entrant); donor.appendChild(branch);
        var receiverRecords=[], donorRecords=[], directRecords=[];
        function collect(records, prefix, output) {
            for (var j=0; j<records.length; j++) {
                var entry=records[j];
                output.push(entry.type==='attributes' ?
                    prefix+':'+entry.target.id+':'+entry.attributeName+':'+entry.oldValue :
                    prefix+':'+entry.addedNodes.length+':'+entry.removedNodes.length);
            }
        }
        var receiverWatch=new MutationObserver(function(){});
        receiverWatch.observe(dest,{childList:true,subtree:true,attributes:true,attributeOldValue:true});
        var donorWatch=new MutationObserver(function(){});
        donorWatch.observe(donor,{childList:true,subtree:true,attributes:true,attributeOldValue:true});
        var directWatch=new MutationObserver(function(){});
        directWatch.observe(entrant,{attributes:true,attributeFilter:['open']});
        entrant.ontoggle=function(event) {
            if (event.target!==entrant || !event.isTrusted ||
                event.oldState!=='open' || event.newState!=='closed') throw 'close toggle';
            document.title+=':closed';
        };
        "#,
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, r#"
        if (dest.appendChild(branch)!==branch || branch.parentNode!==dest || donor.firstChild!==null ||
            entrant.open || !peer.open || attr.ownerElement!==null || attr.value!=='legacy') throw 'native insertion';
    "#);
    run(&mut doc, &mut forms, &mut page, r#"
        collect(receiverWatch.takeRecords(),'dest',receiverRecords);
        collect(donorWatch.takeRecords(),'source',donorRecords);
        collect(directWatch.takeRecords(),'direct',directRecords);
        if (receiverRecords.join('|')!=='dest:entrant:open:legacy|dest:1:0') throw receiverRecords.join('|');
        if (donorRecords.join('|')!=='source:0:1|source:entrant:open:legacy') throw donorRecords.join('|');
        if (directRecords.join('|')!=='direct:entrant:open:null') throw directRecords.join('|');
    "#);
    assert_eq!(doc.title, "ready");
    let event = page.poll_timer(&mut doc, &mut forms).unwrap();
    assert_eq!(event.errors, 0, "{}", page.report());
    assert_eq!(doc.title, "ready:closed");
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}

#[test]
fn details_insertion_batch_keeps_outgoing_peer_out_of_projected_groups() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><details id=outside></details><div id=dest><details id=out name=old open></details></div>",
        r#"
        var dest=document.getElementById('dest'), out=document.getElementById('out');
        var raw='\uD800', different='\uD801', outside=document.getElementById('outside');
        outside.name=raw; outside.open=true;
        function openDetails(id,name) {
            var element=document.createElement('details'); element.id=id;
            element.name=name; element.open=true; return element;
        }
        var donor=new DocumentFragment(), branch=document.createElement('section');
        var first=openDetails('first',raw), last=openDetails('last',raw);
        var subsequent=openDetails('subsequent',raw), distinct=openDetails('distinct',different);
        var replacement=openDetails('replacement','old');
        branch.appendChild(first); branch.appendChild(last);
        donor.appendChild(branch); donor.appendChild(subsequent); donor.appendChild(distinct); donor.appendChild(replacement);
        var watch=new MutationObserver(function(){});
        watch.observe(dest,{childList:true,subtree:true,attributes:true,attributeFilter:['open']});
        "#,
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, r#"
        if (dest.replaceChild(donor,out)!==out || donor.firstChild!==null || out.parentNode!==null ||
            first.open || last.open || subsequent.open || !distinct.open || !replacement.open || !outside.open)
            throw 'projected membership and replacement';
    "#);
    run(&mut doc, &mut forms, &mut page, r#"
        var changes=[], records=watch.takeRecords();
        for(var index=0;index<records.length;index++) {
            var record=records[index];
            changes.push(record.type==='attributes' ? record.target.id : record.addedNodes.length);
        }
        if(changes.join(',')!=='first,4')throw changes.join(',');
    "#);
    let ids: Vec<_> = page.state.details_toggles.0.iter().map(|task| doc.attr(task.node, "id").unwrap()).collect();
    assert_eq!(ids, ["first"]);
}

#[test]
fn details_insertion_refusal_keeps_tree_attributes_and_toggle_queue_before_recovery() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><details id=peer name=shared open></details><div id=dest></div>",
        r#"
        var peer=document.getElementById('peer'), dest=document.getElementById('dest');
        var donor=new DocumentFragment(), entrant=document.createElement('details');
        entrant.id='entrant'; entrant.name='shared'; entrant.open=true; donor.appendChild(entrant);
        var identity=entrant.getAttributeNode('open');
        "#,
    );
    page.clear_details_toggles();
    let dest = doc.nodes.iter().enumerate().find(|(node, _)| doc.attr(*node, "id")==Some("dest")).unwrap().0;
    let donor = doc.nodes.iter().position(|node| matches!(node.kind, NodeKind::DocumentFragment)).unwrap();
    let entrant = doc.nodes[donor].children[0];
    page.begin_job();
    let base = page.state.retained;
    let limit = page.state.retained_limit;
    let generation = page.state.dom_commits;
    let allowance = (1..4096).find(|&allowance| {
        // Measure the projection allowance independently before testing the
        // full transaction just below that admission boundary.
        page.begin_job();
        page.state.retained_limit = base + allowance;
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        bridge.details_insertion_closures(dest, &[entrant], &[entrant], &[]).is_ok()
    }).expect("a bounded insertion projection must fit");
    page.begin_job();
    page.state.retained_limit = base + allowance - 1;
    let result = (Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state })
        .splice_document_fragment(dest, "appendChild", &[Value::Host(node_handle(donor))]);
    let error = result.unwrap_err();
    assert!(error.contains("allowance"), "{error}");
    assert!(doc.nodes[dest].children.is_empty());
    assert_eq!(doc.nodes[donor].children, [entrant]);
    assert!(!doc.is_closed_details(entrant));
    assert_eq!(page.state.dom_commits, generation);
    assert_eq!(page.state.retained, base);
    assert!(page.state.details_toggles.0.is_empty());
    page.state.retained_limit = limit;
    run(&mut doc, &mut forms, &mut page, r#"
        if (identity.ownerElement!==entrant) throw 'atomic Attr refusal';
        dest.appendChild(donor);
        if (entrant.open || !peer.open || identity.ownerElement!==null || entrant.parentNode!==dest)
            throw 'insertion recovery';
    "#);
    assert_eq!(page.state.details_toggles.0.len(), 1);
}

#[test]
fn details_detached_groups_isolate_roots_and_order_real_attribute_records() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><details id=living name=shared open></details>",
        r#"
        var living=document.getElementById('living'), one=new DocumentFragment(), two=new DocumentFragment();
        function create(id, group) {
            var element=document.createElement('details'); element.id=id; element.name=group; return element;
        }
        var a=create('a','shared'), b=create('b','shared'), c=create('c','Shared');
        one.appendChild(a); one.appendChild(b); two.appendChild(c);
        a.setAttribute('open','prior'); c.open=true;
        var attr=a.getAttributeNode('open'), watch=new MutationObserver(function(){});
        watch.observe(one,{attributes:true,childList:true,subtree:true,attributeOldValue:true});
        "#,
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, r#"
        b.open=true;
        if (!living.open || a.open || !b.open || !c.open || attr.ownerElement!==null || attr.value!=='prior')
            throw 'detached open composition';
        var events=watch.takeRecords();
        if(events.length!==2 || events[0].target!==b || events[0].oldValue!==null ||
            events[1].target!==a || events[1].oldValue!=='prior') throw 'detached dependent attr order';
        c.name='shared';
        if (!c.open || c.getRootNode()!==two || b.getRootNode()!==one) throw 'independent root change';
        one.insertBefore(c,a);
        var insertion=watch.takeRecords();
        if (c.open || !b.open || !living.open || c.getRootNode()!==one || two.firstChild!==null ||
            insertion.length!==2 || insertion[0].type!=='attributes' || insertion[0].target!==c ||
            insertion[1].type!=='childList' || insertion[1].addedNodes[0]!==c) throw 'detached insertion group';
        a.name='other'; a.open=true;
        var aName=a.getAttributeNode('name');
        aName.value='shared';
        if(a.open || !b.open || aName.ownerElement!==a || a.name!=='shared')throw 'detached rename closure';
        a.remove(); a.open=true;
        if(!a.open || !b.open || !living.open || a.getRootNode()!==a)throw 'independent standalone root';
    "#);
}

#[test]
fn details_detached_toggle_uses_current_detached_ancestry_and_retires_with_the_document() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title>",
        r#"
        var first=new DocumentFragment(), current=new DocumentFragment(), node=document.createElement('details');
        first.appendChild(node);
        document.addEventListener('toggle',function(){throw 'connected ancestor leak';},true);
        window.addEventListener('toggle',function(){throw 'outer window leak';},true);
        first.addEventListener('toggle',function(){throw 'stale fragment ancestor';},true);
        current.addEventListener('toggle',function(e){
            if(e.target!==node || e.currentTarget!==current || e.eventPhase!==1)throw 'detached capture';
            document.title+=':capture';
        },true);
        node.addEventListener('toggle',function(e) {
            if (!e.isTrusted || e.target!==node || e.currentTarget!==node || e.bubbles ||
                e.oldState!=='closed' || e.newState!=='closed') throw 'detached toggle coalescing';
            document.title+=':target';
        });
        node.open=true;
        current.appendChild(node);
        node.open=false;
        "#,
    );
    assert_eq!(doc.title, "ready");
    let event = page.poll_timer(&mut doc, &mut forms).expect("detached toggle");
    assert_eq!(event.errors, 0, "{}", page.report());
    assert_eq!(doc.title, "ready:capture:target");
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
    run(&mut doc, &mut forms, &mut page, "node.open=true;");
    assert!(page.state.details_toggles.deadline().is_some());
    page.stop_timers("retire detached document toggle");
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
    assert_eq!(doc.title, "ready:capture:target");
}

#[test]
fn details_detached_toggle_rebuilds_the_destination_after_fragment_transfer() {
    let (mut doc, mut forms, mut page) = fixture(
        "<!doctype html><title>ready</title><details name=shared open></details><div id=dest></div>",
        r#"
        var dest=document.getElementById('dest'), batch=new DocumentFragment();
        var free=document.createElement('details'), closed=document.createElement('details');
        free.id='free'; closed.id='closed'; closed.name='shared';
        function log(e) { document.title+=':'+this.id+':'+e.oldState+'>'+e.newState; }
        free.addEventListener('toggle',log); closed.addEventListener('toggle',log);
        batch.appendChild(free); batch.appendChild(closed);
        "#,
    );
    page.clear_details_toggles();
    run(&mut doc, &mut forms, &mut page, "free.open=true; closed.open=true; dest.appendChild(batch);");
    let first = page.state.details_toggles.0.front().unwrap().node;
    assert!(page.state.dirty && page.state.dom.connected[first] && !page.state.tree.active[first]);
    assert_eq!(doc.title, "ready");
    for title in ["ready:free:closed>open", "ready:free:closed>open:closed:closed>closed"] {
        let event = page.poll_timer(&mut doc, &mut forms).expect("transferred toggle");
        assert_eq!(event.errors, 0, "{}", page.report());
        assert_eq!(doc.title, title);
    }
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
}
