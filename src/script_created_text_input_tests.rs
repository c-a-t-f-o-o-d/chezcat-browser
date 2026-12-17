//! Original created text INPUT admission/name controls; no framework code.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><title>Created native INPUT</title><body><form id=f action='/result'><input id=neighbor name=neighbor value=original><div id=host></div></form><form id=g action='/other'><div id=destination></div></form><svg id=foreign><g id=foreignchild></g></svg><template id=inert></template></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let base = current();
    page.set_location(&base);
    page.set_resource_base(&base);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn current() -> crate::navigation::Location {
    crate::navigation::address("https://created-input.test/start", &crate::navigation::Location::home()).unwrap()
}

fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap()
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
    assert!(!page.has_navigation_request());
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.take_dynamic_stylesheets().is_empty());
    assert!(page.take_image_changes().2.is_empty());
}

fn controls(forms: &Forms) -> Vec<(usize, Kind, String, String, bool, Option<usize>, bool, (usize, usize, usize), Option<String>)> {
    forms.controls.iter().map(|(&node, control)| (
        node, control.kind, control.name.clone(), control.value.text(), control.dirty_value,
        control.owner, control.disabled,
        (control.value.cursor, control.value.anchor, control.value.offset),
        forms.text_default_value(node).ok().map(str::to_owned),
    )).collect()
}

fn query(doc: &Document, forms: &Forms, owner: &str) -> Option<String> {
    let base = current();
    forms.submit_request(doc, id(doc, owner), None, &base, &base).unwrap().location.url.unwrap().query
}

#[test]
fn created_text_input_exact_vue_attribute_value_insert_order_is_native() {
    let (mut doc, mut forms, mut page) = fixture();
    let neighbor = id(&doc, "neighbor");
    forms.script_set_value(neighbor, "owner edited").unwrap();
    forms.controls.get_mut(&neighbor).unwrap().value.cursor = 2;
    forms.controls.get_mut(&neighbor).unwrap().value.anchor = 5;
    forms.controls.get_mut(&neighbor).unwrap().value.offset = 1;
    let before = controls(&forms);
    run(&mut doc, &mut forms, &mut page, r#"
var input=document.createElement('input');
input.setAttribute('name','reactive-name');
input.setAttribute('type','text');
if(input.name!=='reactive-name'||input.value!==''||input.defaultValue!=='')throw 'detached state before domProps';
if(input.form!==null||input.parentNode!==null||input.isConnected)throw 'detached ownership';
input.value='edited';
var label=document.createElement('label');label.appendChild(input);
document.getElementById('host').appendChild(label);
input.id='created';
if(input.ownerDocument!==document||input.form!==document.getElementById('f')||input.value!=='edited'||input.defaultValue!=='')throw 'inserted native state';
if(document.getElementById('f')['reactive-name']!==input)throw 'live native named lookup';
"#);
    let node = id(&doc, "created");
    let control = &forms.controls[&node];
    assert_eq!(control.kind, Kind::Text);
    assert_eq!(control.name, "reactive-name");
    assert_eq!(control.value.text(), "edited");
    assert!(control.dirty_value);
    assert_eq!(control.owner, Some(id(&doc, "f")));
    assert_eq!(controls(&forms).into_iter().find(|row| row.0 == neighbor), before.into_iter().find(|row| row.0 == neighbor));
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=owner+edited&reactive-name=edited"));
}

#[test]
fn created_text_input_name_attr_aliases_defaults_reset_and_submission_agree() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var input=document.createElement('input');input.id='created';
input.defaultValue='a\r\nb';input.name='first';
document.getElementById('host').appendChild(input);
if(input.value!=='ab'||input.defaultValue!=='a\r\nb')throw 'initial default sanitization';
input.value='ab';input.defaultValue='latest';
if(input.value!=='ab'||input.defaultValue!=='latest')throw 'equal live assignment did not become dirty';
var conversions=0;input.name={toString:function(){conversions++;return 'second';}};
if(conversions!==1||input.name!=='second'||input.getAttribute('name')!=='second')throw 'ordered name conversion';
var alias=input.getAttributeNode('name');alias.value='submitted';
if(input.name!=='submitted'||input.getAttributeNode('name')!==alias||document.getElementById('f').submitted!==input)throw 'Attr name update';
input.removeAttributeNode(alias);
if(input.name!==''||alias.ownerElement!==null||alias.value!=='submitted')throw 'removed name alias';
input.setAttributeNode(alias);
if(input.name!=='submitted'||alias.ownerElement!==input||input.getAttributeNode('name')!==alias)throw 'reattached name alias';
"#);
    let node = id(&doc, "created");
    assert_eq!(forms.controls[&node].name, "submitted");
    assert_eq!(forms.controls[&node].value.text(), "ab");
    assert!(forms.controls[&node].dirty_value);
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=original&submitted=ab"));
    forms.reset(id(&doc, "f"));
    assert_eq!(forms.controls[&node].value.text(), "latest");
    assert!(!forms.controls[&node].dirty_value);
    run(&mut doc, &mut forms, &mut page, r#"
input.setAttribute('value','after reset');
if(input.value!=='after reset'||input.defaultValue!=='after reset'||input.name!=='submitted')throw 'reset pristine reflection';
input.removeAttribute('name');
if(input.name!==''||input.value!=='after reset'||input.defaultValue!=='after reset')throw 'name removal touched value state';
"#);
    assert_eq!(forms.controls[&node].name, "");
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=original"));
}

#[test]
fn created_text_input_bare_append_reads_text_type_and_hidden_first_keep_distinct_modes() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var bare=document.createElement('input');bare.id='bare';
document.getElementById('host').appendChild(bare);
if(bare.value!==''||bare.defaultValue!==''||bare.name!==''||bare.type!=='text'||bare.form!==document.getElementById('f'))throw 'bare native admission';
bare.setAttribute('type','TeXt');bare.type='';bare.removeAttribute('type');
if(bare.type!=='text'||bare.getAttribute('type')!==null||bare.value!=='')throw 'same text state reflection';
var read=document.createElement('input');read.id='read';
if(read.value!==''||read.defaultValue!==''||read.name!==''||read.form!==null)throw 'fresh read state';
var hidden=document.createElement('input');hidden.id='hidden';hidden.type='HIDDEN';
hidden.name='hidden-name';hidden.value='hidden value';
document.getElementById('host').appendChild(hidden);
if(hidden.type!=='hidden'||hidden.value!=='hidden value'||hidden.defaultValue!=='hidden value')throw 'hidden first changed mode';
var metadata=document.createElement('input');metadata.id='metadata';
metadata.setAttributeNS('urn:created-input-test','type','hidden');
metadata.setAttributeNS('urn:created-input-test','name','foreign-name');
metadata.setAttributeNS(null,'NAME','uppercase-name');
document.getElementById('host').appendChild(metadata);
if(metadata.type!=='text'||metadata.name!=='')throw 'metadata became native state';
if(metadata.getAttributeNS(null,'type')!==null||metadata.getAttributeNS(null,'name')!==null)throw 'metadata entered the native attribute namespace';
if(metadata.getAttribute('type')!=='hidden'||metadata.getAttributeNS('urn:created-input-test','type')!=='hidden'||metadata.getAttributeNS('urn:created-input-test','name')!=='foreign-name'||metadata.getAttributeNS(null,'NAME')!=='uppercase-name')throw 'metadata was not retained with its exact name';
"#);
    for name in ["bare", "read", "metadata"] {
        let control = &forms.controls[&id(&doc, name)];
        assert_eq!(control.kind, Kind::Text);
        assert_eq!(control.value.text(), "");
        assert!(!control.dirty_value);
    }
    assert_eq!(forms.controls[&id(&doc, "hidden")].kind, Kind::Hidden);
    assert_eq!(forms.controls[&id(&doc, "read")].owner, None);
}

