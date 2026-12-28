//! Attribute values, edges among siblings, empty elements and the root.
use super::*;
use crate::html::{self, xml};

fn ids(d: &Document) -> Vec<usize> { (0..d.nodes.len()).filter(|&node| d.attr(node, "id").is_some()).collect() }

/// The ids of the elements that a selector finds. A style sheet has to give the
/// same answer.
fn found(d: &Document, selector: &str) -> String {
    let nodes = ids(d);
    let hits = query_all(d, selector, &nodes, None, &mut 10_000_000).unwrap_or_else(|_| panic!("{selector}"));
    hits.into_iter().map(|node| d.attr(node, "id").unwrap()).collect::<Vec<_>>().join(" ")
}

fn styled(body: &str, selector: &str) -> String {
    let d = html::parse(&format!("<!doctype html><style>{selector}{{width:7px}}</style>{body}"));
    let styles = compute(&d, &HashMap::new());
    let hits: Vec<_> = ids(&d).into_iter().filter(|&node| styles[node].width == Length::Px(7.)).map(|node| d.attr(node, "id").unwrap().to_owned()).collect();
    let hits = hits.join(" ");
    assert_eq!(hits, found(&d, selector), "{selector}");
    hits
}

fn detach(d: &mut Document, node: usize) {
    for at in 0..d.nodes.len() { d.nodes[at].children.retain(|&child| child != node); }
}

fn page(text: &str) -> Document { xml::parse_page(text, None, false, &|| Ok(())).unwrap().0 }

#[test]
fn an_attribute_is_there_whatever_its_value() {
    let body = "<p id=a t></p><p id=b t=''></p><p id=c t=' '></p><p id=d t=x></p><p id=e u=t></p>";
    for (selector, wanted) in [("[t]", "a b c d"), ("p:not([t])", "e"), ("[t='']", "a b"), ("[t=' ']", "c"), ("[t=x]", "d"), ("[t='x ']", ""), ("[t='X']", ""), ("[\\74]", "a b c d")] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
}

#[test]
fn a_whole_value_is_compared_unit_by_unit() {
    let body = "<p id=a t='a b'></p><p id=b t='a  b'></p><p id=c t='a b '></p><p id=d t='a bc'></p><p id=e t='\u{e9}'></p><p id=f t='e\u{301}'></p>";
    for (selector, wanted) in [("[t='a b']", "a"), ("[t='a  b']", "b"), ("[t='a b ']", "c"), ("[t=a]", ""), ("[t='\u{e9}']", "e"), ("[t='e\u{301}']", "f"), ("[t='a\\20 b']", "a")] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
}

#[test]
fn words_of_a_value_end_at_five_characters() {
    let values = ["x w y", "x&#9;w&#10;y", "&#12;w&#13;", "w", "xw wy", "x&#11;w", "x&#160;w", "x&#8195;w", "", " &#9; "];
    let body: String = values.iter().zip("abcdefghij".chars()).map(|(value, id)| format!("<p id={id} t='{value}'></p>")).collect();
    let d = html::parse(&body);
    for (selector, wanted) in [
        ("[t~=w]", "a b c d"), ("[t~='w']", "a b c d"), ("[t~='']", ""), ("[t~=' ']", ""), ("[t~='x w']", ""), ("[t~='w ']", ""), ("[t~='x\\9 w']", ""), ("[t~='x\\a w']", ""), ("[t~='x\\c w']", ""), ("[t~='x\\d w']", ""),
        ("[t~='x\u{b}w']", "f"), ("[t~='x\\a0 w']", "g"), ("[t~='x\\2003 w']", "h"), ("[t~=W]", ""), ("[t~=W i]", "a b c d"), ("p:not([t~=''])", "a b c d e f g h i j"),
    ] {
        assert_eq!(found(&d, selector), wanted, "{selector}");
    }
}

