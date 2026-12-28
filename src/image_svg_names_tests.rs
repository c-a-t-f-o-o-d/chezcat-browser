//! Namespaces in the style sheets of SVG files.
use super::*;

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;

/// Whether the rule of a sheet with these namespaces turns the box red.
fn red(names: &str, selector: &str, root: &str, body: &str) -> bool {
    let text = format!("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4' {root}><style>{names} *|*#box{{fill:blue}} {selector}{{fill:red!important}}</style>{body}</svg>");
    let image = super::decode(text.as_bytes(), &|| Ok(())).unwrap_or_else(|error| panic!("{selector}: {error}"));
    match image.pixels[0] {
        RED => true,
        BLUE => false,
        other => panic!("{names} {selector}: {other:08x}"),
    }
}

const NAMES: &str = "@namespace s 'http://www.w3.org/2000/svg';@namespace o url(urn:o);@namespace l 'http://www.w3.org/1999/xlink';@namespace e '';@namespace x 'http://www.w3.org/XML/1998/namespace';";

#[test]
fn svg_types_ask_for_a_namespace() {
    let body = "<rect id='box' class='c' width='4' height='4'/>";
    for (selector, expected) in [
        ("s|rect", true), ("*|rect", true), ("rect", true), ("s|*", true), ("*|*", true), ("S|rect", false), ("|rect", false), ("|*", false),
        ("o|rect", false), ("o|*", false), ("e|rect", false), ("u|rect", false), ("rect,u|rect", false), ("s|svg > s|rect.c", true), ("o|svg > rect", false),
        ("s |rect", false), ("s| rect", false), ("s|", false), ("|", false), ("s|s|rect", false), (":is(u|rect,s|rect)", true), (":not(o|rect)", true), (":not(s|*)", false), (":not(u|rect)", false),
    ] {
        assert_eq!(red(NAMES, selector, "", body), expected, "{selector}");
    }
    let default = "@namespace 'urn:o';@namespace s 'http://www.w3.org/2000/svg';";
    for (selector, expected) in [
        ("rect", false), ("*", false), (".c", false), ("#box", false), ("*|rect", true), ("*|*.c", true), ("s|rect", true), ("s|*:not(rect)", true), ("s|*:not(*)", true), ("s|*:is(.c)", true),
        ("s|*:is(*.c)", false), ("s|*:is(svg .c)", false), ("s|*:is(s|svg .c)", true), ("svg s|rect", false), ("s|svg s|rect", true),
    ] {
        assert_eq!(red(default, selector, "", "<rect id='box' class='c' width='4' height='4'/>"), expected, "{selector}");
    }
    // The address of SVG as the default changes nothing, and conditions know the prefixes.
    assert!(red("@namespace 'http://www.w3.org/2000/svg';", "rect.c", "", body));
    assert!(red(NAMES, "@supports selector(s|a){rect{fill:red!important}} .none", "", body));
    assert!(!red(NAMES, "@supports selector(u|a){rect{fill:red!important}} .none", "", body));
    // The rule counts at the start of its own sheet only.
    assert!(!red("rect{fill:blue}@namespace s 'http://www.w3.org/2000/svg';", "s|rect", "", body));
    assert!(!red("", "s|rect", "", &format!("<style>{NAMES}</style>{body}")));
}

