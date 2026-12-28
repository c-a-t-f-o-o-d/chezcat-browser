//! Which elements a selector with namespaces, prefixes and mixed case finds.
use super::*;

const HTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";

/// The IDs of the elements that the rules of a sheet give 37 pixels.
fn styled(doc: &Document) -> String {
    let styles = compute(doc, &HashMap::new());
    (0..doc.nodes.len()).filter(|&node| styles[node].width == Length::Px(37.0)).filter_map(|node| doc.attr(node, "id")).collect::<Vec<_>>().join(" ")
}
fn xml(body: &str, sheet: &str) -> Document {
    let page = format!("<html xmlns='{HTML}' xmlns:s='{SVG}' xmlns:x='urn:x' xmlns:o='urn:x' xmlns:y='urn:y'><head><style><![CDATA[{sheet}]]></style></head><body>{body}</body></html>");
    crate::html::xml::parse_page(&page, None, false, &|| Ok(())).unwrap().0
}
fn html(body: &str, sheet: &str) -> Document { crate::html::parse(&format!("<!doctype html><style>{sheet}</style><body>{body}")) }
/// The same for one selector behind the head of a sheet.
fn found(body: &str, head: &str, selector: &str) -> String { styled(&xml(body, &format!("{head}{selector}{{width:37px}}"))) }

const TYPES: &str = "<p id='h' class='c'/><s:p id='s' class='c'/><x:p id='x' class='c'/><o:P id='X'/><y:p id='y'/><p xmlns='' id='n' class='c'/>";

#[test]
fn a_type_and_a_star_ask_for_a_namespace() {
    let head = format!("@namespace s \"{SVG}\";@namespace a url( urn:x );@namespace z '';");
    for (selector, expected) in [
        ("a|p", "x"), ("a|P", "X"), ("a|*[id]", "x X"), ("s|p", "s"), ("s|*", "s"), ("z|p", "n"), ("|p", "n"), ("|*", "n"), ("*|p", "h s x y n"), ("*|*[id]", "h s x X y n"),
        // Without a default namespace, a plain name is one of every namespace.
        ("p", "h s x y n"), ("*[id]", "h s x X y n"), (".c", "h s x n"),
        ("a/**/|/**/p", "x"), ("\\61|p", "x"), ("a|p.c:not(y)", "x"), ("p~a|P", "X"), ("a|p+a|P", "X"), ("a|p , s|p", "s x"),
        // These are no names with a prefix, or their prefix is unknown.
        ("a |p", ""), ("a| p", ""), ("a||p", ""), ("b|p", ""), ("A|p", ""), ("y|p", ""), ("p,b|p", ""), ("a|", ""), ("|", ""), ("*|", ""), ("a|b|p", ""), ("p|.c", ""), (".c|p", ""),
        (":not(b|p)", ""), (":is(b|p,a|p)", "x"), (":where(b|*,|p)", "n"), (":has(b|p)", ""),
    ] {
        assert_eq!(found(TYPES, &head, selector), expected, "{selector}");
    }
}

#[test]
fn a_default_namespace_counts_for_types_and_whole_compounds() {
    let head = format!("@namespace '{HTML}';@namespace a 'urn:x';");
    for (selector, expected) in [
        ("p", "h"), ("[id]", "h"), (".c", "h"), ("#x", ""), ("*|*#x", "x"), ("*[id]", "h"), ("*|*[id]", "h s x X y n"), ("a|*", "x X"), ("*|*.c", "h s x n"), (":nth-child(1)[id]", "h"),
        ("body>.c", "h"), ("body>a|p", "x"), ("*|*:not(p)[id]", "s x X y n"),
        // The subject of an argument is free of it, unless it has a type or `*`.
        ("*|*:is(.c)", "h s x n"), ("*|*:is(*.c)", "h"), ("*|*:not(.c)[id]", "X y"), ("*|*:not(*.c)[id]", "s x X y n"), ("*|*:where(#s,p)", "h s"), ("*|*:is(:not(.c))[id]", "X y"),
        // Only the subject is free, not what stands before it.
        ("*|*:is([id]+.c)", "s"), ("*|*:is(*|*+.c)", "s x n"), (":is(.c)", "h"),
        // Relative selectors are no such arguments.
        ("body:has(>#x)", ""), ("*|*:is(body):has(>#h) #h", "h"),
    ] {
        assert_eq!(found(TYPES, &head, selector), expected, "{selector}");
    }
    // An empty address stands for no namespace.
    for (selector, expected) in [("p", "n"), (".c", "n"), ("*|p", "h s x y n")] {
        assert_eq!(found(TYPES, "@namespace '';", selector), expected, "{selector}");
    }
}

