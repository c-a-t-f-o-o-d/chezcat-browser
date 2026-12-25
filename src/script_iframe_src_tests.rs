use super::*;

fn fixture(html: &str, script: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(html);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let location = crate::navigation::address(
        "https://parent.test/path/page",
        &crate::navigation::Location::home(),
    )
    .unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    page.start_before_load(
        &mut doc,
        &mut forms,
        &[Script {
            node: 0,
            source: script.into(),
            label: "frame source".into(),
        }],
        &crate::csp::PolicySet::default(),
    );
    assert_eq!(page.error_count(), 0, "{}", page.report());
    page.finish_loading(&mut doc, &mut forms);
    assert_eq!(page.error_count(), 0, "{}", page.report());
    (doc, forms, page)
}

#[test]
fn iframe_src_load_listener_can_register_messages_and_schedule_navigation() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body><iframe id=first></iframe><iframe id=second></iframe><iframe id=third></iframe></body>",
        r#"
        var replies = 0;
        window.onload = function () {
            document.getElementById('first').src = 'https://one.test/measure?id=' + 12;
            document.getElementById('second').src = 'https://two.test/probe';
            document.getElementById('third').src = 'https://three.test/check';
            window.addEventListener('message', function () { replies++; }, false);
            setTimeout(function () { window.location = 'https://next.test/summary?n=' + replies; }, 3000);
        };
        "#,
    );
    let sources: Vec<_> = (0..doc.nodes.len())
        .filter(|&n| tag(&doc, n) == "iframe")
        .map(|n| doc.attr(n, "src"))
        .collect();
    assert_eq!(
        sources,
        [
            Some("https://one.test/measure?id=12"),
            Some("https://two.test/probe"),
            Some("https://three.test/check")
        ]
    );
    assert!(page.state.blank_frames.is_empty());
    assert!(!page.has_host_tasks());
    let due = page.state.timers.deadline().unwrap();
    let outcome = page.poll_timer_at(&mut doc, &mut forms, due).unwrap();
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(
        page.take_navigation().unwrap().target.display(),
        "https://next.test/summary?n=0"
    );
}

#[test]
fn iframe_src_reflects_the_live_attribute_and_effective_base() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body><iframe id=f src='../child#part'></iframe><div id=other></div></body>",
        r#"
        var f = document.getElementById('f');
        var desc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'src');
        var attr = f.getAttributeNode('src');
        if (!desc.enumerable || !desc.configurable || desc.get.length !== 0 || desc.set.length !== 1 ||
            !('src' in f) || Object.hasOwn(f,'src') || f.src !== 'https://parent.test/child#part')
            throw 'prototype or parsed source';
        var changes = new MutationObserver(function () {});
        changes.observe(f, {attributes:true, attributeOldValue:true});
        var conversions = 0;
        f.src = {toString:function () { conversions++; return 'next page?q=1'; }};
        var records = changes.takeRecords();
        if (conversions !== 1 || records.length !== 1 || records[0].attributeName !== 'src' ||
            records[0].oldValue !== '../child#part' || attr !== f.getAttributeNode('src') ||
            attr.value !== 'next page?q=1' || desc.get.call(f) !== 'https://parent.test/path/next%20page?q=1')
            throw 'live reflection';
        f.setAttribute('SRC','nested');
        if (f.src !== 'https://parent.test/path/nested') throw 'attribute to property';
        if (f.contentWindow !== null || f.contentDocument !== null) throw 'unearned frame context';
        "#,
    );
    let base = crate::navigation::address(
        "https://static.test/assets/",
        &crate::navigation::Location::home(),
    )
    .unwrap();
    page.set_resource_base(&base);
    let out = page.console_eval(&mut doc, &mut forms, r#"
        if (f.src !== 'https://static.test/assets/nested') throw 'stale base';
        f.removeAttribute('src');
        if (f.src !== '' || attr.ownerElement !== null || attr.value !== 'nested') throw 'removal';
        var fresh = document.createElement('iframe');
        desc.set.call(fresh,'a\ud800b');
        if (fresh.getAttribute('src') !== 'a\ufffdb') throw 'URL scalar conversion';
        fresh.src = null;
        if (fresh.getAttribute('src') !== 'null') throw 'null conversion';
        var calls = 0, caught = false;
        try { desc.set.call(document.getElementById('other'), {toString:function(){ calls++; return 'x'; }}); }
        catch (e) { caught = e instanceof TypeError; }
        if (!caught || calls) throw 'receiver before conversion';
        delete HTMLIFrameElement.prototype.src;
        if (fresh.src !== undefined || desc.get.call(fresh) !== 'https://static.test/assets/null') throw 'deleted descriptor';
    "#);
    assert_eq!(out.errors, 0, "{}", page.report());
    assert!(!page.has_host_tasks());
}