#[test]
fn a_dash_ends_the_first_part_of_a_value() {
    let body = "<p id=a t=en></p><p id=b t=en-GB></p><p id=c t=en--x></p><p id=d t=eng></p><p id=e t='en gb'></p><p id=f t='x en'></p><p id=g t=''></p><p id=h t=-x></p><p id=i t=en_x></p>";
    for (selector, wanted) in [("[t|=en]", "a b c"), ("[t|='en-GB']", "b"), ("[t|='en-']", "c"), ("[t|='']", "g h"), ("[t|=EN]", ""), ("[t|=EN i]", "a b c"), ("[t|='en gb']", "e")] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
}

#[test]
fn a_part_of_a_value_is_found_at_its_place() {
    let body = "<p id=a t=abcab></p><p id=b t=ab></p><p id=c t=xabx></p><p id=d t=''></p><p id=e></p><p id=f t='aab.a*b'></p><p id=g t='\u{1f600}x'></p>";
    for (selector, wanted) in [
        ("[t^=ab]", "a b"), ("[t^=abcab]", "a"), ("[t^=abcabc]", ""), ("[t^='\u{1f600}']", "g"), ("[t^=AB]", ""), ("[t^=AB i]", "a b"),
        ("[t$=ab]", "a b"), ("[t$=x]", "c g"), ("[t$='a*b']", "f"), ("[t$=xx]", ""), ("[t$=AB i]", "a b"),
        ("[t*=ab]", "a b c f"), ("[t*=bca]", "a"), ("[t*='b.a*']", "f"), ("[t*=aab]", "f"), ("[t*='\\61 b']", "a b c f"), ("[t*=AB I]", "a b c f"), ("[t*=abab]", ""),
        ("[t^='']", ""), ("[t$='']", ""), ("[t*='']", ""), ("[t*='' i]", ""), ("p:not([t^=''])", "a b c d e f g"), ("p:not([t*=''])", "a b c d e f g"),
    ] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
    for invalid in ["[t^=]", "[t$=]", "[t*=]", "[t~=]", "[t|=]", "[t=]", "[t^ =a]", "[t=a b]", "[=a]", "[]", "[t='a']]"] {
        assert!(!valid_query_selector(&format!("p,{invalid}")), "{invalid}");
    }
}

#[test]
fn edges_count_elements_only() {
    let body = "<div id=box>text<!--c--><p id=a></p>text<p id=b></p><!--c--><i id=c></i>text</div><div id=one><!--c--> <b id=d></b> text</div>";
    for (selector, wanted) in [
        ("#box > :first-child", "a"), ("#box > :last-child", "c"), ("#box > :only-child", ""), ("#one > :only-child", "d"), ("#one > :first-child:last-child", "d"),
        ("#box > :nth-child(1)", "a"), ("#box > :nth-last-child(1)", "c"), ("#box > :nth-child(n+2)", "b c"), ("#box > :nth-last-child(n+2)", "a b"), ("#box > :nth-child(0)", ""), ("#box > :nth-child(-n)", ""), ("#box > :not(:first-child):not(:last-child)", "b"),
    ] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
    // An element without a parent is the first and the last of its siblings.
    let mut d = html::parse("<p id=a></p><p id=b></p>");
    let b = ids(&d)[1];
    detach(&mut d, b);
    for selector in [":first-child", ":last-child", ":only-child", ":nth-child(1)", ":first-of-type", ":only-of-type"] {
        assert!(query_all(&d, &format!("#b{selector}"), &[b], None, &mut 100_000).unwrap() == [b], "{selector}");
    }
}

#[test]
fn only_elements_and_visible_text_fill_an_element() {
    let d = page("<r xmlns='http://www.w3.org/1999/xhtml'><p id='a'/><p id='b'><!--long comment--><?pi long data?></p><p id='c'><![CDATA[]]></p><p id='d'><!--c--><b/><!--c--></p><p id='e'> <!--c-->x<!--c--> </p><p id='f'><script/></p><p id='g'> <![CDATA[ ]]>\n</p><p id='h'>&#13;</p><p id='i'><x xmlns='urn:x'/></p></r>");
    assert_eq!(found(&d, "p:empty"), "a b c g");
    // The content of a template is not among its children.
    assert_eq!(styled("<template id=a><b></b></template><template id=b>x</template><p id=c></p>", ":is(template,p):empty"), "a b c");
}