#[test]
fn svg_attributes_have_no_namespace_unless_the_selector_names_one() {
    let root = "xmlns:o='urn:o' xmlns:link='http://www.w3.org/1999/xlink' xmlns:p='urn:p'";
    let body = "<g xmlns:q='urn:o'><rect id='box' width='4' height='4' t='1' q:t='2' p:t='3' o:only='Ab' link:title='x' xml:lang='en'/></g>";
    for (selector, expected) in [
        ("[t='1']", true), ("[t='2']", false), ("[|t='1']", true), ("[|t='2']", false), ("[*|t='1']", true), ("[*|t='2']", true), ("[*|t='3']", true), ("[*|t='4']", false),
        ("[o|t='2']", true), ("[o|t='1']", false), ("[o|t='3']", false), ("[only]", false), ("[o|only]", true), ("[o|only='ab']", false), ("[o|only='ab' i]", true), ("[o|only=ab I]", true), ("[o|only='ab's]", false),
        ("[o|only|=Ab]", true), ("[o\\:only]", false), ("[l|title=x]", true), ("[title]", false), ("[*|title]", true), ("[x|lang=en]", true), ("[lang]", false), ("[e|t='1']", true), ("[e|t='2']", false),
        ("[u|t]", false), ("rect,[u|t]", false), ("[*t]", false), ("[*|*]", false), ("[o|*]", false), ("[|]", false), ("[t='1' x]", false), ("[t='1' i s]", false), ("[t=1]", false), ("[ o|only ]", true), ("[xmlns]", false),
    ] {
        assert_eq!(red(NAMES, selector, root, body), expected, "{selector}");
    }
    // The default namespace is not for attributes.
    assert!(red("@namespace 'http://www.w3.org/2000/svg';", "[t]", "", "<rect id='box' width='4' height='4' t='1'/>"));
}

#[test]
fn elements_of_other_namespaces_are_siblings_in_svg_selectors() {
    let root = "xmlns:o='urn:o'";
    let body = "<g><o:rect class='k' o:a='1'/><rect id='box' width='4' height='4'/><o:rect>text<rect id='never'/></o:rect></g>";
    for (selector, expected) in [
        ("rect:first-child", false), ("rect:nth-child(2)", true), ("rect:nth-last-child(2)", true), ("g > rect:first-of-type", true), ("rect:last-of-type", true), ("rect:only-of-type", true), ("rect:only-child", false),
        ("o|rect + rect", true), ("s|rect + rect", false), (".k + rect", true), ("[o|a] ~ rect", true), ("* + rect", true), ("o|rect:empty + rect", true), ("o|rect:not(:empty) + rect", false), ("o|g > rect", false),
    ] {
        assert_eq!(red(NAMES, selector, root, body), expected, "{selector}");
    }
    assert!(!red(NAMES, "g:empty ~ rect", root, "<g><o:a/></g><rect id='box' width='4' height='4'/>"));
    // They are never drawn, in text, switches and references neither.
    let quiet = "<switch><o:rect/><rect id='box' width='4' height='4'/></switch><text><o:b>no</o:b></text><use href='#other'/><o:g id='other'><rect width='4' height='4' fill='lime'/></o:g><o:style>rect{fill:lime!important}</o:style>";
    assert!(red(NAMES, "rect", root, quiet));
}

#[test]
fn text_around_an_element_of_another_namespace_stays_one() {
    let mut work = super::work(None, &|| Ok(()));
    let plain = "<svg xmlns='http://www.w3.org/2000/svg' xmlns:o='urn:o'><o:a/><g/></svg>";
    assert_eq!(parse_xml(plain, true, &mut work).unwrap().len(), 2);
    let mut nodes = parse_xml("<svg xmlns='http://www.w3.org/2000/svg' xmlns:o='urn:o'><text>a <o:b>no<o:c/></o:b>b<o:d/><tspan>c</tspan><o:e/>d</text><style/></svg>", true, &mut work).unwrap();
    selector::drop_foreign(&mut nodes);
    let names: Vec<_> = nodes[1].children.iter().map(|&at| (nodes[at].name.as_str(), nodes[at].text.as_str())).collect();
    assert_eq!(names, [("#text", "a b"), ("tspan", ""), ("#text", "d")]);
}

