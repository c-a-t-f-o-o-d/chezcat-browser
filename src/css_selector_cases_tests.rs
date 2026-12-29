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
        // Each element with a later sibling asks for the same places.
        let d = html::parse(&body);
        assert_eq!(found(&d, "[id]:has(~ .k:nth-last-child(1 of .k))"), all(&|i| (i + 1..length).any(&marked)), "{length}");
    }
}

/// The definition of the combinators, without any shortcut.
fn by_definition(d: &Document, parents: &[usize], node: usize, steps: &[(char, String)]) -> bool {
    let ((_, compound), rest) = steps.split_last().unwrap();
    let fits = match compound.strip_prefix('.') { Some(class) => d.attr(node, "class") == Some(class), None => compound == "*" || matches!(&d.nodes[node].kind, NodeKind::Element { tag, .. } if tag == compound) };
    if !fits { return false; }
    if rest.is_empty() { return true; }
    let above = |node: usize| std::iter::successors(Some(parents[node]), |&at| Some(parents[at])).take_while(|&at| at != 0);
    let before = |node: usize| {
        let row = &d.nodes[parents[node]].children;
        let at = row.iter().position(|&child| child == node).unwrap();
        row[..at].iter().rev().copied().filter(|&child| matches!(d.nodes[child].kind, NodeKind::Element { .. }))
    };
    let go = |at: usize| by_definition(d, parents, at, rest);
    match steps[steps.len() - 1].0 {
        ' ' => above(node).any(go),
        '>' => above(node).take(1).any(go),
        '+' => before(node).take(1).any(go),
        _ => before(node).any(go),
    }
}

#[test]
fn combinators_agree_with_their_definition() {
    let mut seed = 7_u64;
    let mut next = |below: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % below };
    let (mut hits, mut misses) = (0, 0);
    for _ in 0..12 {
        let (mut body, mut open) = (String::new(), Vec::new());
        for i in 0..70 {
            while open.len() > 9 || !open.is_empty() && next(5) < 2 { body += &format!("</{}>", open.pop().unwrap()); }
            let tag = ["div", "b", "i"][next(3) as usize];
            body += &format!("<{tag} id=n{i} class={}>t", ["k", "m", "n"][next(3) as usize]);
            open.push(tag);
        }
        while let Some(tag) = open.pop() { body += &format!("</{tag}>"); }
        let d = html::parse(&body);
        let mut parents = vec![0; d.nodes.len()];
        for (at, node) in d.nodes.iter().enumerate() { for &child in &node.children { parents[child] = at; } }
        for _ in 0..60 {
            let steps: Vec<(char, String)> = (0..2 + next(5)).map(|_| ([' ', ' ', '>', '+', '~'][next(5) as usize], ["div", "b", "i", ".k", ".m", "*"][next(6) as usize].to_owned())).collect();
            let selector: String = steps.iter().enumerate().map(|(i, (step, compound))| if i == 0 { compound.clone() } else { format!(" {step} {compound}") }).collect();
            let selector = format!("{selector}[id]");
            let wanted: Vec<_> = ids(&d).into_iter().filter(|&node| by_definition(&d, &parents, node, &steps)).map(|node| d.attr(node, "id").unwrap()).collect();
            hits += wanted.len();
            misses += 70 - wanted.len();
            assert_eq!(found(&d, &selector), wanted.join(" "), "{selector} in {body}");
        }
    }
    assert!(hits > 3000 && misses > 3000, "{hits} {misses}");
}

/// A document with elements below each other, deeper than the parser goes. The
/// last one has the id `last`.
fn deep(levels: usize) -> Document {
    let mut d = html::parse(&format!("<body id=top><div id=x></div>{}<div id=last></div></body>", "<div></div>".repeat(levels - 1)));
    let body = ids(&d)[0];
    let row = std::mem::take(&mut d.nodes[body].children);
    d.nodes[body].children.push(row[0]);
    for pair in row.windows(2) { d.nodes[pair[0]].children.push(pair[1]); }
    d
}

#[test]
fn a_selector_reaches_every_ancestor() {
    for levels in [126, 127, 128, 129, 3000] {
        let d = deep(levels);
        let last = *ids(&d).last().unwrap();
        let hit = |selector: &str, budget: &mut usize| query_all(&d, selector, &[last], None, budget).unwrap() == [last];
        let work = &mut 1_000_000;
        assert!(hit("#top div", work) && hit("#x div", work) && hit("body > #x div > div", work) && hit("html #x *", work), "{levels}");
        assert!(!hit("div:not(#top div)", work) && !hit("#y div", work) && hit(":is(#y, #x) :not(#x)", work), "{levels}");
        // Many steps that all fit until the first one do not multiply the work.
        let many = format!("#none {}div", "div ".repeat(60));
        let mut work = 40 * levels + 100_000;
        assert!(!hit(&many, &mut work), "{levels}");
    }
}