#[test]
fn the_root_is_the_element_of_its_document() {
    let mut d = html::parse("<!doctype html><!--c--><html id=a><body id=b><p id=c></p></body></html><!--c-->");
    assert_eq!(found(&d, ":root"), "a");
    assert_eq!(found(&d, ":root #c"), "c");
    assert_eq!(found(&d, ":root:first-child:last-child"), "a");
    assert_eq!(found(&d, "html:not(:root), body:root, p:root"), "");
    let b = ids(&d)[1];
    detach(&mut d, b);
    assert_eq!(query_all(&d, "#b:root", &[b], None, &mut 100_000).unwrap(), []);
    let d = page("<?xml-stylesheet href='x'?><!--c--><x id='a'><html id='b' xmlns='http://www.w3.org/1999/xhtml'/></x>");
    assert_eq!(found(&d, ":root"), "a");
    assert_eq!(found(&d, "*|*:root > html"), "b");
}

/// Long rows of siblings have their places counted once. They have to be the
/// places that one gets by counting anew.
#[test]
fn places_among_many_siblings_are_those_of_a_count() {
    for length in [31_usize, 32, 33, 200] {
        let tag = |i: usize| ["p", "b", "i"][i * i % 7 % 3];
        let marked = |i: usize| i % 5 != 2 && i % 3 != 1;
        let body: String = (0..length).map(|i| format!("text<!--c--><{0} id=n{i}{1}></{0}>", tag(i), if marked(i) { " class=k" } else { "" })).collect();
        let body = format!("<div>{body}</div>");
        let all = |keep: &dyn Fn(usize) -> bool| (0..length).filter(|&i| keep(i)).map(|i| format!("n{i}")).collect::<Vec<_>>().join(" ");
        let before = |i: usize, counts: &dyn Fn(usize) -> bool| (0..=i).filter(|&at| counts(at)).count();
        let behind = |i: usize, counts: &dyn Fn(usize) -> bool| (i..length).filter(|&at| counts(at)).count();
        let cases: [(&str, String); 8] = [
            ("[id]:nth-child(3n+2)", all(&|i| i % 3 == 1)),
            ("[id]:nth-last-child(3n+2)", all(&|i| (length - i) % 3 == 2)),
            ("[id]:nth-of-type(even)", all(&|i| before(i, &|at| tag(at) == tag(i)) % 2 == 0)),
            ("[id]:nth-last-of-type(even)", all(&|i| behind(i, &|at| tag(at) == tag(i)) % 2 == 0)),
            ("[id]:nth-child(even of .k)", all(&|i| marked(i) && before(i, &marked) % 2 == 0)),
            ("[id]:nth-last-child(even of .k)", all(&|i| marked(i) && behind(i, &marked) % 2 == 0)),
            ("[id]:nth-child(odd of p, .k):not(:nth-child(even of .k))", all(&|i| {
                let either = |at: usize| tag(at) == "p" || marked(at);
                either(i) && before(i, &either) % 2 == 1 && !(marked(i) && before(i, &marked) % 2 == 0)
            })),
            ("[id]:only-of-type", String::new()),
        ];
        for (selector, wanted) in cases { assert_eq!(styled(&body, selector), wanted, "{selector} among {length}"); }
        // Each element with a later sibling asks for the same places. The walk to
        // the later siblings takes most of the work, so this stays with short rows.
        if length > 33 { continue; }
        let d = html::parse(&body);
        assert_eq!(found(&d, "[id]:has(~ .k:nth-last-child(1 of .k))"), all(&|i| (i + 1..length).any(&marked)), "{length}");
    }
}