#[test]
fn svg_lists_choose_the_siblings_that_count() {
    let body = "<g><rect class='k'/><rect/><g class='k'/><rect id='box' class='k last' width='4' height='4'/><o:x class='k'/><rect class='k'/></g>";
    for (selector, expected) in [
        ("rect:nth-child(3 of .k)", true), ("rect:nth-child(4)", true), ("rect:nth-child(4 of .k)", false), (":nth-child(2 of rect.k)", true), ("rect:nth-last-child(3 of .k)", true), ("rect:nth-last-child(2 of s|*.k)", true),
        ("rect:nth-child(odd of .k)", true), ("rect:nth-child(even of :not(.none))", true), ("rect:nth-child(1 of .last, .none)", true), ("rect:nth-child(1 of g + rect)", true), ("rect:nth-child(1 of .none)", false), ("rect:nth-child(3/**/of.k)", true),
        ("rect:nth-child(3of .k)", false), ("rect:nth-child(3 of)", false), ("rect:nth-child(3 of .k,)", false), ("rect:nth-child(3 of u|*)", false), ("rect:nth-of-type(2 of .k)", false), ("rect:nth-child(of .k)", false),
    ] {
        assert_eq!(red(NAMES, selector, "xmlns:o='urn:o'", body), expected, "{selector}");
    }
}

#[test]
fn svg_elements_with_white_space_only_are_empty() {
    let box_ = "<rect id='box' width='4' height='4'/>";
    for (first, expected) in [("<g/>", true), ("<g> \n\t</g>", true), ("<g><!--c--> </g>", true), ("<g>x</g>", false), ("<g>&#160;</g>", false), ("<g>&#13;</g>", false), ("<g><g/></g>", false), ("<g><o:a/></g>", false), ("<text> </text>", true), ("<text> x</text>", false), ("<o:g> </o:g>", true), ("<o:g>x</o:g>", false), ("<o:g><o:a/></o:g>", false)] {
        assert_eq!(red(NAMES, "*|*:empty + rect", "xmlns:o='urn:o'", &format!("{first}{box_}")), expected, "{first}");
    }
}

#[test]
fn svg_selectors_can_be_long_and_go_back() {
    let many = "<g/>".repeat(3000);
    let body = format!("{many}<g class='a'><g class='b'><g class='a'/><g class='c'><rect id='box' width='4' height='4'/></g></g></g>");
    for (selector, expected) in [
        (format!("{}g rect", "g ~ ".repeat(2900)), true), (format!("{}g rect", "g ~ ".repeat(3100)), false), (format!("{}rect", "g ".repeat(3)), true), (format!("{}rect", "g ".repeat(4)), false),
        (".a > .b rect".to_owned(), true), (".b > g rect".to_owned(), true), (".b > .a rect".to_owned(), false), (".a + .c > rect".to_owned(), true), ("g + .a > .b > .a ~ g rect".to_owned(), true), (".a .a ~ .c rect".to_owned(), true), (".c .a ~ .c rect".to_owned(), false),
        (format!("rect:is({}#box)", ".x,".repeat(3000)), true), (format!("rect:not({}#box)", ".x,".repeat(3000)), false),
    ] {
        assert_eq!(red("", &selector, "", &body), expected, "{}", &selector[..selector.len().min(30)]);
    }
}

#[test]
fn svg_selectors_know_languages_and_directions() {
    for (selector, found) in [
        ("rect:lang(en)", true), ("rect:lang('*-GB', de)", true), (":lang(de)", false), (":lang('')", false), ("rect:dir(ltr)", true),
        ("rect:dir(rtl)", false), ("rect:dir(x)", false), ("rect:not(:dir(rtl)):not(:visited):not(:read-only)", true), ("rect:lang(en,)", false), ("rect:lang(1)", false),
    ] {
        assert_eq!(red("", selector, "xml:lang='en-Latn-GB'", "<g><rect id='box' width='4' height='4'/></g>"), found, "{selector}");
    }
    assert!(red("", ":lang('')", "xml:lang='en'", "<g lang=''><rect id='box' width='4' height='4'/></g>"));
}