#[test]
fn namespaces_stand_at_the_start_of_a_sheet() {
    let has = |source: &str| {
        let names = Namespaces::of(&syntax::prepared(source.into()));
        let mut list: Vec<_> = names.prefixes.iter().map(|(prefix, address)| format!("{prefix}={address}")).chain(names.default.iter().map(|address| format!("={address}"))).collect();
        list.sort();
        list.join(" ")
    };
    for (source, expected) in [
        ("", ""), ("p{}", ""), ("@namespace a 'b'", "a=b"), ("@namespace a 'b", "a=b"), ("@namespace a url(b", "a=b"), ("@NameSpace a\"b\";", "a=b"), ("@n\\61mespace a 'b';", "a=b"),
        ("@namespace/**/a/**/'b'/**/;", "a=b"), ("@namespace'b';", "=b"), ("@namespace url('b');", "=b"), ("@namespace URL( b );", "=b"), ("@namespace url 'b';", "url=b"), ("@namespace url url(b);", "url=b"),
        ("@namespace a '';", "a="), ("@namespace a url();", "a="), ("@namespace a 'HTTP://B/../%41';", "a=HTTP://B/../%41"), ("@namespace a 'b\\63 ';", "a=bc"), ("@namespace \\31 'b';", "1=b"),
        ("@namespace a 'b';@namespace a 'c';@namespace 'd';@namespace 'e';@namespace A 'f';", "=e A=f a=c"),
        // What is not valid is left out and does not end the start.
        ("@namespace a;@namespace;@namespace a b 'c';@namespace a 'b' c;@namespace a 'b' 'c';@namespace a b;@namespace a url(b c);@namespace a src('b');@namespace a 'b'{}@namespace d 'e';", "d=e"),
        ("@charset 'utf-8';@import 'x';<!-- --> @unknown x;@unknown{}{}a|p{}p,{}@namespace a 'b';", "a=b"), ("@layer x;@namespace a 'b';", "a=b"), ("@layer x;@import 'x';@namespace a 'b';", "a=b"),
        ("@import;@layer x;@namespace a 'b';", "a=b"),
        // Every other valid rule ends it.
        ("p{}@namespace a 'b';", ""), ("@media print{}@namespace a 'b';", ""), ("@layer x{}@namespace a 'b';", ""), ("@font-face{}@namespace a 'b';", ""), ("@import 'x';@layer x;@namespace a 'b';", ""),
        ("@namespace a 'b';@layer x;@namespace c 'd';", "a=b"), ("@namespace a 'b';a|p{}@namespace c 'd';", "a=b"), ("@namespace a 'b';c|p{}@namespace c 'd';", "a=b c=d"),
        ("@media all{@namespace a 'b';}", ""), ("@supports(color:red){@namespace a 'b';}", ""),
    ] {
        assert_eq!(has(source), expected, "{source}");
    }
}

const ATTRIBUTES: &str = "<p id='plain' t='1'/><p id='x' x:t='1'/><p id='o' o:t='2'/><p id='y' y:t='1'/><p id='all' t='0' x:t='2' y:t='1'/><p id='X' x:T='1'/><p id='lang' xml:lang='EN'/>";