#[test]
fn a_selector_has_as_many_parts_as_it_needs() {
    let d = html::parse(&format!("<body>{}<p id=a class='a b'>{}", "<div class=d>".repeat(40), "</div>".repeat(40)));
    for (selector, wanted) in [
        (format!("{}p", "div > ".repeat(40)), "a"), (format!("{}p", "div > ".repeat(41)), ""), (format!("body > {}p", "div.d > ".repeat(40)), "a"), (format!("{}p", "div ".repeat(40)), "a"), (format!("{}p", "div ".repeat(41)), ""),
        (format!("p{}", ".a.b".repeat(4000)), "a"), (format!("p{}.c", ".a.b".repeat(4000)), ""), (format!("p:not(.{})", "x".repeat(20_000)), "a"), (format!("p[title='{}'], .a", "x".repeat(20_000)), "a"),
        (format!("p:is({}.a)", ".x,".repeat(5000)), "a"), (format!("p:not({}.a)", ".x,".repeat(5000)), ""), (format!("p:where({}.y)", ".x,".repeat(5000)), ""), (format!("body:has({}.a) p", ".x,".repeat(200)), "a"), (format!("{}.a", "#x,".repeat(5000)), "a"),
    ] {
        let name = &selector[..selector.len().min(40)];
        assert_eq!(found(&d, &selector), wanted, "{name}");
    }
    // One invalid member still makes a long strict list invalid.
    for invalid in [format!("p:not({}:none)", ".x,".repeat(40)), format!("p:has({}:none)", ".x,".repeat(40)), format!("{}:none", ".x,".repeat(4000)), format!("{}>", "div > ".repeat(40))] {
        assert!(!valid_query_selector(&invalid), "{}", &invalid[..20]);
    }
    assert!(valid_query_selector(&format!("p:is({}:none)", ".x,".repeat(40))));
}

#[test]
fn a_part_of_the_specificity_never_carries() {
    let many = |simple: &str, count: usize| parse_selector(&simple.repeat(count)).unwrap().specificity;
    assert_eq!(many(".a", 300), (0, 300, 0));
    assert_eq!(many(".a", 70_000), (0, u16::MAX, 0));
    assert_eq!(many("#a", 70_000), (u16::MAX, 0, 0));
    assert_eq!(parse_selector(&format!("{}a", "a ".repeat(70_000))).unwrap().specificity, (0, 0, u16::MAX));
    assert_eq!(parse_selector(&format!(":not({}){}:nth-child(1)", ".a".repeat(65_000), ":is(.a)".repeat(600))).unwrap().specificity, (0, u16::MAX, 0));
    let body = "<p id=a class='a'></p>";
    let d = html::parse(&format!("<style>#a{{width:7px}}{}{{width:9px}}p.a{{height:7px}}{}p{{height:9px}}</style>{body}", ".a".repeat(70_000), "html ".repeat(1)));
    let style = &compute(&d, &HashMap::new())[ids(&d)[0]];
    assert_eq!((style.width.clone(), style.height.clone()), (Length::Px(7.), Length::Px(7.)));
}

#[test]
fn has_looks_from_each_anchor_only() {
    let body = "<div id=a class=k><p id=b><i id=c></i></p><p id=d class=k></p></div><div id=e><p id=f></p></div>";
    for (selector, wanted) in [
        ("[id]:has(i)", "a b"), ("[id]:has(> i)", "b"), ("[id]:has(+ p)", "b"), ("[id]:has(~ div)", "a"), ("[id]:has(~ div p)", "a"), ("[id]:has(> p > i, + .k)", "a b"),
        // What stands left in the argument has to be below the anchor too.
        ("[id]:has(.k p)", ""), ("[id]:has(p i)", "a"), ("[id]:has(:is(.k p))", "a"), ("[id]:has(:scope i)", ""), ("[id]:not(:has(*))", "c d f"), ("[id]:not(:has(> i, + p))", "a c d e f"), ("[id]:has(p):has(i)", "a"),
        ("p:has(i) + p", "d"), ("div:has(i) p", "b d"), ("[id]:has(> :nth-child(2))", "a"), ("[id]:where(:has(+ .k)) i", "c"),
    ] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
    for invalid in [":has()", ":has(:has(i))", ":has(p, :is(:has(i)", ":has(p,)", ":has(:none)", ":has(p, :none)", ":has(::before)", ":has(> )", ":has(> > p)", ":has(p >)", ":has"] {
        assert!(!valid_query_selector(&format!("div{invalid}")) || invalid.contains(":is"), "{invalid}");
    }
    // A forgiving list inside of the argument drops the nested one.
    assert_eq!(styled(body, "[id]:has(:is(:has(i), .k))"), "a");
}