#[test]
fn created_text_input_whole_moves_keep_editor_default_and_neighbor_identity() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var input=document.createElement('input');input.id='created';input.name='q';input.defaultValue='default';input.value='owner edited';
var shell=document.createElement('div');shell.appendChild(input);document.getElementById('host').appendChild(shell);
document.getElementById('neighbor').value='neighbor edited';
"#);
    let node = id(&doc, "created");
    let neighbor = id(&doc, "neighbor");
    for entry in [node, neighbor] {
        let editor = &mut forms.controls.get_mut(&entry).unwrap().value;
        editor.cursor = 2; editor.anchor = 5; editor.offset = 1;
    }
    let before = controls(&forms);
    run(&mut doc, &mut forms, &mut page, r#"
var destination=document.getElementById('destination');destination.appendChild(shell);
if(input.form!==document.getElementById('g')||input.value!=='owner edited'||input.defaultValue!=='default')throw 'move state';
destination.removeChild(shell);
if(input.form!==null||input.isConnected||input.value!=='owner edited')throw 'detached state';
document.getElementById('host').appendChild(shell);
if(input.form!==document.getElementById('f')||!input.isConnected||input.value!=='owner edited')throw 'reconnect state';
"#);
    assert_eq!(controls(&forms), before);
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=neighbor+edited&q=owner+edited"));
}

#[test]
fn created_text_input_unsupported_context_type_and_interior_changes_are_atomic() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "var input=document.createElement('input');input.id='created';input.name='q';input.defaultValue='default';input.value='edited';document.getElementById('host').appendChild(input);");
    let node = id(&doc, "created");
    let host = id(&doc, "host");
    let foreign = id(&doc, "foreign");
    let inert = id(&doc, "inert");
    let original = controls(&forms);
    run(&mut doc, &mut forms, &mut page, "input.type='search';if(input.type!=='search'||input.value!=='edited'||input.defaultValue!=='default'||input.name!=='q')throw 'admitted search transition';input.type=' text ';if(input.type!=='text'||input.getAttribute('type')!==' text '||input.value!=='edited')throw 'invalid type default';input.removeAttribute('type');");
    assert_eq!(controls(&forms), original);
    for source in [
        "input.type='hidden';", "input.type='range';",
        "document.getElementById('foreign').appendChild(input);",
        "document.getElementById('inert').appendChild(input);",
        "input.innerHTML='<span>not native contents</span>';",
        "input.appendChild(document.createTextNode('not native contents'));",
    ] {
        let original = controls(&forms);
        let children = [host, foreign, inert, node].map(|entry| doc.nodes[entry].children.clone());
        let result = page.console_eval(&mut doc, &mut forms, source);
        assert_eq!(result.errors, 1, "{source}\n{}", page.report());
        assert_eq!(controls(&forms), original, "{source}");
        assert_eq!([host, foreign, inert, node].map(|entry| doc.nodes[entry].children.clone()), children, "{source}");
        assert_eq!(doc.attr(node, "type"), None);
        assert_eq!(doc.attr(node, "name"), Some("q"));
    }
    run(&mut doc, &mut forms, &mut page, "var associated=document.createElement('input');associated.id='associated';");
    let associated = id(&doc, "associated");
    // The public form-attribute policy already rejects this setup. Inject the
    // content attribute as a fixture to exercise admission's independent guard.
    if let NodeKind::Element { attrs, .. } = &mut doc.nodes[associated].kind {
        attrs.push(crate::html::Attribute { name: crate::html::AttributeName::unqualified("form".into()), value: "f".into() });
    }
    let before = controls(&forms);
    let children = doc.nodes[host].children.clone();
    let result = page.console_eval(&mut doc, &mut forms, "document.getElementById('host').appendChild(associated);");
    assert_eq!(result.errors, 1, "{}", page.report());
    assert_eq!(controls(&forms), before);
    assert_eq!(doc.nodes[host].children, children);
    assert!(!forms.controls.contains_key(&associated));
}