#[test]
fn an_attribute_has_no_namespace_unless_the_selector_names_one() {
    let head = format!("@namespace '{HTML}';@namespace a 'urn:x';@namespace b 'urn:y';@namespace z '';@namespace xml 'http://www.w3.org/XML/1998/namespace';");
    for (selector, expected) in [
        ("[t]", "plain all"), ("[|t]", "plain all"), ("[z|t]", "plain all"), ("[t='1']", "plain"), ("[|t='1']", "plain"), ("[a|t]", "x o all"), ("[a|t='1']", "x"), ("[a|t='2']", "o all"), ("[b|t]", "y all"),
        ("[*|t]", "plain x o y all"), ("[*|t='0']", "all"), ("[*|t='2']", "o all"), ("[*|t='1']", "plain x y all"), ("[*|t='3']", ""), ("[a|T]", "X"), ("[a|t][b|t]", "all"), ("[a|t|='2']", "o all"), ("[a|t|=2]", ""),
        ("[xml|lang|='en' i]", "lang"), ("[xml|lang='en']", ""), ("[*|lang='EN']", "lang"), ("[ a/**/|/**/t ]", "x o all"), ("[a|t^='2']", "o all"), ("[a|t*='2' s]", "o all"), ("[*|t~='2']", "o all"), ("[*|t$='2']", "o all"),
        // Neither the markup nor another case declares a prefix.
        ("[y|t]", ""), ("[A|t]", ""), ("[o|t]", ""), ("[t],[y|t]", ""), (":is([t],[y|t])", "plain all"), ("[*]", ""), ("[*|*]", ""), ("[a|*]", ""), ("[a |t]", ""), ("[a| t]", ""), ("[a||t]", ""), ("[|=t]", ""),
        ("[t|]", ""), ("[t|='1']", "plain"), ("[t|/**/='1']", "plain"),
    ] {
        assert_eq!(found(ATTRIBUTES, &head, selector), expected, "{selector}");
    }
}

const LISTED: [&str; 46] = ["accept", "accept-charset", "align", "alink", "axis", "bgcolor", "charset", "checked", "clear", "codetype", "color", "compact", "declare", "defer", "dir", "direction",
    "disabled", "enctype", "face", "frame", "hreflang", "http-equiv", "lang", "language", "link", "media", "method", "multiple", "nohref", "noresize", "noshade", "nowrap", "readonly", "rel", "rev", "rules",
    "scope", "scrolling", "selected", "shape", "target", "text", "type", "valign", "valuetype", "vlink"];

#[test]
fn the_document_and_the_element_decide_about_case() {
    let css = |selector: &str| format!("{selector}{{width:37px}}");
    // Listed values fold for HTML elements in HTML documents, whether the
    // element knows the attribute or not.
    for name in LISTED {
        let body = format!("<div id=h {name}=aBc></div><svg id=s {name}=aBc></svg><math id=m {name}=aBc></math>");
        let text = format!("<div id='h' {name}='aBc'/><s:svg id='s' {name}='aBc'/>");
        for (value, in_html, in_xml) in [("'ABC'", "h", ""), ("'aBc'", "h s m", "h s"), ("'ABC' i", "h s m", "h s"), ("'ABC' s", "", ""), ("'aBc' s", "h s m", "h s")] {
            assert_eq!(styled(&html(&body, &css(&format!("[{name}={value}]")))), in_html, "{name} {value}");
            assert_eq!(found(&text, "", &format!("[{name}={value}]")), in_xml, "{name} {value}");
        }
    }
    for (operator, value) in [("=", "ABC"), ("~=", "ABC"), ("|=", "ABC"), ("^=", "AB"), ("$=", "BC"), ("*=", "B")] {
        let body = "<div id=h type=aBc title=aBc></div><svg id=s type=aBc title=aBc></svg>";
        for (attribute, flag, expected) in [("type", "", "h"), ("title", "", ""), ("type", " i", "h s"), ("title", " i", "h s"), ("type", " s", "")] {
            // The middle sign has the case of the value for one operator only.
            if value == "B" && (flag != " i" || attribute == "title") { continue; }
            assert_eq!(styled(&html(body, &css(&format!("[{attribute}{operator}'{value}'{flag}]")))), expected, "{attribute}{operator}{flag}");
        }
    }
    for (value, expected) in [("'b'", "h"), ("'B'", "h s"), ("'b' i", "h s"), ("'b' s", "")] {
        assert_eq!(styled(&html("<div id=h type=aBc></div><svg id=s type=aBc></svg>", &css(&format!("[type*={value}]")))), expected, "{value}");
    }
    // Only ASCII letters fold.
    assert_eq!(styled(&html("<p id=a type='\u{e9}\u{212a}'>", &css("[type='\u{c9}k'],[type='\u{e9}k' i]"))), "");
    // Names fold in the same places.
    let markup = "<DIV id=h Data-X=1></DIV><svg id=s viewBox='0 0 1 1' data-x=1><linearGradient id=g /></svg>";
    for (selector, expected) in [("DIV", "h"), ("div", "h"), ("[DATA-x]", "h"), ("[data-x]", "h s"), ("[viewBox]", "s"), ("[viewbox]", ""), ("[VIEWBOX]", ""), ("linearGradient", "g"), ("lineargradient", ""), ("SVG", "")] {
        assert_eq!(styled(&html(markup, &css(selector))), expected, "{selector}");
    }
    let markup = "<div id='h' Data-X='1'/><Div id='D' data-x='1'/><s:svg id='s' viewBox='0'/>";
    for (selector, expected) in [("div", "h"), ("Div", "D"), ("DIV", ""), ("[Data-X]", "h"), ("[data-x]", "D"), ("[DATA-X]", ""), ("[viewBox]", "s")] {
        assert_eq!(found(markup, "", selector), expected, "{selector}");
    }
}

