//! Names, values and joins of custom properties beyond the common ones.
//! https://www.w3.org/TR/css-variables-1/
use super::*;

/// The computed value that a declaration block gives to a custom property.
fn value(block: &str, name: &str) -> Option<String> {
    let variables = Variables::cascade(&Variables::default(), parse_declarations(block).iter(), &mut Budget::default());
    variables.read(name).unwrap().map(str::to_owned)
}

fn background(css: &str, body: &str) -> Option<u32> {
    let doc = crate::html::parse(&format!("<html><head><style>{css}</style></head><body>{body}</body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    compute(&doc, &HashMap::new())[node].background
}
const GREEN: Option<u32> = Some(0x008000);

#[test]
fn names_have_any_length_and_any_character() {
    let long = "--".to_owned() + &"component__element--state-".repeat(40);
    for (declared, used) in [
        (long.as_str(), long.as_str()), ("--a\\.5", "--a\\.5"), ("--a\\.5", "--a\\2e 5"), ("--\\66oo", "--foo"), ("--foo", "--\\66 oo"), ("--\u{e9}", "--\\e9"),
        ("--1", "--1"), ("---", "---"), ("--a\\:b", "--a\\:b"), ("--a\\ b", "--a\\ b"), ("--a\\(b", "--a\\(b"),
    ] {
        assert_eq!(background(&format!("#a{{{declared}:green;background:var({used})}}"), "<p id=a>"), GREEN, "{declared} {used}");
        assert_eq!(background(&format!("#a{{background:red;background:var( {used} ,green)}}"), "<p id=a>"), GREEN, "{declared} {used}");
    }
    for name in ["--", "-a", "a", "--a b", "--a.b", "", "'--a'", "--a()"] {
        assert_eq!(background(&format!("#a{{background:green;background:var({name})}}"), "<p id=a>"), GREEN, "{name}");
    }
}

#[test]
fn values_keep_their_tokens() {
    for (text, expected) in [
        ("url(it.png)", Some("url(it.png)")), ("url(a\\'b)", Some("url(a\\'b)")), ("url(//x/var(--n))", None), ("url(a'b)", None), ("'a\\'var(--n)'", Some("'a\\'var(--n)'")),
        ("gr\\65 en", Some("gr\\65 en")), ("{a:b;c:d}", Some("{a:b;c:d}")), ("[;]", Some("[;]")), ("a;b", Some("a")), ("a ! b", None), ("a)", None), ("[(])", None),
        ("v\\61r(--n)", Some("1")), ("VAR(--n)", Some("1")), ("var(--n)", Some("1")), ("f(var(--n), [var(--n)])", Some("f(1, [1])")),
        ("#var(--n)", Some("#var(--n)")), ("xvar(--n)", Some("xvar(--n)")), ("url(var)", Some("url(var)")), ("var(--n,)", Some("1")), ("var(--m,)", Some("")), ("var(--m, a, b)", Some("a, b")),
        ("var(--m,var(--n))", Some("1")), ("var(--m,var(--o))", None), ("var(--n,var(1))", None), ("var(--n;)", None), ("var(--n,!)", None), ("var(--n,(;))", Some("1")), ("var()", None),
    ] {
        assert_eq!(value(&format!("--n:1;--x:old;--x:{text}"), "--x").as_deref(), match expected { None if text != "var(--m,var(--o))" => Some("old"), other => other }, "{text}");
    }
    for text in ["gr\\65 en", "gr\\000065en", "\\67 reen", "r\\67 b(0 128 0)"] {
        assert_eq!(background(&format!("#a{{--x:{text};background:var(--x)}}"), "<p id=a>"), GREEN, "{text}");
        assert_eq!(background(&format!("#a{{background:var(--x,{text})}}"), "<p id=a>"), GREEN, "{text}");
    }
    let deep = "(".repeat(500) + "var(--n)" + &")".repeat(500);
    assert_eq!(value(&format!("--n:1;--x:{deep}"), "--x"), Some(deep.replace("var(--n)", "1")));
}

/// The table of CSS Syntax 3, section 9.
#[test]
fn a_comment_stands_only_where_two_tokens_would_become_another_one() {
    let columns = ["i", "f(1)", "url(u)", "-", "1", "1%", "1px", "-->", "(1)", "*", "%"];
    for (left, marks) in [
        ("i", "XXXXXXXXX.."), ("@i", "XXXXXXXX..."), ("#i", "XXXXXXXX..."), ("1px", "XXXXXXXX..."), ("#", "XXXXXXXX..."), ("-", "XXXXXXXX..."),
        ("1", "XXX.XXXX..X"), ("@", "XXXX...X..."), (".", "....XXX...."), ("+", "....XXX...."), ("/", ".........X."), ("1%", "..........."), ("(1)", "..........."), ("url(u)", "..........."), ("'s'", "..........."), (",", "..........."),
    ] {
        for (right, mark) in columns.iter().zip(marks.chars()) {
            let sign = if mark == 'X' { "/**/" } else { "" };
            assert_eq!(value(&format!("--l:{left};--r:{right};--x:var(--l)var(--r)"), "--x").as_deref(), Some(&*format!("{left}{sign}{right}")), "{left} {right}");
        }
    }
    assert_eq!(value("--e:;--a:a;--x:var(--a)var(--e)var(--a)", "--x").as_deref(), Some("a/**/a"));
    assert_eq!(value("--a:a;--x:b var(--a) c var(--a)", "--x").as_deref(), Some("b a c a"));
    // The two halves of a word or of a length give none when they are used.
    assert_eq!(background("#a{--a:gre;background:red;background:var(--a)en}", "<p id=a>"), None);
    assert_eq!(background("#a{background:red;background:rgb(var(--b,0) var(--c,128)var(--d, )var(--e,0))}", "<p id=a>"), GREEN);
}

#[test]
fn pictures_inside_of_a_style_sheet_have_any_length() {
    let picture = format!("url(\"data:image/png;base64,{}\")", "A".repeat(300_000));
    let doc = crate::html::parse(&format!("<html><head><style>:root{{--p:{picture}}}#a{{background:{picture} no-repeat green}}#b{{background-image:{picture}}}#c{{background:var(--p) green}}</style></head><body><p id=a><p id=b><p id=c></body></html>"));
    let styles = compute(&doc, &HashMap::new());
    for (id, color) in [("a", GREEN), ("b", None), ("c", GREEN)] {
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
        assert_eq!(styles[node].background_image.as_ref().map(|image| image.url.len()), Some(300_022), "{id}");
        assert_eq!(styles[node].background, color, "{id}");
    }
    for attribute in [format!("background:{picture} green"), format!("--p:{picture};background:var(--p) green")] {
        let doc = crate::html::parse(&format!("<p id=a style='{attribute}'>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        let style = &compute(&doc, &HashMap::new())[node];
        assert_eq!((style.background_image.as_ref().map(|image| image.url.len()), style.background), (Some(300_022), GREEN));
    }
    let address = "a".repeat(3000);
    assert_eq!(background(&format!("#a{{background:green;background:url({address})}}"), "<p id=a>"), GREEN);
}

#[test]
fn many_elements_with_properties_of_their_own_keep_their_values() {
    // Fifty properties on every element, as style systems do it.
    let all: String = (0..50).map(|n| format!("--u-{n}: ;")).collect();
    let mut body = String::new();
    for n in 0..3000 { body.push_str(&format!("<div class=b style='--i:{n}px'></div>")); }
    assert_eq!(background(&format!("*{{{all}}}:root{{--g:green}}.b{{--o:1;padding:var(--i);color:rgb(1 2 3 / var(--o))}}#a{{background:var(--g)}}"), &format!("{body}<p id=a>")), GREEN);
}

#[test]
fn an_element_that_asks_for_too_much_leaves_the_others_alone() {
    let css = format!("#b{{{}}}:root{{--g:green}}#a{{background:var(--g)}}", overflowing_map());
    assert_eq!(background(&css, "<p id=b><i id=c></i></p><p id=a>"), GREEN);
    // Its budget is used, and that of the document is not.
    let mut budget = Budget::with_remaining(ELEMENT * 2, ELEMENT * 2);
    assert!(Variables::cascade(&Variables::default(), parse_declarations(&overflowing_map()).iter(), &mut budget).blocked);
    let (work, copies) = budget.remaining();
    assert!((ELEMENT..ELEMENT * 2).contains(&work) && copies >= ELEMENT);
    assert_eq!((budget.usage().2, budget.usage().3), (false, false));
}

#[test]
fn written_names_can_be_read_again() {
    for (name, expected) in [("--a", "--a"), ("--a.5", "--a\\.5"), ("--a b", "--a\\ b"), ("a\\b", "a\\\\b"), ("1a", "\\31 a"), ("-1", "-\\31 "), ("-", "\\-"), ("--\u{e9}", "--\u{e9}"), ("a\nb", "a\\a b"), ("a\0", "a\u{fffd}")] {
        assert_eq!(syntax::written_name(name), expected, "{name:?}");
        assert_eq!(syntax::only_name(expected).unwrap(), name.replace('\0', "\u{fffd}"), "{name:?}");
    }
}

/// An address in a custom property is only text. The sheet of the property
/// that uses it says what it is relative to.
/// https://www.w3.org/TR/css-variables-1/#variables-in-shorthands
#[test]
fn an_address_follows_the_sheet_that_uses_it() {
    let doc = crate::html::parse("<!doctype html><style id=one>:root{--picture:url(own.png)}</style>\
        <style id=two>#a{background-image:var(--picture)}#b{background:var(--none,var(--picture)) no-repeat}</style>\
        <div id=a></div><div id=b></div><div id=c style='background-image:var(--picture)'></div><div id=d></div>");
    let find = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let styles = compute(&doc, &HashMap::new());
    for (id, sheet) in [("a", Some(find("two"))), ("b", Some(find("two"))), ("c", None)] {
        let picture = styles[find(id)].background_image.as_ref().expect(id);
        assert_eq!((picture.url.as_str(), picture.stylesheet), ("own.png", sheet), "{id}");
    }
    // To define or to inherit the property asks for no picture.
    assert!(styles[find("d")].background_image.is_none());
}
