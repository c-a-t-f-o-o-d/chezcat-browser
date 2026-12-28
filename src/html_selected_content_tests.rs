//! What the parser copies into `selectedcontent` elements, and when.
use super::*;

/// The content of a node in short: `name{content}` and plain text.
fn content(doc: &Document, node: usize) -> String {
    doc.nodes[node].children.iter().map(|&child| {
        assert_eq!(doc.nodes.parent(child), Some(node));
        match &doc.nodes[child].kind {
            NodeKind::Element { tag, .. } => format!("{tag}{{{}}}", content(doc, child)),
            kind => kind.character_data().unwrap_or("").to_owned(),
        }
    }).collect()
}

/// The content of each `selectedcontent` element that is in the tree.
fn shown(doc: &Document) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![0];
    while let Some(node) = pending.pop() {
        if html_name(doc, node) == "selectedcontent" { found.push(content(doc, node)); }
        pending.extend(doc.nodes[node].children.iter().rev());
    }
    found
}

fn document(source: &str) -> Vec<String> {
    let plain = parse_loaded_document_with_scripting(source, false, &|| Ok(())).unwrap();
    // A tree without a log has no nodes outside of it.
    assert!((1..plain.nodes.len()).all(|node| plain.nodes.parent(node).is_some()), "{source}");
    let found = shown(&plain);
    assert_eq!(shown(&parse_loaded_document_with_scripting(source, true, &|| Ok(())).unwrap()), found, "{source}");
    let fragment = parse_fragment(source, "div", true).unwrap();
    for node in 1..fragment.nodes.len() { assert!(fragment.nodes.parent(node).unwrap() < node, "{source}"); }
    assert_eq!(shown(&fragment), found, "{source}");
    found
}

const BUTTON: &str = "<select><button><selectedcontent></button>";

#[test]
fn the_chosen_option_of_the_markup_is_copied() {
    for (options, expected) in [
        ("<option>X", "X"),
        ("<option>x<i>i<b>ib</i>b", "xi{ib{ib}}b{b}"),
        ("<option>X<option>Y", "X"),
        ("<option>X<option selected>Y", "Y"),
        ("<option selected>X<option selected>Y<option>Z</select>", "Y"),
        ("<option disabled>X<option>Y", "Y"),
        ("<optgroup disabled><option>X</optgroup><option>Y", "Y"),
        ("<optgroup><legend>L</legend><option>X</optgroup><option>Y", "X"),
        ("<div><option>X</div><hr><option>Y", "X"),
        ("<option disabled>X", ""),
        ("", ""),
        ("<option></option><option>Y", ""),
    ] { assert_eq!(document(&format!("{BUTTON}{options}")), [expected], "{options}"); }
}

#[test]
fn scripts_and_frames_are_left_out_of_the_copy() {
    assert_eq!(document(&format!("{BUTTON}<option>a<script>1</script><iframe>f</iframe><embed><span><object>o</object>b<!--c--></span><img><svg><script>2</script><g/></svg>")),
        ["aspan{bc}img{}svg{g{}}"]);
}

#[test]
fn a_list_box_and_a_list_of_many_choose_nothing_by_themselves() {
    for (attributes, options, expected) in [
        ("size=2", "<option>X<option>Y", ""),
        ("size=2", "<option>X<option selected>Y", "Y"),
        ("size=0", "<option>X", ""),
        ("size=no", "<option>X", "X"),
        ("size=1", "<option>X", "X"),
        ("multiple", "<option selected>X", "old"),
    ] { assert_eq!(document(&format!("<select {attributes}><button><selectedcontent>old</selectedcontent></button>{options}")), [expected], "{attributes} {options}"); }
}