#[test]
fn one_flag_can_follow_a_value() {
    let body = "<p id='a' t='aB'/><p id='b' t='ab'/><p id='i' t='abi'/><p id='e' t='\u{e9}'/><p id='d' t='e\u{301}'/>";
    for (selector, expected) in [
        ("[t='AB'i]", "a b"), ("[t=AB I]", "a b"), ("[t=AB/**/i]", "a b"), ("[t='AB' \\69]", "a b"), ("[t='AB' \\49 ]", "a b"), ("[t='ab's]", "b"), ("[t=ab S]", "b"), ("[t='ab' \\73]", "b"), ("[t='AB' s]", ""),
        // Without a sign between them, both are the value.
        ("[t=abi]", "i"), ("[t=ab\\69]", "i"),
        ("[t=ab 'i']", ""), ("[t='ab' x]", ""), ("[t='ab' is]", ""), ("[t='ab' i i]", ""), ("[t='ab' i s]", ""), ("[t i]", ""), ("[t s]", ""), ("p,[t='ab' x]", ""),
        ("[t='\u{e9}']", "e"), ("[t='\u{c9}' i]", ""), ("[t='\u{e9}' s]", "e"), ("[t='e\u{301}' i]", "d"), ("[t='E\u{301}' i]", "d"),
    ] {
        assert_eq!(found(body, "", selector), expected, "{selector}");
    }
}

#[test]
fn classes_and_ids_fold_in_quirks_mode_only() {
    let body = "<p id=One class='Big \u{c9}'></p><svg id=two class=big></svg>";
    let page = |start: &str, sheet: &str| styled(&crate::html::parse(&format!("{start}<style>{sheet}{{width:37px}}</style><body>{body}")));
    for (selector, quirks, standard) in [
        (".BIG", "One two", ""), (".big", "One two", "two"), ("#one", "One", ""), ("#One", "One", "One"), (".\u{e9}", "", ""), (".\u{c9}", "One", "One"),
        // Attribute selectors do not.
        ("[class='BIG']", "", ""), ("[class~='big']", "two", "two"), ("[id='one']", "", ""), (":is(.BIG)", "One two", ""), ("p:not(.BIG)", "", "One"),
    ] {
        assert_eq!(page("", selector), quirks, "{selector}");
        assert_eq!(page("<!doctype html>", selector), standard, "{selector}");
        assert_eq!(page("<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Transitional//EN' 'x'>", selector), standard, "{selector}");
    }
    // An XML document without a type has no such mode.
    assert_eq!(found("<p id='One' class='Big'/>", "", ".BIG,#one"), "");
    // A large sheet finds its rules through an index of names.
    let many: String = (0..700).map(|at| format!(".other-{at}{{width:1px}}")).collect();
    assert_eq!(styled(&crate::html::parse(&format!("<style>{many}.BIG{{width:37px}}</style><body>{body}"))), "One two");
}