#[test]
fn created_text_input_attribute_and_read_quota_failures_publish_no_control() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "var fresh=document.createElement('input');fresh.id='fresh';");
    let node = id(&doc, "fresh");
    let before = controls(&forms);
    let retained = page.state.retained;
    {
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        for (name, value) in [("name", "n".repeat(8193)), ("value", "🦀".repeat(forms::MAX_VALUE_UNITS / 2 + 1))] {
            assert!(bridge.public_attribute(node, crate::html::AttributeName::unqualified(name.into()), Some(value)).is_err());
            assert!(!bridge.forms.controls.contains_key(&node));
            assert_eq!(bridge.doc.attr(node, name), None);
            assert_eq!(bridge.state.retained, retained);
        }
        bridge.state.retained_limit = retained;
        assert!(bridge.public_attribute(node, crate::html::AttributeName::unqualified("name".into()), Some("growth".into())).is_err());
        assert!(!bridge.forms.controls.contains_key(&node));
        assert_eq!(bridge.doc.attr(node, "name"), None);
        assert_eq!(bridge.state.retained, retained);
        bridge.state.retained_limit = retained + 1024 * 1024;
        bridge.state.host_work = 0;
        assert!(bridge.public_attribute(node, crate::html::AttributeName::unqualified("name".into()), Some("work".into())).is_err());
        assert!(!bridge.forms.controls.contains_key(&node));
        assert_eq!(bridge.doc.attr(node, "name"), None);
    }
    assert_eq!(controls(&forms), before);

    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "var fresh=document.createElement('input');fresh.id='fresh';");
    let node = id(&doc, "fresh");
    // A nonempty preexisting raw name makes the result-copy check observable;
    // no native state has yet been published for this created detached node.
    if let NodeKind::Element { attrs, .. } = &mut doc.nodes[node].kind {
        attrs.push(crate::html::Attribute { name: crate::html::AttributeName::unqualified("name".into()), value: "copy result".into() });
    }
    page.state.retained += "name".len() + "copy result".len();
    let retained = page.state.retained;
    page.state.copy_work = 0;
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    assert!(bridge.get(node_handle(node), "name").is_err());
    assert!(!bridge.forms.controls.contains_key(&node), "A failed property read cannot materialize native state");
    assert_eq!(bridge.doc.attr(node, "name"), Some("copy result"));
    assert_eq!(bridge.state.retained, retained);
}