#[test]
fn iframe_src_preserves_protected_contexts_and_insertion_guards() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body><iframe id=s sandbox></iframe><iframe id=d srcdoc=original></iframe></body>",
        r#"
        var s = document.getElementById('s'), d = document.getElementById('d');
        var live = document.createElement('iframe');
        live.hidden = true;
        document.body.appendChild(live);
        var detached = document.createElement('iframe');
        detached.hidden = true;
        detached.src = 'https://other.test/page';
        "#,
    );
    for source in [
        "document.body.appendChild(detached);",
    ] {
        let commits = page.state.dom_commits;
        let out = page.console_eval(&mut doc, &mut forms, source);
        assert_eq!(out.errors, 1, "{source}\n{}", page.report());
        assert_eq!(page.state.dom_commits, commits);
        assert_eq!(page.state.blank_frames.len(), 1);
        assert!(!page.has_host_tasks());
    }
    let out = page.console_eval(&mut doc, &mut forms, r#"
        if (s.hasAttribute('src') || d.hasAttribute('src') || live.hasAttribute('src') ||
            live.contentDocument === null || detached.contentWindow !== null) throw 'frame side effect';
    "#);
    assert_eq!(out.errors, 0, "{}", page.report());
    // An address on such a frame is stored. Nothing loads, and the document of
    // the live frame stays.
    let out = page.console_eval(&mut doc, &mut forms, r#"
var kept = live.contentDocument;
s.src = 'url'; d.setAttribute('src', 'url'); live.src = 'url'; live.setAttribute('src', 'url');
if (s.getAttribute('src') !== 'url' || d.getAttribute('src') !== 'url' || live.getAttribute('src') !== 'url' ||
    live.contentDocument !== kept) throw 'stored address';
"#);
    assert_eq!(out.errors, 0, "{}", page.report());
    assert_eq!(page.state.blank_frames.len(), 1);
    assert!(!page.has_host_tasks());
}

#[test]
fn iframe_src_rechecks_context_after_coercion_and_keeps_retired_owners_protected() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body></body>",
        "var frame = document.createElement('iframe'), conversions = 0; frame.hidden = true;",
    );
    let out = page.console_eval(
        &mut doc,
        &mut forms,
        r#"
        frame.src = {toString:function(){
            conversions++;
            document.body.appendChild(frame);
            return 'https://other.test/';
        }};
    "#,
    );
    assert_eq!(out.errors, 0, "{}", page.report());
    assert_eq!(page.state.blank_frames.len(), 1);
    let node = page.state.blank_frames[0].owner;
    assert_eq!(doc.attr(node, "src"), Some("https://other.test/"));
    assert!(!page.has_host_tasks());
    let out = page.console_eval(&mut doc,&mut forms,
        "if (conversions !== 1 || frame.contentWindow === null) throw 'conversion'; document.body.removeChild(frame);");
    assert_eq!(out.errors, 0, "{}", page.report());
    let out = page.console_eval(&mut doc, &mut forms, "frame.src='other';");
    assert_eq!(out.errors, 0, "{}", page.report());
    assert_eq!(doc.attr(node, "src"), Some("other"));
    assert!(!page.has_host_tasks());
}

#[test]
fn iframe_src_storage_refusal_leaves_the_original_attribute_intact() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body><iframe id=f src=original></iframe></body>",
        "var f = document.getElementById('f');",
    );
    let node = (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some("f"))
        .unwrap();
    let retained = page.state.retained;
    let commits = page.state.dom_commits;
    let old_limit = page.state.retained_limit;
    page.state.retained_limit = retained;
    let mut bridge = Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state,
    };
    assert!(bridge
        .iframe_src_set(
            node_handle(node),
            &Value::String("a much longer replacement source".into())
        )
        .is_err());
    assert_eq!(bridge.state.retained, retained);
    assert_eq!(bridge.state.dom_commits, commits);
    assert_eq!(bridge.doc.attr(node, "src"), Some("original"));
    bridge.state.retained_limit = old_limit;
    bridge.state.copy_work = 0;
    assert!(bridge.iframe_src_get(node_handle(node)).is_err());
    let out = page.console_eval(&mut doc, &mut forms, "f.src='after';");
    assert_eq!(out.errors, 0, "{}", page.report());
    assert_eq!(doc.attr(node, "src"), Some("after"));
}

#[test]
fn iframe_src_saved_accessor_checks_origin_before_converting_the_value() {
    let (mut doc, mut forms, mut page) = fixture(
        "<body><iframe id=f></iframe></body>",
        r#"
        var f = document.getElementById('f'), owner = document.createElement('iframe');
        owner.hidden = true;
        document.body.appendChild(owner);
        var descriptor = Object.getOwnPropertyDescriptor(owner.contentWindow.HTMLIFrameElement.prototype, 'src');
        descriptor.set.call(f, 'original');
        if (descriptor.get.call(f) !== 'https://parent.test/path/original') throw 'saved accessor';
        var calls = 0;
        "#,
    );
    let location =
        |url| crate::navigation::address(url, &crate::navigation::Location::home()).unwrap();
    page.set_location(&location("https://another.test/"));
    let out = page.console_eval(
        &mut doc,
        &mut forms,
        "descriptor.set.call(f, {toString:function(){calls++; return 'unexpected';}});",
    );
    assert_eq!(out.errors, 1, "{}", page.report());
    assert!(page.report().contains("origin") || page.report().contains("Security"));
    page.set_location(&location("https://parent.test/path/page"));
    let out = page.console_eval(
        &mut doc,
        &mut forms,
        "if (calls || f.getAttribute('src') !== 'original') throw 'origin check order';",
    );
    assert_eq!(out.errors, 0, "{}", page.report());
}
