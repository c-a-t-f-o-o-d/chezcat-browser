use super::*;

const HELPERS: &str = r#"
var order, out;
function seen(label, text) { return { toString: function () { order.push(label); if (text === undefined) throw new RangeError(label); return text; } }; }
function outcome(run) {
    order = [];
    var result;
    try { result = run(); result = result && result.nodeType === 2 ? "attr " + result.name + "=" + result.value : result === undefined ? "undefined" : JSON.stringify(result); }
    catch (error) { result = error.name; }
    out.push(order.join("") + ":" + result);
}
function attributes(element) { return Array.prototype.map.call(element.attributes, function (a) { return (a.namespaceURI || "") + "|" + a.name + "=" + a.value; }).join(); }
"#;

/// Runs a script that pushes to `out`, and returns that list.
fn run(source: &str) -> Vec<String> {
    let mut doc = crate::html::parse("<!DOCTYPE html><html><body><form id=f><input id=one name=getAttribute><input id=two name=toggleAttribute></form><p id=p Title=t>a</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://example.test/page", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let outcome = page.console_eval(&mut doc, &mut forms, &format!("{HELPERS}out=[];{source};out=out.join('\\n');"));
    assert_eq!(outcome.errors, 0, "{:?}", page.state.logs.last());
    match page.runtime.global_for_test("out") {
        Some(Value::String(text)) => text.split('\n').map(str::to_owned).collect(),
        other => panic!("{:?}", other.is_some()),
    }
}

#[test]
fn arguments_convert_from_left_to_right_before_any_check() {
    assert_eq!(run(r#"
        var p = document.getElementById("p"), text = p.firstChild;
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), seen("q", "x:a"), seen("v", "1")); });
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), seen("q"), seen("v", "1")); });
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), seen("q", "a b"), seen("v")); });
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), seen("q", "a b"), seen("v", "1")); });
        outcome(function () { return p.setAttributeNS(seen("n", ""), seen("q", "x:a"), seen("v", "1")); });
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), seen("q", "a")); });
        outcome(function () { return p.setAttributeNS(seen("n", "urn:a"), Symbol(), seen("v", "1")); });
        outcome(function () { return Element.prototype.setAttributeNS.call(text, seen("n", "urn:a"), seen("q", "a"), seen("v", "1")); });
        outcome(function () { return p.setAttribute(seen("q", "a b"), seen("v", "1")); });
        outcome(function () { return p.setAttribute(seen("q", "b"), seen("v")); });
        outcome(function () { return p.toggleAttribute(seen("q", "data-c"), seen("f", "")); });
        outcome(function () { return p.getAttributeNS(seen("n", "urn:a"), seen("q", "a"), seen("x")); });
        out.push(attributes(p));
    "#), [
        "nqv:undefined", "nq:RangeError", "nqv:RangeError", "nqv:InvalidCharacterError", "nqv:NamespaceError", ":TypeError",
        "n:TypeError", ":TypeError", "qv:InvalidCharacterError", "qv:RangeError", "q:true", "nq:\"1\"",
        "|id=p,|title=t,urn:a|x:a=1,|data-c=",
    ]);
}

const EVERY_METHOD: &str = r#"
    function every(element) {
        outcome(function () { return element.hasAttributes(); });
        outcome(function () { return element.getAttributeNames(); });
        outcome(function () { return element.getAttribute("ID"); });
        outcome(function () { return element.getAttribute("missing"); });
        outcome(function () { return element.hasAttribute("id"); });
        outcome(function () { return element.getAttributeNS(null, "id"); });
        outcome(function () { return element.getAttributeNS(undefined, "id"); });
        outcome(function () { return element.hasAttributeNS("", "id"); });
        outcome(function () { return element.hasAttributeNS("null", "id"); });
        outcome(function () { return element.getAttributeNode("id"); });
        outcome(function () { return element.getAttributeNodeNS(null, "id"); });
        outcome(function () { return element.setAttribute("Data-A", null); });
        outcome(function () { return element.setAttributeNS("urn:b", "b:c", undefined); });
        outcome(function () { return element.toggleAttribute("data-t"); });
        outcome(function () { return element.toggleAttribute("data-t", undefined); });
        outcome(function () { return element.toggleAttribute("data-t", 1); });
        outcome(function () { return element.toggleAttribute("a b"); });
        outcome(function () { return element.removeAttribute("data-a"); });
        outcome(function () { return element.removeAttributeNS("urn:b", "c"); });
        outcome(function () { return element.getAttribute(); });
        outcome(function () { return element.removeAttributeNS("a"); });
        out.push(attributes(element));
    }
"#;

