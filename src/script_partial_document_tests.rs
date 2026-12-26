use super::*;
use crate::html::parse_loaded_document_with_scripting;

/// Start a page whose scripts all come from its markup.
fn load(markup: &str) -> (Document, Forms, Page) {
    let mut doc = parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let scripts: Vec<_> = (0..doc.nodes.len()).filter(|&node| doc.nodes.logs_script(node)).map(|node| {
        let source = doc.nodes[node].children.iter().map(|&child| match &doc.nodes[child].kind { NodeKind::Text(text) => text.as_str(), _ => "" }).collect();
        Script { node, source, label: format!("inline node {node}").into() }
    }).collect();
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://partial.test/", &crate::navigation::Location::home()).unwrap());
    let outcome = page.start(&mut doc, &mut forms, &scripts);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

/// Run the markup in a page, and again after a script has written, when the
/// parser goes on by itself. `ids` offers the elements by their identifiers.
/// Returns what the scripts noted.
fn notes(markup: &str) -> String {
    let markup = markup.replace("<script>", "<script>with(ids){").replace("</script>", "}</script>");
    let [first, written] = ["", "<script>document.write('')</script>"].map(|write| load(&format!("<!doctype html><title></title><body><script>var log=[];\
        function note(){{log.push([].map.call(arguments,String).join(' '))}}onload=function(){{document.title=log.join(' | ')}};\
        var ids=new Proxy({{}},{{has:function(t,k){{return typeof k==='string'&&!!document.getElementById(k)}},get:function(t,k){{return typeof k==='string'?document.getElementById(k):undefined}}}})\
        </script>{write}{markup}")).0.title);
    assert_eq!(first, written, "{markup}");
    first
}

#[test]
fn a_radio_button_joins_its_group_when_the_parser_reaches_it() {
    let form = |script: &str| notes(&format!("<form id=f><input type=radio name=r id=a checked><script>{script}</script><input type=radio name=r id=b checked><script>note(a.checked,b.checked)</script>\
        <input type=radio name=r id=c><input type=radio name=s id=d checked></form><script>note(a.checked,b.checked,c.checked,d.checked)</script>"));
    assert_eq!(form("note(a.checked,typeof b)"), "true undefined | false true | false true false true");
    assert_eq!(form("a.checked=false;f.reset();note(a.checked)"), "true | false true | false true false true");
    // A choice of a script holds until a checked button comes.
    let chosen = notes("<input type=radio name=r id=a><input type=radio name=r id=b checked><script>a.checked=true;note(a.checked,b.checked)</script><input type=radio name=r id=c><script>note(a.checked,b.checked,c.checked)</script>");
    assert_eq!(chosen, "true false | true false false");
    // The script takes the name away, so the later button is alone.
    assert_eq!(notes("<input type=radio name=r id=a checked><script>a.name='other'</script><input type=radio name=r id=b checked><script>note(a.checked,b.checked)</script>"), "true true");
}

#[test]
fn a_control_finds_its_form_when_the_parser_reaches_it() {
    assert_eq!(notes("<input id=i form=f name=n value=1><script>note(i.form)</script><form id=f><input id=j></form><script>note(i.form.id,j.form.id,f.length)</script>"), "null | f f 2");
    assert_eq!(notes("<form id=f><input name=a value=1><script>note([...new FormData(f)].join(),f.length,f.checkValidity())</script><input name=b value=2><input name=c required></form><script>note([...new FormData(f)].join(),f.length,f.checkValidity())</script>"),
        "a,1 1 true | a,1,b,2,c, 3 false");
    // The parser moves the paragraph with its field out of the bold element.
    assert_eq!(notes("<form id=f><b><p><input id=i><script>note(i.form.id)</script></b>x</p></form><script>note(i.form.id,i.parentNode.nodeName)</script>"), "f | f B");
}

#[test]
fn a_list_has_the_options_that_the_parser_has_reached() {
    let list = |script: &str| notes(&format!("<select id=s><option>1<script>{script};note(s.options.length,s.selectedIndex,s.value)</script><option>2<option selected>3</select><script>note(s.options.length,s.value)</script>"));
    assert_eq!(list("0"), "1 0 1 | 3 3");
    assert_eq!(list("s.selectedIndex=-1"), "1 -1 | 3 3");
    // Without a selected option later the choice stays.
    assert_eq!(notes("<select id=s><option>1<option>2<script>s.selectedIndex=1</script><option>3</select><script>note(s.options.length,s.value)</script>"), "3 2");
    assert_eq!(notes("<select id=s><option>1<script>s.selectedIndex=-1</script><option>2</select><script>note(s.value)</script>"), "1");
}

#[test]
fn a_button_shows_the_text_that_the_parser_has_reached() {
    let (doc, forms, _) = load("<!doctype html><title></title><body><button id=b>one<script>1</script> two</button><button>three</button>");
    let captions: Vec<_> = forms.controls.iter().map(|(&node, control)| (tag(&doc, node), control.caption.as_str())).collect();
    assert_eq!(captions, [("button", "one two"), ("button", "three")]);
}

#[test]
fn observers_hear_of_text_and_attributes_that_the_parser_adds() {
    let watch = "new MutationObserver(function(list){for(var r of list)note(r.type,r.target.nodeName,r.attributeName,r.oldValue===null?'none':'['+r.oldValue+']',r.addedNodes.length)}).observe(document,";
    let text = |options: &str| notes(&format!("<table id=t>a<script>{watch}{{subtree:true,{options}}})</script>b&amp;c<tr></table>"));
    assert_eq!(text("characterData:true,characterDataOldValue:true"), "characterData #text null [a] 0");
    assert_eq!(text("characterData:true"), "characterData #text null none 0");
    assert_eq!(notes(&format!("<p id=t>a<script>{watch}{{subtree:true,characterData:true}})</script>b&amp;c</p>")), "", "a new node has no old text");
    let page = |options: &str| notes(&format!("<p>a</p><script>{watch}{{subtree:true,{options}}})</script></body><html lang=x class=y><body dir=ltr>"));
    assert_eq!(page("attributes:true,attributeOldValue:true"), "attributes HTML lang none 0 | attributes HTML class none 0 | attributes BODY dir none 0");
    assert_eq!(page("attributeFilter:['dir']"), "attributes BODY dir none 0");
}

#[test]
fn a_node_iterator_leaves_a_node_that_the_parser_moves() {
    let walk = |script: &str| notes(&format!("<div id=r><b id=b><p id=p><i id=i></i>1<script>var it=document.createNodeIterator(r,1);while(it.referenceNode!==i)it.nextNode();{script}note(it.referenceNode.id,it.pointerBeforeReferenceNode)</script></b>2</p></div>\
        <script>note(it.referenceNode.id||it.referenceNode.nodeName,it.pointerBeforeReferenceNode,p.parentNode.id)</script>"));
    // It stood after a node of the paragraph, so it goes to the one before it.
    assert_eq!(walk(""), "i false | b false r");
    // It stood before the node, and nothing follows the paragraph.
    assert_eq!(walk("it.previousNode();"), "i true | b false r");
}