#[test]
fn has_among_many_siblings_takes_no_more_than_a_walk() {
    let body: String = format!("<body>{}<p id=last class=k></p>", "<p id=n></p>".repeat(1500));
    let d = html::parse(&body);
    let nodes = ids(&d);
    let mut work = 60_000;
    assert_eq!(query_all(&d, "p:has(+ .k)", &nodes, None, &mut work).unwrap().len(), 1);
    let mut work = 8_000_000;
    assert_eq!(query_all(&d, "p:has(~ .k)", &nodes, None, &mut work).unwrap().len(), 1500);
}

#[test]
fn groups_keep_their_own_rules_for_mistakes_and_weight() {
    let weight = |selector: &str| parse_selector(selector).unwrap().specificity;
    for (selector, wanted) in [
        ("p", (0, 0, 1)), ("*", (0, 0, 0)), ("p *#a.b[c]:root", (1, 3, 1)), (".a.a.a", (0, 3, 0)), ("p::before", (0, 0, 2)), ("p:before", (0, 0, 2)),
        (":is(p, #a, .b)", (1, 0, 0)), (":not(p, .b .c)", (0, 2, 0)), (":has(> .a, p p)", (0, 1, 0)), (":where(#a, .b)", (0, 0, 0)), (":is(p, :none, #a:none)", (0, 0, 1)), (":is()", (0, 0, 0)), (":is(:where(#a) p)", (0, 0, 1)),
        (":nth-child(2)", (0, 1, 0)), (":nth-child(2 of p, #a)", (1, 1, 0)), (":nth-last-child(1 of :where(#a))", (0, 1, 0)), (":not(:is(.a, p.b.c))", (0, 2, 1)),
    ] {
        assert_eq!(weight(selector), wanted, "{selector}");
    }
    let body = "<p id=a class=k></p><p id=b></p>";
    for (selector, wanted) in [(":is(.k, :none)", "a"), (":is(:none)", ""), (":is()", ""), (":where(,.k,)", "a"), (":is(::before, .k)", "a"), ("p:not(:is())", "a b"), ("p:not(:is(:none))", "a b"), (":is(p > , .k)", "a")] {
        assert_eq!(styled(body, selector), wanted, "{selector}");
    }
    for invalid in [":not()", ":not(:none)", ":not(.k, :none)", ":not(.k,)", ":not(::before)", ".k, :none", ".k,", ",.k", ".k,,p", "x|p, .k"] {
        assert!(!valid_query_selector(invalid), "{invalid}");
        let d = html::parse(&format!("<style>{invalid}{{width:7px}}</style>{body}"));
        assert!(compute(&d, &HashMap::new()).iter().all(|style| style.width != Length::Px(7.)), "{invalid}");
    }
    // The selector that matches decides in a list, the strongest one in a group.
    let d = html::parse(&format!("<style>#none, p{{width:1px}}.k{{width:2px}}:is(#none, p){{height:1px}}.k{{height:2px}}</style>{body}"));
    let style = &compute(&d, &HashMap::new())[ids(&d)[0]];
    assert_eq!((style.width.clone(), style.height.clone()), (Length::Px(2.), Length::Px(1.)));
}

#[test]
fn first_child_ignores_leading_processing_instructions_and_text_in_xml() {
    let d = page("<r><?before x?>text<!--note--><p id='a'/><p id='b'/></r>");
    assert_eq!(found(&d, "p:first-child"), "a");
}

#[test]
fn last_child_ignores_trailing_processing_instructions_and_text_in_xml() {
    let d = page("<r><p id='a'/><p id='b'/><!--note--><?after x?>text</r>");
    assert_eq!(found(&d, "p:last-child"), "b");
}

#[test]
fn only_child_ignores_instructions_and_has_the_specificity_of_one_pseudo_class() {
    let d = page("<r><s><?p a?><i id='a'/><?p b?></s><s><i id='b'/><i id='c'/></s></r>");
    assert_eq!(found(&d, "i:only-child"), "a");
    assert_eq!(found(&d, "i:only-child"), found(&d, "i:first-child:last-child"));
    let doc = html::parse("<!doctype html><style>i:only-child{width:7px}i.note{width:9px}</style><div><i id=a class=note></i></div>");
    let styles = compute(&doc, &HashMap::new());
    assert!(styles[ids(&doc)[0]].width == Length::Px(9.));
}