#[test]
fn the_methods_work_on_page_and_detached_elements() {
    let expected = |names: &str, upper: &str, last: &str| [
        ":true", names, upper, ":null", ":true", ":\"p\"", ":\"p\"", ":true", ":false", ":attr id=p", ":attr id=p", ":undefined", ":undefined",
        ":true", ":false", ":true", ":InvalidCharacterError", ":undefined", ":undefined", ":TypeError", ":TypeError", last,
    ].map(str::to_owned);
    assert_eq!(run(&format!("{EVERY_METHOD}every(document.getElementById('p'));")),
        expected(r#":["id","title"]"#, ":\"p\"", "|id=p,|title=t,|data-t="));
    assert_eq!(run(&format!("{EVERY_METHOD}var other=document.implementation.createHTMLDocument('');var inner=other.createElement('p');inner.setAttribute('id','p');other.body.appendChild(inner);every(inner);")),
        expected(r#":["id"]"#, ":\"p\"", "|id=p,|data-t="));
    // Names keep their case outside HTML, so the first name stays.
    assert_eq!(run(&format!("{EVERY_METHOD}var plain=document.createElementNS('urn:x','g');plain.setAttribute('id','p');every(plain);")),
        expected(r#":["id"]"#, ":null", "|id=p,|Data-A=null,|data-t="));
}

#[test]
fn a_receiver_must_be_an_element() {
    let names = "hasAttributes getAttributeNames getAttribute getAttributeNS setAttribute setAttributeNS removeAttribute removeAttributeNS \
        toggleAttribute hasAttribute hasAttributeNS getAttributeNode getAttributeNodeNS";
    let source = format!(r#"
        "{names}".split(" ").forEach(function (name) {{
            [document, document.createTextNode("a"), document.createAttribute("a"), window, null, {{}}, Element.prototype].forEach(function (receiver) {{
                outcome(function () {{ return Element.prototype[name].call(receiver, seen("1", "a"), seen("2", "a"), seen("3", "a")); }});
            }});
        }});
    "#);
    assert_eq!(run(&source), vec![":TypeError"; 13 * 7]);
}

#[test]
fn a_named_form_control_hides_a_method_of_its_form_only() {
    assert_eq!(run(r#"
        var f = document.getElementById("f");
        out.push([f.getAttribute === document.getElementById("one"), f.toggleAttribute === document.getElementById("two"), typeof f.hasAttribute].join());
        outcome(function () { return Element.prototype.getAttribute.call(f, "id"); });
        outcome(function () { return Element.prototype.toggleAttribute.call(f, "data-x"); });
        out.push([f.hasAttribute("data-x"), "getAttribute" in f, "setAttribute" in f].join());
    "#), ["true,true,function", ":\"f\"", ":true", "true,true,true"]);
}

#[test]
fn elements_of_an_initial_child_document_answer_reads() {
    assert_eq!(run(r#"
        var frame = document.createElement("iframe"); frame.hidden = true; document.body.appendChild(frame); var body = frame.contentWindow.document.body;
        outcome(function () { return body.hasAttributes(); });
        outcome(function () { return body.getAttributeNames(); });
        outcome(function () { return body.getAttribute("id"); });
        outcome(function () { return body.hasAttribute(seen("q", "id")); });
        outcome(function () { return body.getAttributeNS(null, "id"); });
        outcome(function () { return body.hasAttributeNS(null, "id"); });
    "#), [":false", ":[]", ":null", "q:false", ":null", ":false"]);
}

#[test]
fn unpaired_surrogates_reach_the_attribute_unchanged() {
    assert_eq!(run(r#"
        var p = document.getElementById("p");
        p.setAttribute("title", "\udc00b");
        out.push([p.getAttribute("title") === "\udc00b", p.hasAttribute("title\ud800"), p.getAttributeNS("urn:\ud800", "title"), p.getAttributeNS(null, "title") === "\udc00b"].join());
    "#), ["true,false,,true"]);
}

#[test]
fn a_page_sees_the_methods_as_before() {
    assert_eq!(run(r#"
        var methods = ["getAttribute", "setAttributeNS", "toggleAttribute", "getAttributeNames"];
        methods.forEach(function (name) {
            var d = Object.getOwnPropertyDescriptor(Element.prototype, name);
            out.push([d.value.name, d.value.length, d.writable, d.enumerable, d.configurable, "prototype" in d.value].join());
        });
        var p = document.getElementById("p");
        p.getAttribute = 1; out.push([p.getAttribute, delete p.getAttribute, p.getAttribute("id")].join());
        Element.prototype.hasAttribute = function () { return "own"; }; out.push(p.hasAttribute("id"));
        outcome(function () { return p.toggleAttribute("id"); });
    "#), ["getAttribute,1,true,true,true,false", "setAttributeNS,3,true,true,true,false", "toggleAttribute,1,true,true,true,false",
        "getAttributeNames,0,true,true,true,false", "1,true,p", "own", ":false"]);
}

#[test]
fn slot_reflects_its_attribute() {
    assert_eq!(run(r#"
        var p = document.getElementById("p"), d = Object.getOwnPropertyDescriptor(Element.prototype, "slot");
        out.push([d.get.name, d.get.length, d.set.name, d.set.length, d.enumerable, d.configurable, p.hasOwnProperty("slot"), "slot" in p].join());
        outcome(function () { return p.slot; });
        outcome(function () { return p.slot = seen("v", "a"); });
        outcome(function () { return p.slot = seen("v"); });
        outcome(function () { return d.set.call(p); });
        outcome(function () { return d.get.call(p); });
        outcome(function () { p.slot = null; return p.getAttribute("slot"); });
        outcome(function () { return d.set.call(document, seen("v", "a")); });
        outcome(function () { return d.get.call(p.firstChild); });
        var f = document.getElementById("f"), named = document.createElement("input");
        named.setAttribute("name", "slot"); f.appendChild(named);
        outcome(function () { f.slot = "x"; return [f.slot === named, d.get.call(f), Element.prototype.getAttribute.call(f, "slot")]; });
        var frame = document.createElement("iframe"); frame.hidden = true; document.body.appendChild(frame);
        var body = frame.contentWindow.document.body;
        outcome(function () { return d.get.call(body); });
        var other = document.implementation.createHTMLDocument("").body;
        outcome(function () { other.slot = "y"; return [other.slot, other.getAttribute("slot")]; });
        var records = 0, watch = new MutationObserver(function () {}); watch.observe(p, { attributes: true });
        p.slot = "z"; out.push(watch.takeRecords().map(function (r) { return r.attributeName; }).join());
    "#), ["get slot,0,set slot,1,true,true,false,true", ":\"\"", "v:{}", "v:RangeError", ":undefined", ":\"undefined\"", ":\"null\"",
        ":TypeError", ":TypeError", ":[true,\"x\",\"x\"]", ":\"\"", ":[\"y\",\"y\"]", "slot"]);
}