#[test]
fn created_text_input_name_and_utf16_value_exact_boundaries_remain_complete() {
    let (mut doc, mut forms, mut page) = fixture();
    let name = "n".repeat(8192);
    let value = "🦀".repeat(forms::MAX_VALUE_UNITS / 2);
    // Keep the console source below its separate 8 KiB allowance while the
    // resulting native strings reach their exact byte/UTF-16 boundaries.
    run(&mut doc, &mut forms, &mut page, r#"
var input=document.createElement('input');input.id='created';
var boundaryName='n',boundaryValue='🦀';
for(var n=0;n<13;n++)boundaryName=boundaryName+boundaryName;
for(var v=0;v<11;v++)boundaryValue=boundaryValue+boundaryValue;
input.name=boundaryName;input.defaultValue=boundaryValue;
"#);
    let node = id(&doc, "created");
    assert_eq!(forms.controls[&node].name, name);
    assert_eq!(forms.controls[&node].value.text(), value);
    assert_eq!(forms.text_default_value(node).unwrap(), value);
    assert_eq!(forms.controls[&node].value.text().encode_utf16().count(), forms::MAX_VALUE_UNITS);
    assert!(!forms.controls[&node].dirty_value);
    run(&mut doc, &mut forms, &mut page, "input.value=input.value;input.defaultValue='';");
    assert!(forms.controls[&node].dirty_value);
    assert_eq!(forms.controls[&node].value.text(), value);
    assert_eq!(forms.text_default_value(node).unwrap(), "");
}

#[test]
fn created_text_input_control_and_retained_default_payload_limits_are_atomic() {
    for existing in ["<input type=hidden>".repeat(forms::MAX_CONTROLS), (0..32).map(|_| format!("<input value='{}'>", "x".repeat(forms::MAX_VALUE_UNITS))).collect::<String>()] {
        let mut doc = crate::html::parse(&format!("<html><body><form id=f><div id=host></div>{existing}</form></body></html>"));
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        // Editing defaults down to empty must not hide their retained Reset
        // payload from a subsequent admission calculation.
        let text: Vec<_> = forms.controls.iter().filter(|(_, control)| control.kind == Kind::Text).map(|(&node, _)| node).collect();
        for node in text { forms.script_set_value(node, "").unwrap(); }
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        run(&mut doc, &mut forms, &mut page, "var fresh=document.createElement('input');fresh.id='fresh';");
        let node = id(&doc, "fresh");
        let host = id(&doc, "host");
        let before = controls(&forms);
        page.state.rebuild(&doc).unwrap();
        let retained = page.state.retained;
        let result = page.console_eval(&mut doc, &mut forms, "fresh.name='q';");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(!forms.controls.contains_key(&node));
        assert_eq!(doc.attr(node, "name"), None);
        assert!(doc.nodes[host].children.is_empty());
        assert_eq!(controls(&forms), before);
        assert_eq!(page.state.retained, retained);
        if forms.controls.len() == forms::MAX_CONTROLS {
            let result = page.console_eval(&mut doc, &mut forms, "document.getElementById('host').appendChild(fresh);");
            assert_eq!(result.errors, 1, "{}", page.report());
            assert!(doc.nodes[host].children.is_empty());
            assert!(!forms.controls.contains_key(&node));
            assert_eq!(controls(&forms), before);
        }
    }
}

#[test]
fn created_text_input_internal_mixed_resource_topology_refuses_before_publication() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "document.getElementById('host').innerHTML='<span id=old>old</span>';var shell=document.createElement('div');shell.id='shell';var input=document.createElement('input');input.id='created';var script=document.createElement('script');script.id='resource';script.src='/unrequested.js';");
    let shell = id(&doc, "shell");
    let input = id(&doc, "created");
    let script = id(&doc, "resource");
    let host = id(&doc, "host");
    // This is an internal-topology control, not a claimed reachable JS RED:
    // public append normally admits the input before an aggregate can form.
    doc.nodes[shell].children = vec![input, script];
    page.state.tree.parents[input] = Some(shell);
    page.state.tree.parents[script] = Some(shell);
    let before = controls(&forms);
    let children = [host, shell, input, script].map(|node| doc.nodes[node].children.clone());
    let parents = page.state.tree.parents.clone();
    let connected = page.state.dom.connected.clone();
    let retained = page.state.retained;
    for source in ["document.getElementById('host').appendChild(shell);", "document.getElementById('host').replaceChild(shell,document.getElementById('old'));"] {
        let outcome = page.console_eval(&mut doc, &mut forms, source);
        assert_eq!(outcome.errors, 1, "{source}\n{}", page.report());
        assert_eq!(controls(&forms), before);
        assert!(!forms.controls.contains_key(&input));
        assert_eq!([host, shell, input, script].map(|node| doc.nodes[node].children.clone()), children);
        assert_eq!(page.state.tree.parents, parents);
        assert_eq!(page.state.dom.connected, connected);
        assert_eq!(page.state.retained, retained);
        assert!(page.take_dynamic_scripts().is_empty());
        assert!(page.take_dynamic_stylesheets().is_empty());
        assert!(page.take_image_changes().2.is_empty());
    }
}

#[test]
fn created_text_input_attribute_adoption_keeps_native_retained_charge_and_combined_limit() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "var input=document.createElement('input');input.id='created';");
    page.state.rebuild(&doc).unwrap();
    let node = id(&doc, "created");
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let attr = bridge.create_attribute(&[Value::String("name".into())], false).unwrap();
    let Value::Host(handle) = attr else { panic!("Real detached Attr identity"); };
    bridge.attr_set(handle, "value", Value::String("q".into())).unwrap();
    let identity = bridge.state.attributes.len() - 1;
    let retained = bridge.state.retained;
    let qname_bytes = bridge.state.attributes[identity].name.bytes();
    // Adopting this Attr adds one element QName copy, one owner-index slot
    // and one byte of retained native control name. The Attr value itself transfers without duplication.
    bridge.state.retained_limit = retained + qname_bytes + std::mem::size_of::<usize>();
    assert!(bridge.set_attribute_node(node_handle(node), &[Value::Host(handle)]).is_err());
    assert_eq!(bridge.state.retained, retained);
    assert_eq!(bridge.state.attributes[identity].owner, None);
    assert_eq!(bridge.state.attributes[identity].value, "q");
    assert_eq!(bridge.doc.attr(node, "name"), None);
    assert!(!bridge.forms.controls.contains_key(&node));
    bridge.state.retained_limit = retained + qname_bytes + std::mem::size_of::<usize>() + 1;
    bridge.set_attribute_node(node_handle(node), &[Value::Host(handle)]).unwrap();
    assert_eq!(bridge.state.retained, retained + qname_bytes + std::mem::size_of::<usize>() + 1);
    assert_eq!(bridge.state.attributes[identity].owner.and_then(node_index), Some(node));
    assert_eq!(bridge.doc.attr(node, "name"), Some("q"));
    assert_eq!(bridge.forms.controls[&node].name, "q");
    assert_eq!(bridge.forms.controls[&node].kind, Kind::Text);
}