#[test]
fn siblings_of_a_type_share_namespace_and_name() {
    let body = "<div><p id='h1'/><x:p id='x1'/><p xmlns='' id='n1'/><y:p id='y1'/><o:p id='x2'/><s:p id='s1'/><p id='h2'/><p xmlns='' id='n2'/><P id='H1'/></div>";
    for (selector, expected) in [
        ("div>*:first-of-type", "h1 x1 n1 y1 s1 H1"), ("div>*:last-of-type", "y1 x2 s1 h2 n2 H1"), ("div>*:only-of-type", "y1 s1 H1"), ("div>*:nth-of-type(2)", "x2 h2 n2"), ("div>*:nth-last-of-type(2)", "h1 x1 n1"),
        ("@namespace a 'urn:x';a|p:last-of-type", "x2"),
    ] {
        assert_eq!(found(body, "", selector), expected, "{selector}");
    }
    assert_eq!(styled(&html("<div><a id=a></a><svg id=s><a id=b></a></svg><svg id=t></svg><a id=c></a></div>", "div>*:last-of-type,a:only-of-type{width:37px}")), "b t c");
}

#[test]
fn a_condition_knows_the_prefixes_of_its_sheet() {
    let body = "<p id='a'/>";
    let head = "@namespace a 'urn:x';";
    for (condition, holds) in [("selector(a|p)", true), ("selector(b|p)", false), ("selector([a|t])", true), ("selector([b|t])", false), ("not selector(b|p)", true), ("selector(*|p)", true), ("selector(|p)", true), ("selector(:is(b|p))", false)] {
        let sheet = format!("@supports {condition}{{p{{width:37px}}}}");
        assert_eq!(found(body, head, &format!("{sheet}q")), if holds { "a" } else { "" }, "{condition}");
    }
    assert!(!supports::rule("selector(a|p)") && supports::rule("selector(*|p)"));
}

#[test]
fn scripts_have_no_prefixes() {
    let doc = xml(TYPES, "@namespace x 'urn:x';");
    let all: Vec<usize> = (0..doc.nodes.len()).collect();
    let ids = |selector: &str| query_all(&doc, selector, &all, None, &mut 100_000).map(|found| found.into_iter().filter_map(|node| doc.attr(node, "id")).collect::<Vec<_>>().join(" "));
    assert_eq!(ids("*|p").as_deref(), Ok("h s x y n"));
    assert_eq!(ids("|p").as_deref(), Ok("n"));
    assert_eq!(ids("[|class]").as_deref(), Ok("h s x n"));
    for selector in ["x|p", "x|*", "[x|class]", "p,x|p"] { assert!(ids(selector).is_err(), "{selector}"); }
    assert_eq!(ids(":is(x|p,|p)").as_deref(), Ok("n"));
}

#[test]
fn a_mark_around_an_imported_sheet_keeps_its_namespaces() {
    let names = Namespaces::of("@namespace 'a\"\\\\b}\\a ';@namespace \\31 \\| 'c';@namespace d '';");
    let scope = names.scope();
    let (name, end) = syntax::name_at(&scope, 1).unwrap();
    assert_eq!(Namespaces::of_scope(&name, &scope[end..scope.len() - 1]), Some(names));
    assert!(syntax::whole(&scope[..scope.len() - 1]));
    assert_eq!(Namespaces::of_scope("media", "print"), None);
}

#[test]
fn the_document_is_no_element() {
    let doc = |selector: &str| crate::html::parse(&format!("<!doctype html><html id=r><head><style>{selector}{{width:37px}}</style></head><body id=b>"));
    for (selector, expected) in [
        ("* html", ""), ("*>html", ""), (":not(p)>html", ""), ("*|* body", "b"), ("* * body", ""), (":nth-child(1)>html", ""), (":is(*) html", ""),
        ("html:only-child", "r"), (":root:first-of-type", "r"), ("html:not(* html)", "r"), ("html>body", "b"),
    ] {
        let doc = doc(selector);
        assert_eq!(styled(&doc), expected, "{selector}");
        let all: Vec<usize> = (0..doc.nodes.len()).collect();
        let found = query_all(&doc, selector, &all, None, &mut 100_000).unwrap();
        assert_eq!(found.into_iter().map(|node| doc.attr(node, "id").unwrap_or("?")).collect::<Vec<_>>().join(" "), expected, "{selector}");
    }
}
