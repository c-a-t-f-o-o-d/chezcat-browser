//! Original controls for the finite conventional select fragment parser.
//! Native form ownership and App interaction are verified by separate controls.
use super::*;

fn node_tag(document: &Document, node: usize) -> &str {
    match &document.nodes[node].kind { NodeKind::Element { tag, .. } => tag, _ => "" }
}
fn all_text(document: &Document) -> String {
    document.nodes.iter().filter_map(|node| match &node.kind {
        NodeKind::Text(text) => Some(text.as_str()), _ => None,
    }).collect()
}

#[test]
fn select_fragment_balanced_tree_keeps_boolean_unknown_attributes_and_cr_preprocessing() {
    let document = parse_fragment("<a id=a></a><select id='probe-\r\\' msallowcapture=''><option selected=''></option></select>", "div", true).unwrap();
    assert_eq!(document.nodes[0].children.len(), 2);
    let anchor = document.nodes[0].children[0];
    let select = document.nodes[0].children[1];
    assert_eq!(node_tag(&document, anchor), "a");
    assert_eq!(node_tag(&document, select), "select");
    assert_eq!(document.attr(select, "id"), Some("probe-\n\\"));
    assert_eq!(document.attr(select, "msallowcapture"), Some(""));
    assert_eq!(document.nodes[select].namespace, Namespace::Html);
    assert_eq!(document.nodes[select].children.len(), 1);
    let option = document.nodes[select].children[0];
    assert_eq!(node_tag(&document, option), "option");
    assert_eq!(document.attr(option, "selected"), Some(""));
    assert!(document.scripting_enabled);
}

#[test]
fn select_fragment_omitted_option_and_group_endings_keep_exact_sibling_ownership() {
    let document = parse_fragment("<select><option value=a>Alpha<option value=b selected>Beta<optgroup label=First><option>One<option>Two<optgroup label=Second disabled><option>Three</select><p>After</p>", "div", false).unwrap();
    let select = document.nodes[0].children[0];
    let children = &document.nodes[select].children;
    assert_eq!(children.len(), 4);
    assert_eq!(document.attr(children[0], "value"), Some("a"));
    assert_eq!(document.attr(children[1], "value"), Some("b"));
    assert_eq!(document.attr(children[1], "selected"), Some(""));
    assert_eq!(document.attr(children[2], "label"), Some("First"));
    assert_eq!(document.attr(children[3], "label"), Some("Second"));
    assert_eq!(document.attr(children[3], "disabled"), Some(""));
    assert_eq!(document.nodes[children[2]].children.len(), 2);
    assert_eq!(document.nodes[children[3]].children.len(), 1);
    assert_eq!(document.nodes[0].children.len(), 2);
    assert_eq!(all_text(&document), "AlphaBetaOneTwoThreeAfter");
    assert!(!document.scripting_enabled);
}

#[test]
fn select_fragment_contexts_are_explicit_and_never_use_an_escapable_markup_wrapper() {
    let select = parse_fragment("<option value=a>A<option value=b selected>B<optgroup label=G disabled><option>C<option>D", "select", true).unwrap();
    assert_eq!(select.nodes[0].children.len(), 3);
    assert_eq!(node_tag(&select, select.nodes[0].children[2]), "optgroup");
    let group = parse_fragment("<option>A<option>B", "optgroup", true).unwrap();
    assert_eq!(group.nodes[0].children.len(), 2);
    let option = parse_fragment("A&amp;B\r\nC", "option", true).unwrap();
    assert_eq!(option.nodes[0].children.len(), 1);
    assert_eq!(all_text(&option), "A&B\nC");
    // The context itself never closes, and a nested select start is ignored.
    for (source, context, expected) in [("<b>x</b>", "select", "<b>x</b>"), ("<select><option>x", "select", "<option>x</option>"),
        ("</select><div>kept</div>", "select", "<div>kept</div>"), ("<input>", "select", ""),
        ("<optgroup><option>x", "optgroup", "<optgroup><option>x</option></optgroup>"),
        ("</optgroup><option>x", "optgroup", "<option>x</option>"), ("<b>rich</b>", "option", "<b>rich</b>"), ("</option>kept", "option", "kept")] {
        assert_eq!(fragment_shape(source, context), expected, "{context}: {source}");
    }
}

#[test]
fn select_fragment_rich_content_nesting_and_misplaced_ends_follow_the_body_rules() {
    let siblings = parse_fragment("<select><option>x</select><table></table>", "div", true).unwrap();
    let children = &siblings.nodes[0].children;
    assert_eq!(children.len(), 2);
    assert_eq!(node_tag(&siblings, children[0]), "select");
    assert_eq!(node_tag(&siblings, children[1]), "table");
    assert!(siblings.nodes[children[1]].children.is_empty());
    for (source, expected) in [("<option>orphan</option>", "<option>orphan</option>"),
        ("<optgroup><option>orphan</optgroup>", "<optgroup><option>orphan</option></optgroup>"),
        ("<select><option>outer<select><option>inner</select></select>", "<select><option>outer</option></select><option>inner</option>"),
        ("<select><div>rich descendant</div></select>", "<select><div>rich descendant</div></select>"),
        ("<select><option><b>rich</b></option></select>", "<select><option><b>rich</b></option></select>"),
        ("<select><script>inert()</script></select>", "<select><script>inert()</script></select>"),
        ("<select><input value=x></select>", "<select></select><input></input>"),
        ("<select><option>x</div>", "<select><option>x</option></select>"), ("<select><optgroup></option></select>", "<select><optgroup></optgroup></select>"),
        ("<select><option>x</select><table><tr></tr></table>", "<select><option>x</option></select><table><tbody><tr></tr></tbody></table>"),
        ("<select></select><svg></svg>", "<select></select><svg></svg>")] {
        assert_eq!(fragment_shape(source, "div"), expected, "{source}");
    }
    assert!(parse_fragment(&format!("<select>{}</select>", "<option>x".repeat(MAX_NODES)), "div", true).is_err());
    assert_eq!(parse_fragment(&format!("{}<select><option>x", "<div>".repeat(1000)), "div", true).unwrap().nodes.len(), 1004);
    let template = parse_fragment("<select><option>x</option></select>", "template", true).unwrap();
    assert_eq!(template.nodes[0].children.len(), 1);
    assert_eq!(node_tag(&template, template.nodes[0].children[0]), "select");
    for context in ["table", "tr", "svg"] {
        assert_eq!(fragment_shape("<select><option>x</option></select>", context), "<select><option>x</option></select>");
    }
}
