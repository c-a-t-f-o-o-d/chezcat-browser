use super::*;
use std::cell::Cell;

thread_local! { static OFF: Cell<bool> = const { Cell::new(false) }; }
pub(super) fn off() -> bool { OFF.with(Cell::get) }

fn cascade(doc: &Document, off: bool) -> CascadeOutput {
    OFF.with(|value| value.set(off));
    let output = compute_with_environment_and_properties(doc, &HashMap::new(), None, None);
    OFF.with(|value| value.set(false));
    output
}

/// Every recorded fact of every node, as text.
fn facts(doc: &Document, output: &CascadeOutput) -> Vec<String> {
    let read = &output.computed_properties;
    (0..doc.nodes.len()).map(|node| {
        let presentation = read.read_presentation(node).map(|value| value.map(|value|
            (value.font_weight, format!("{:?}", value.image_rendering), format!("{:?}", value.text_indent))));
        format!("{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {presentation:?}", output.styles[node],
            read.read(node, "--tone"), read.read(node, "--own"), read.read_overflow(node), read.read_position(node),
            read.read_transform(node), read.read_translate(node), read.read_opacity(node), read.read_font_size(node),
            read.read_touch_action(node))
    }).collect()
}

/// The number of distinct styles with sharing, after comparing every node.
fn same(source: &str) -> usize {
    let doc = crate::html::parse(source);
    let (shared, plain) = (cascade(&doc, false), cascade(&doc, true));
    for (node, (left, right)) in facts(&doc, &shared).iter().zip(facts(&doc, &plain)).enumerate() {
        assert_eq!(*left, right, "node {node} {:?} of {source}", doc.nodes[node].kind);
    }
    shared.styles.iter().map(Arc::as_ptr).collect::<std::collections::HashSet<_>>().len()
}

fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap()
}

#[test]
fn repeated_elements_share_one_style() {
    let page = |rows: usize| format!("<style>.row{{padding:2px}}.row span{{color:#246}}</style><body>{}",
        "<div class=row><span>text</span></div>".repeat(rows));
    assert_eq!(same(&page(2)), same(&page(400)));
}

#[test]
fn values_are_the_same_as_without_sharing() {
    let style = "<style>body{--tone:red;font-size:14px}.a{--own:var(--tone);color:var(--own)}.b{font-size:1.5em;padding:1em 2rem}\
        .c{opacity:.5}.d{transform:rotate(9deg)}.e{translate:3px 4px}.f{overflow:hidden;position:relative}.g{overflow:var(--none)}\
        .h{touch-action:none}.i{position:var(--none);opacity:var(--none);font-size:var(--none);translate:var(--none)}\
        .j{display:flex}.k{display:inline;float:left}.l::before{content:'';display:block;padding-top:40%}.m{color:inherit;all:unset}\
        .n>.b+.b{margin:3px}.o{text-indent:2em;font-family:serif;background:linear-gradient(red,blue)}.p{color:red!important}\
        @layer x{.q{color:blue}}.r{direction:rtl;margin-inline-start:7px}li:nth-child(2){color:green}[title]{color:teal}</style>";
    let mut page = String::from(style);
    for class in "a b c d e f g h i j k l m n o p q r".split(' ') {
        for _ in 0..2 {
            page.push_str(&format!("<div class='{class}'>t<p class=b>u<a href=x>v</a><a>w</a></p><p class=b>x<b class='{class} a'>y</b></p>\
                <ul><li>1<li>2<li title=q>3</ul><img src=a alt=b><span class={class}>z</span></div>"));
        }
    }
    same(&page);
}

#[test]
fn attributes_with_an_effect_of_their_own_are_kept_apart() {
    same("<style>td{color:red}</style><p align=left>a<p align=right>b<p>c<p hidden>d<p hidden=until-found>e<p style='color:red'>f\
        <p style='color:blue'>g<p dir=rtl>h<p dir=ltr>i<font size=1 face=serif>j</font><font color=red>k</font>\
        <table cellpadding=1><tr><td>a<td nowrap>b<td width=9>c<th>d</table><table cellpadding=8><tr><td>a<td>b<th>d</table>\
        <table cellspacing=4><tr><td>a<td><table><tr><td>n</table></table><input type=button><input><button>x</button><textarea>y</textarea>\
        <select><option>1</select><details><summary>s</summary>t</details><details open><summary>s</summary>t</details>\
        <svg fill=red><rect width=4 height=4 /><foreignObject><p>q</foreignObject></svg><div fill=red><svg><text>t</text></svg></div>\
        <math><mi>x</mi><msup><mi>x</mi><mn>2</mn></msup></math><canvas></canvas><canvas width=3></canvas><video></video>");
}

#[test]
fn a_cell_uses_the_padding_of_its_own_table() {
    let doc = crate::html::parse("<table cellpadding=1><tr><td id=a>a</table><table cellpadding=8><tr><td id=b>b</table>");
    let styles = compute(&doc, &HashMap::new());
    assert_eq!(styles[id(&doc, "a")].padding, [const { Length::Px(1.0) }; 4]);
    assert_eq!(styles[id(&doc, "b")].padding, [const { Length::Px(8.0) }; 4]);
}

#[test]
fn state_and_position_still_separate_similar_elements() {
    let doc = crate::html::parse("<style>p{color:#111}p:hover{color:#222}p:first-of-type{color:#333}</style><p id=a>a<p id=b>b<p id=c>c");
    doc.native_hover.set(Some(id(&doc, "c")));
    let styles = compute(&doc, &HashMap::new());
    assert_eq!(["a", "b", "c"].map(|name| styles[id(&doc, name)].color), [0x333333, 0x111111, 0x222222]);
}

#[test]
fn elements_with_different_languages_have_their_own_style() {
    let source = "<div lang=mr><p id=a>x</p><p id=b lang=tr>x</p><p id=c lang=''>x</p><p id=d lang=zz>x</p><p id=e lang=MR-IN>x</p></div><p id=f>x</p>";
    same(source);
    let doc = crate::html::parse(source);
    let styles = cascade(&doc, false).styles;
    let of = |name| styles[id(&doc, name)].language;
    assert_eq!(["a", "b", "c", "d", "e", "f"].map(of), [Some(*b"MAR "), Some(*b"TRK "), None, None, Some(*b"MAR "), None]);
}
