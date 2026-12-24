//! Trees that a script builds through innerHTML in contexts with rules of their own.
use super::*;

fn run(markup: &str, source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let outcome = page.start(&mut doc, &mut forms, &[Script { node: 0, source: source.into(), label: "fragment trees".into() }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

#[test]
fn fragment_trees_table_contexts_imply_sections_and_move_text() {
    run("<table id=table></table><table><tbody id=body></tbody></table><table><tbody><tr id=row></tr></tbody></table><div id=box></div>", r#"
function set(id, source, expected) {
  var node = document.getElementById(id); node.innerHTML = source;
  if (node.innerHTML !== expected) throw id + ' ' + source + ' gave ' + node.innerHTML;
}
set('table', '<tr><td>a<td>b', '<tbody><tr><td>a</td><td>b</td></tr></tbody>');
set('table', '<caption>a</caption><col><tr><th>b', '<caption>a</caption><colgroup><col></colgroup><tbody><tr><th>b</th></tr></tbody>');
set('body', '<td>a<tr><td>b', '<tr><td>a</td></tr><tr><td>b</td></tr>');
set('row', '<td>a</td></table><td>b', '<td>a</td><td>b</td>');
set('box', '<td>a</td><tr>b', 'ab');
set('box', '<table>x<b>y</b><tr><td>z</table>', 'x<b>y</b><table><tbody><tr><td>z</td></tr></tbody></table>');
var cell = document.getElementById('table').querySelector('th');
if (cell.parentNode.parentNode.parentNode.id !== 'table' || cell.parentNode !== cell.parentNode.parentNode.firstChild) throw 'row owner';
"#);
}

#[test]
fn fragment_trees_repair_formatting_and_keep_foreign_names() {
    run("<div id=box></div>", r#"
var box = document.getElementById('box');
function set(source, expected) { box.innerHTML = source; if (box.innerHTML !== expected) throw source + ' gave ' + box.innerHTML; }
set('<b>1<i>2</b>3</i>', '<b>1<i>2</i></b><i>3</i>');
set('<a>1<div>2</a>3</div>', '<a>1</a><div><a>2</a>3</div>');
set('<p>a<div>b', '<p>a</p><div>b</div>');
set('</p>x', '<p></p>x');
set('<svg><g><p>x', '<svg><g></g></svg><p>x</p>');
if (box.lastChild.namespaceURI !== 'http://www.w3.org/1999/xhtml' || box.firstChild.firstChild.namespaceURI !== 'http://www.w3.org/2000/svg') throw 'namespaces';
"#);
}

#[test]
fn fragment_trees_failed_input_changes_nothing() {
    let (mut doc, mut forms, mut page) = run("<div id=box><b>held</b></div>", "");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("box")).unwrap();
    let before = (doc.nodes.len(), doc.nodes[node].children.clone());
    let deep = "<div>".repeat(300);
    let wide = "<b></b>".repeat(20_001);
    for source in [&deep, &wide] {
        assert!(Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }.set_inner_html(node, source).is_err());
        assert_eq!((doc.nodes.len(), &doc.nodes[node].children), (before.0, &before.1));
    }
    let outcome = page.console_eval(&mut doc, &mut forms, "var box=document.getElementById('box');box.innerHTML='<i>new</i>';if(box.textContent!=='new')throw 'later write';");
    assert_eq!(outcome.errors, 0, "{}", page.report());
}