#[test]
fn created_text_input_type_dispatch_converts_once_for_hidden_and_refused_transitions() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var typeCalls=0, hidden=document.createElement('input');hidden.id='hidden';
hidden.type={toString:function(){typeCalls++;return 'hidden';}};
if(typeCalls!==1||hidden.type!=='hidden')throw 'hidden-first conversion';
hidden.type={toString:function(){typeCalls++;return 'HIDDEN';}};
if(typeCalls!==2||hidden.type!=='hidden'||hidden.getAttribute('type')!=='HIDDEN')throw 'existing hidden conversion';
var refusedCalls=0, refusedType={toString:function(){refusedCalls++;return 'hidden';}};
"#);
    let before = controls(&forms);
    let result = page.console_eval(&mut doc, &mut forms, "document.getElementById('neighbor').type=refusedType;");
    assert_eq!(result.errors, 1, "{}", page.report());
    assert_eq!(controls(&forms), before);
    run(&mut doc, &mut forms, &mut page, "if(refusedCalls!==1||document.getElementById('neighbor').type!=='text')throw 'refused transition conversion';");

    // Host string conversion has its own copy charge even when the VM has
    // already performed the observable toString hook. Compare with the prior
    // single hidden dispatcher to catch a second host conversion as well.
    fn copy_cost(use_hidden_dispatch: bool, existing_hidden: bool) -> usize {
        let (mut doc, mut forms, mut page) = fixture();
        if existing_hidden {
            run(&mut doc, &mut forms, &mut page, "var hidden=document.createElement('input');hidden.id='hidden';hidden.type='hidden';");
        }
        let node = id(&doc, if existing_hidden { "hidden" } else { "neighbor" });
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let before = bridge.state.copy_work;
        let value = Value::String("hidden".into());
        let result = if use_hidden_dispatch {
            bridge.hidden_input_set(node_handle(node), "type", &value).map(|accepted| assert!(accepted))
        } else { bridge.set(node_handle(node), "type", value) };
        assert_eq!(result.is_ok(), existing_hidden);
        before - bridge.state.copy_work
    }
    for existing_hidden in [true, false] {
        assert_eq!(copy_cost(false,existing_hidden),copy_cost(true,existing_hidden), "Type dispatch must charge one converted RHS");
    }
}