#[test]
fn content_of_the_markup_goes_when_an_option_comes() {
    assert_eq!(document("<select><button><selectedcontent>old</selectedcontent></button></select>"), ["old"]);
    assert_eq!(document("<select><button><selectedcontent>old</selectedcontent></button><option disabled>X</select>"), [""]);
    assert_eq!(document("<select><button><selectedcontent>old</selectedcontent></button><option>X</select>"), ["X"]);
    // The copy is made at once, so later text stands behind it.
    assert_eq!(document("<select><option>X</option><button><selectedcontent>new</selectedcontent></button></select>"), ["Xnew"]);
}

#[test]
fn each_element_of_the_list_gets_a_copy_unless_it_is_inside_of_another() {
    assert_eq!(document("<select><button><selectedcontent></selectedcontent><b><selectedcontent></selectedcontent></b></button><option>X"), ["X", "X"]);
    assert_eq!(document("<select><option>X<selectedcontent>s</selectedcontent></option><button><selectedcontent></selectedcontent></button></select>"),
        ["s", "Xselectedcontent{s}", "s"]);
    assert_eq!(document("<selectedcontent>s</selectedcontent><select><option>X</select>"), ["s"]);
    // The copy takes the place of an option inside of the element.
    assert_eq!(document("<select><button><selectedcontent>s<option>X</option></selectedcontent></button></select>"), [""]);
    assert_eq!(document("<select><option>A</option><selectedcontent><option>X</option></selectedcontent></select>"), ["A"]);
}

#[test]
fn a_list_of_a_template_follows_finished_options_only() {
    assert_eq!(document("<template><select><button><selectedcontent></selectedcontent></button><option>X<option selected>Y</select></template>"), ["Y"]);
    assert_eq!(document("<template><select><option>X</option><button><selectedcontent>s</selectedcontent></button></select></template>"), ["s"]);
}

#[test]
fn a_script_sees_the_copy_as_far_as_it_is() {
    let source = format!("{BUTTON}<option>X<script id=a></script>1<option>Y<script id=b></script><option selected>Z<script id=c></script>2</select><script id=d></script>");
    let mut doc = parse_loaded_document_with_scripting(&source, true, &|| Ok(())).unwrap();
    let scripts: Vec<usize> = ["a", "b", "c", "d"].map(|id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()).into();
    let end = shown(&doc);
    assert_eq!(end, ["Z2"]);
    doc.nodes.rewind_to_script(scripts[0]);
    // The option is open, and its content is copied when it is complete.
    assert_eq!(shown(&doc), [""]);
    for (script, expected) in [(scripts[1], "X1"), (scripts[2], ""), (scripts[3], "Z2")] {
        doc.nodes.replay_to_script(Some(script), &mut |_, _| {});
        assert_eq!(shown(&doc), [expected]);
    }
    doc.nodes.replay_to_script(None, &mut |_, _| {});
    assert_eq!(shown(&doc), end);
}

#[test]
fn a_second_parse_gives_the_nodes_the_same_numbers() {
    let source = format!("{BUTTON}<option>X</option><script id=a></script><option selected>Y</option><script id=b></script></select><p id=last>");
    let doc = parse_loaded_document_with_scripting(&source, true, &|| Ok(())).unwrap();
    let find = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let (script, last) = (find("a"), find("last"));
    let mut live = parse_loaded_document_with_scripting(&source, true, &|| Ok(())).unwrap();
    live.nodes.rewind_to_script(script);
    let mut parser = LiveParser::resume(source.as_str().into(), script, MAX_LOADED_DOCUMENT_NODES).unwrap();
    live.nodes.end_log();
    while parser.advance(&mut live).unwrap().is_some() {}
    assert_eq!(live.attr(last, "id"), Some("last"));
    assert!(live.nodes.connected(last));
}

#[test]
fn a_long_list_is_not_searched_for_each_option() {
    let mut source = String::from(BUTTON);
    for index in 0..60_000 { source += &format!("<option>{index}</option>"); }
    let doc = parse_loaded_document_with_scripting(&source, false, &|| Ok(())).unwrap();
    assert_eq!(shown(&doc), ["0"]);
}