#[test]
fn created_text_input_fragment_bare_admission_edits_and_connected_splice_preserve_state() {
    let (mut doc, mut forms, mut page) = fixture();
    let neighbor = id(&doc, "neighbor");
    forms.script_set_value(neighbor, "neighbor kept").unwrap();
    forms.controls.get_mut(&neighbor).unwrap().value.cursor = 2;
    forms.controls.get_mut(&neighbor).unwrap().value.anchor = 5;
    let preserved = controls(&forms).into_iter().find(|row| row.0 == neighbor).unwrap();
    run(&mut doc, &mut forms, &mut page, r#"
var fragment=document.createDocumentFragment(),list=fragment.childNodes,input=document.createElement('input');input.id='fragment-input';
fragment.appendChild(input);
if(fragment.nodeType!==11||input.parentNode!==fragment||input.getRootNode()!==fragment||input.form!==null)throw 'genuine detached parent';
if(input.name!==''||input.value!==''||input.defaultValue!=='')throw 'bare native state';
input.setAttribute('type','text');input.name='q';input.defaultValue='initial';input.value='edited';input.defaultValue='reset';
if(input.value!=='edited'||input.defaultValue!=='reset'||input.name!=='q'||input.isConnected)throw 'detached dirty/default state';
"#);
    let input = id(&doc, "fragment-input");
    assert_eq!(forms.controls[&input].kind, Kind::Text);
    assert_eq!(forms.controls[&input].owner, None);
    assert!(forms.controls[&input].dirty_value);
    let editor = &mut forms.controls.get_mut(&input).unwrap().value;
    editor.cursor = 1; editor.anchor = 4; editor.offset = 1;
    run(&mut doc, &mut forms, &mut page, r#"
if(document.getElementById('host').appendChild(fragment)!==fragment||list.length!==0||fragment.parentNode!==null)throw 'donor splice';
if(input.parentNode!==document.getElementById('host')||input.getRootNode()!==document||!input.isConnected||input.form!==document.getElementById('f'))throw 'connected native owner';
if(input.value!=='edited'||input.defaultValue!=='reset')throw 'splice replaced editor';
"#);
    assert_eq!(forms.controls[&input].owner, Some(id(&doc, "f")));
    assert_eq!((forms.controls[&input].value.cursor, forms.controls[&input].value.anchor, forms.controls[&input].value.offset), (1, 4, 1));
    assert_eq!(controls(&forms).into_iter().find(|row| row.0 == neighbor), Some(preserved));
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=neighbor+kept&q=edited"));
}

#[test]
fn created_text_input_fragment_transfers_keep_one_native_editor_until_document_insertion() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var first=new DocumentFragment(),second=document.createDocumentFragment(),input=document.createElement('input');input.id='transfer-input';
first.appendChild(input);input.type='text';input.name='transfer';input.defaultValue='default';input.value='moved';
"#);
    let input = id(&doc, "transfer-input");
    let count = forms.controls.len();
    let editor = &mut forms.controls.get_mut(&input).unwrap().value;
    editor.cursor = 1; editor.anchor = 4; editor.offset = 1;
    let detached = controls(&forms);
    run(&mut doc, &mut forms, &mut page, r#"
second.appendChild(input);
if(first.childNodes.length!==0||input.parentNode!==second||input.getRootNode()!==second||input.form!==null)throw 'ordinary fragment transfer';
first.appendChild(second);
if(second.childNodes.length!==0||input.parentNode!==first||input.getRootNode()!==first||input.form!==null)throw 'fragment donor transfer';
"#);
    assert_eq!(controls(&forms), detached);
    run(&mut doc, &mut forms, &mut page, "document.getElementById('destination').appendChild(first);if(first.childNodes.length!==0||input.form!==document.getElementById('g')||input.getRootNode()!==document||input.value!=='moved'||input.defaultValue!=='default')throw 'final native transfer';");
    assert_eq!(forms.controls.len(), count);
    assert_eq!(forms.controls[&input].owner, Some(id(&doc, "g")));
    assert!(forms.controls[&input].dirty_value);
    assert_eq!((forms.controls[&input].value.cursor, forms.controls[&input].value.anchor, forms.controls[&input].value.offset), (1, 4, 1));
    assert_eq!(query(&doc, &forms, "g").as_deref(), Some("transfer=moved"));
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=original"));
}

#[test]
fn created_text_input_fragment_internal_fresh_payload_splice_checks_combined_retained_limit() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, "document.getElementById('host').innerHTML='<span id=old>old</span>';var donor=new DocumentFragment(),a=document.createElement('input'),b=document.createElement('input');a.id='a';b.id='b';");
    let donor = doc.nodes.iter().position(|node| matches!(node.kind, NodeKind::DocumentFragment)).unwrap();
    let host = id(&doc, "host");
    let inputs = [id(&doc, "a"), id(&doc, "b")];
    // Internal topology only: public append already admits each input. Raw
    // nonempty attributes let this control exercise admission during a splice.
    for (node, name, value) in [(inputs[0], "qa", "one"), (inputs[1], "qb", "two")] {
        let NodeKind::Element { attrs, .. } = &mut doc.nodes[node].kind else { unreachable!() };
        let before=attrs.capacity()*size_of::<crate::html::Attribute>()+attrs.iter().map(crate::html::Attribute::owned_bytes).sum::<usize>();
        for (key, text) in [("name", name), ("value", value)] {
            attrs.push(crate::html::Attribute { name: crate::html::AttributeName::unqualified(key.into()), value: text.into() });
        }
        page.state.retained+=attrs.capacity()*size_of::<crate::html::Attribute>()+attrs.iter().map(crate::html::Attribute::owned_bytes).sum::<usize>()-before;
        page.state.tree.parents[node] = Some(donor);
    }
    let old_links=child_link_bytes(&doc.nodes[donor].children);
    doc.nodes[donor].children = inputs.to_vec();
    page.state.retained=page.state.retained-old_links+child_link_bytes(&doc.nodes[donor].children);
    page.state.dirty = true;
    page.state.rebuild(&doc).unwrap();
    let original = controls(&forms);
    let children = [donor, host].map(|node| doc.nodes[node].children.clone());
    let parents = page.state.tree.parents.clone();
    let connected = page.state.dom.connected.clone();
    let retained = page.state.retained;
    let commits = page.state.dom_commits;
    let one_native = 2 + 3 + 3 + 3 * std::mem::size_of::<char>();
    let links=(doc.nodes[host].children.len()+inputs.len())*size_of::<usize>()-child_link_bytes(&doc.nodes[host].children);
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    bridge.doc.nodes[donor].namespace = crate::html::Namespace::UnknownForeign;
    assert!(bridge.prepare_created_input_plan(inputs[0], None, None).is_err(), "A fragment kind cannot bypass unknown foreign provenance");
    bridge.doc.nodes[donor].namespace = crate::html::Namespace::None;
    let staged = bridge.prepare_created_input_plan(inputs[0], None, None).unwrap();
    assert_eq!(staged.retained_bytes(), one_native, "Fresh admission accepts a genuine detached fragment ancestor");
    drop(staged);
    assert_eq!(controls(bridge.forms), original);
    bridge.state.retained_limit = retained + 2 * one_native + links - 1;
    assert!(bridge.splice_document_fragment(host, "appendChild", &[Value::Host(node_handle(donor))]).is_err());
    assert_eq!([donor, host].map(|node| bridge.doc.nodes[node].children.clone()), children);
    assert_eq!(bridge.state.tree.parents, parents);
    assert_eq!(bridge.state.dom.connected, connected);
    assert_eq!(controls(bridge.forms), original);
    assert_eq!(bridge.state.retained, retained);
    assert_eq!(bridge.state.dom_commits, commits);
    assert!(!bridge.state.images.has_changes());
    drop(bridge);
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.take_dynamic_stylesheets().is_empty());
    assert!(page.take_image_changes().2.is_empty());
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    bridge.state.retained_limit = retained + 2 * one_native + links;
    bridge.splice_document_fragment(host, "appendChild", &[Value::Host(node_handle(donor))]).unwrap();
    assert!(bridge.doc.nodes[donor].children.is_empty());
    assert_eq!(&bridge.doc.nodes[host].children[children[1].len()..], &inputs);
    assert_eq!(bridge.state.retained, retained + 2 * one_native + links);
    for (node, name, value) in [(inputs[0], "qa", "one"), (inputs[1], "qb", "two")] {
        let control = &bridge.forms.controls[&node];
        assert_eq!(control.kind, Kind::Text);
        assert_eq!(control.name, name);
        assert_eq!(control.value.text(), value);
        assert_eq!(bridge.forms.text_default_value(node).unwrap(), value);
        assert_eq!(control.owner, Some(id(bridge.doc, "f")));
        assert!(!control.dirty_value);
        assert!(bridge.state.dom.connected[node]);
        assert_eq!(bridge.state.tree.parents[node], Some(host));
    }
}

#[test]
fn detached_file_input_type_and_filename_stay_separate_from_form_editors() {
    let (mut doc, mut forms, mut page) = fixture();
    let before = controls(&forms);
    run(&mut doc, &mut forms, &mut page, r#"
var probe=document.createElement('input'), conversions=0;
var watch=new MutationObserver(function(){});
watch.observe(probe,{attributes:true,attributeOldValue:true});
probe.type={toString:function(){conversions++;return 'FiLe';}};
var records=watch.takeRecords();
if(conversions!==1||records.length!==1||records[0].attributeName!=='type'||
   probe.type!=='file'||probe.getAttribute('type')!=='FiLe'||probe.form!==null)throw 'file transition';
probe.setAttribute('accept','image/*');
probe.multiple=true;
probe.name='upload';
probe.setAttribute('value','initial');
if(!probe.multiple||probe.name!=='upload'||probe.defaultValue!=='initial'||probe.value!=='')throw 'file metadata';
probe.defaultValue='new';
probe.value=null;
probe.value='';
watch.takeRecords();
var rejected=false;
try{probe.value='not-selected';}catch(e){rejected=e.name==='InvalidStateError';}
if(!rejected||probe.value!==''||probe.defaultValue!=='new'||watch.takeRecords().length)throw 'filename write';
if(probe.checked||probe.indeterminate)throw 'file check state';
if(probe.selectionStart!==null||probe.selectionEnd!==null)throw 'file selection';
var other=document.createElement('input');
other.setAttributeNS(null,'type','FILE');
if(other.type!=='file'||other.value!=='')throw 'attribute transition';
other.setAttribute('type','file');
other.removeAttribute('type');
if(other.type!=='text'||other.hasAttribute('type'))throw 'back to text';
"#);
    assert_eq!(controls(&forms), before);
    run(&mut doc, &mut forms, &mut page, r#"
probe.type='search';
if(probe.selectionStart!==0||probe.selectionEnd!==0)throw 'new selection';
if(probe.type!=='search'||probe.value!=='new'||probe.defaultValue!=='new')throw 'restore default';
if(probe.selectionStart!==0||probe.selectionEnd!==0)throw 'selection changed on read';
for(var rename of [true,false]){
    var restored=document.createElement('input');
    restored.type='file';
    restored.defaultValue='abc';
    restored.type='text';
    if(rename)restored.name='updated';
    document.getElementById('host').appendChild(restored);
    if(restored.selectionStart!==0||restored.selectionEnd!==0||restored.value!=='abc')
        throw 'initial selection after connection';
}
"#);
}

#[test]
fn detached_file_input_cancel_handler_uses_normal_event_dispatch() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var file=document.createElement('input'), log='';
file.type='file';
if(!('oncancel' in file)||file.oncancel!==null)throw 'missing cancel slot';
file.oncancel=function(){log+='old';};
file.addEventListener('cancel',function(){log+='b';});
function replacement(e){
    if(this!==file||e.target!==file||e.type!=='cancel'||e.isTrusted)throw 'cancel event';
    log+='a';
}
file.oncancel=replacement;
if(file.oncancel!==replacement||log!=='')throw 'cancel registration';
file.dispatchEvent(new Event('cancel'));
if(log!=='ab')throw 'cancel order';
file.oncancel=null;
file.dispatchEvent(new Event('cancel'));
if(log!=='abb'||file.oncancel!==null||file.value!=='')throw 'cancel removal';
file.oncancel=replacement;
file.oncancel=false;
if(file.oncancel!==null)throw 'cancel primitive';
"#);
}

#[test]
fn created_file_input_connection_tracks_ownership_without_selection_or_upload() {
    let (mut doc, mut forms, mut page) = fixture();
    let before = forms.controls.len();
    run(&mut doc, &mut forms, &mut page, r#"
var upload=document.createElement('input'), fired=0;
upload.type='file';
upload.id='upload';
upload.name='attachment';
upload.defaultValue='not-selected';
upload.oncancel=function(){fired++;};
document.getElementById('host').appendChild(upload);
if(!upload.isConnected||upload.form!==document.getElementById('f')||upload.value!==''||
   upload.defaultValue!=='not-selected'||fired)throw 'file connection';
var refused=false;
try{upload.value='blocked';}catch(e){refused=e.name==='InvalidStateError';}
if(!refused||upload.value!==''||fired)throw 'file write';
"#);
    let node = id(&doc, "upload");
    assert_eq!(forms.controls.len(), before + 1);
    let c = &forms.controls[&node];
    assert_eq!(c.kind, Kind::Unsupported);
    assert!(!c.focusable());
    assert!(c.value.chars.is_empty());
    let base = current();
    assert!(forms.submit_request(&doc, id(&doc, "f"), None, &base, &base).is_err());
    run(&mut doc, &mut forms, &mut page, r#"
document.getElementById('destination').appendChild(upload);
if(upload.form!==document.getElementById('g')||upload.value!==''||fired)throw 'file move';
upload.remove();
if(upload.isConnected||upload.form!==null||upload.value!==''||fired)throw 'file removal';
"#);
    assert_eq!(forms.controls.len(), before + 1);
    assert_eq!(forms.controls[&node].owner, None);
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=original"));
}

#[test]
fn created_text_input_interaction_handlers_dispatch_in_registration_order() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var host=document.getElementById('host'), field=document.createElement('input'), log='';
host.appendChild(field);
if(!('onmousedown' in host)||host.onmousedown!==null||field.onpointerdown!==null||
   field.ontouchstart!==null||field.ondrop!==null||field.onwheel!==null)throw 'interaction slots';
host.onmousedown=function(){log+='old';};
host.addEventListener('mousedown',function(){log+='b';});
function replacement(e){
    if(this!==host||e.target!==field||e.currentTarget!==host||e.isTrusted)throw 'mouse target';
    log+='a';
}
host.onmousedown=replacement;
field.onpointerdown=function(){log+='p';};
field.ontouchstart=function(){log+='t';};
if(log!==''||host.onmousedown!==replacement)throw 'interaction registration';
field.dispatchEvent(new Event('mousedown',{bubbles:true}));
field.dispatchEvent(new Event('pointerdown'));
field.dispatchEvent(new Event('touchstart'));
if(log!=='abpt')throw 'interaction order';
host.onmousedown=false;
field.onpointerdown=null;
field.dispatchEvent(new Event('mousedown',{bubbles:true}));
field.dispatchEvent(new Event('pointerdown'));
if(log!=='abptb'||host.onmousedown!==null||field.onpointerdown!==null)throw 'interaction removal';
"#);
}

#[test]
fn created_text_input_editing_hints_mutate_attributes_without_editing_text() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var search=document.createElement('input'), changes=0;
search.type='search';
search.name='q';
search.defaultValue='MiXeD';
search.addEventListener('input',function(){changes++;});
var watch=new MutationObserver(function(){});
watch.observe(search,{attributes:true,attributeOldValue:true});
search.setAttribute('autoCorrect','off');
search.setAttribute('autocapitalize','none');
search.setAttribute('spellcheck','false');
search.setAttribute('inputmode','search');
search.setAttribute('enterkeyhint','search');
search.setAttribute('writingsuggestions','false');
var records=watch.takeRecords();
if(records.length!==6||records[0].attributeName!=='autocorrect'||records[0].oldValue!==null)
    throw 'editing hint mutations';
document.getElementById('host').appendChild(search);
if(search.getAttribute('autocorrect')!=='off'||search.getAttribute('autocapitalize')!=='none'||
   search.getAttribute('spellcheck')!=='false'||search.getAttribute('inputmode')!=='search'||
   search.getAttribute('enterkeyhint')!=='search'||search.getAttribute('writingsuggestions')!=='false')
    throw 'editing hint attributes';
search.setAttribute('autocorrect','on');
search.removeAttribute('autocorrect');
records=watch.takeRecords();
if(records.length!==2||records[0].oldValue!=='off'||records[1].oldValue!=='on'||
   search.hasAttribute('autocorrect')||changes||search.value!=='MiXeD'||search.defaultValue!=='MiXeD')
    throw 'editing hint effects';
"#);
    assert_eq!(query(&doc, &forms, "f").as_deref(), Some("neighbor=original&q=MiXeD"));
}

#[test]
fn created_text_input_clipboard_handlers_receive_only_dispatched_events() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var field=document.createElement('input'), log='';
if(!('onpaste' in field)||field.onpaste!==null||field.oncopy!==null||field.oncut!==null||
   field.onbeforeinput!==null||field.onkeypress!==null)throw 'editing slots';
function observe(e){
    if(this!==field||e.target!==field||e.isTrusted)throw 'editing target';
    log+=e.type;
    e.preventDefault();
}
field.oncopy=observe;
field.oncut=observe;
field.onpaste=observe;
field.onbeforeinput=observe;
field.onkeypress=observe;
field.oninput=function(){log+='unexpected';};
if(log!==''||field.onpaste!==observe)throw 'detached registration';
if(field.dispatchEvent(new Event('paste',{cancelable:true}))||log!=='paste'||field.value!=='')
    throw 'detached paste';
field.value='unchanged';
document.getElementById('host').appendChild(field);
for(var kind of ['copy','cut','paste','beforeinput','keypress']){
    if(field.dispatchEvent(new Event(kind,{cancelable:true})))throw 'editing cancellation';
}
field.onpaste=null;
if(!field.dispatchEvent(new Event('paste',{cancelable:true})))throw 'editing removal';
if(log!=='pastecopycutpastebeforeinputkeypress'||field.value!=='unchanged')throw 'editing effects';
"#);
}

#[test]
fn created_text_input_container_scroll_handlers_use_the_current_target() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var box=document.createElement('div'), field=document.createElement('input'), log='';
if(!('onscroll' in box)||box.onscroll!==null||box.onscrollend!==null)throw 'scroll slots';
box.onscroll=function(){log+='old';};
box.addEventListener('scroll',function(){log+='second';});
function onScroll(e){
    if(this!==box||e.target!==box||e.currentTarget!==box||e.isTrusted)throw 'scroll target';
    log+=e.type;
}
box.onscroll=onScroll;
box.onscrollend=onScroll;
box.appendChild(field);
document.getElementById('host').appendChild(box);
field.dispatchEvent(new Event('scroll'));
if(log!==''||box.onscroll!==onScroll)throw 'unexpected scroll';
box.dispatchEvent(new Event('scroll'));
box.dispatchEvent(new Event('scrollend'));
if(log!=='scrollsecondscrollend')throw 'scroll order';
box.onscroll=null;
box.onscrollend=false;
box.dispatchEvent(new Event('scroll'));
box.dispatchEvent(new Event('scrollend'));
if(log!=='scrollsecondscrollendsecond'||box.onscrollend!==null)throw 'scroll removal';
"#);
}
