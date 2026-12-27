use super::*;
use Kind::*;
use Value::{Boolean, Nodes, Number, String as TextValue};

fn limits() -> Limits { Limits { bytes: 65536, depth: 128, work: 1_000_000 } }

fn tree() -> Vec<Node> {
    let mut nodes = Vec::new();
    for (kind, parent, name, uri, value) in [
        (Root, None, "", "", ""),
        (Element, Some(0), "book", "", ""),
        (Namespace, Some(1), "x", "", "urn:x"),
        (Attribute, Some(1), "xml:lang", XML, "en-US"),
        (Element, Some(1), "chapter", "", ""),
        (Attribute, Some(4), "id", "", "one"),
        (Text, Some(4), "", "", "12"),
        (Comment, Some(1), "", "", "note"),
        (Element, Some(1), "chapter", "", ""),
        (Text, Some(8), "", "", "3"),
        (Element, Some(1), "x:price", "urn:x", ""),
        (Text, Some(10), "", "", "4"),
        (Instruction, Some(1), "go", "", "now"),
    ] {
        nodes.push(Node { kind, parent, name: name.into(), uri: uri.into(), value: value.into(),
            is_id: false, source: None });
    }
    nodes[5].is_id = true;
    nodes
}

fn eval(input: &str) -> Result<Value> {
    let mut env = Bindings::default();
    env.namespaces.insert("p".into(), "urn:x".into());
    env.variables.insert(("urn:x".into(), "n".into()), Number(2.0));
    env.variables.insert((String::new(), "set".into()), Nodes(vec![8, 4, 8]));
    evaluate(&tree(), 1, input, &env, limits(), &mut || false)
}

#[test]
fn all_axes_and_principal_kinds() {
    for (input, ids) in [
        ("/", vec![0]), ("self::*", vec![1]), ("parent::node()", vec![0]),
        ("child::*", vec![4, 8, 10]), ("attribute::*", vec![3]), ("namespace::x", vec![2]),
        ("//chapter/ancestor::*", vec![1]), ("p:*/ancestor-or-self::*", vec![1, 10]),
        ("descendant::text()", vec![6, 9, 11]), ("descendant-or-self::*", vec![1, 4, 8, 10]),
        ("chapter[1]/following::*", vec![8, 10]), ("p:*/preceding::text()", vec![6, 9]),
        ("chapter[1]/following-sibling::node()", vec![7, 8, 10, 12]),
        ("p:*/preceding-sibling::*", vec![4, 8]), ("chapter/@id/..", vec![4]),
        ("chapter/@id/following::text()", vec![6, 9, 11]),
        ("chapter/@id/following-sibling::node()", vec![]),
        ("processing-instruction('go') | comment()", vec![7, 12]),
        ("processing-instruction()", vec![12]), ("./@xml:lang", vec![3]),
    ] {
        assert_eq!(eval(input), Ok(Nodes(ids)), "{input}");
    }
}

#[test]
fn predicate_focus_and_document_order() {
    for (input, ids) in [
        ("chapter[position() = last()]", vec![8]), ("chapter[@id][1]", vec![4]),
        ("p:price/preceding::chapter[1]", vec![8]), ("(p:price/preceding::chapter)[1]", vec![4]),
        ("//text()[1]", vec![6, 9, 11]), ("(//text())[1]", vec![6]),
        ("$set[$p:n]/text()", vec![9]), ("$set | chapter | id('one')", vec![4, 8]),
        ("chapter[. > 5]", vec![4]), ("chapter[lang('EN')]", vec![4, 8]),
        ("chapter[not(@id)]", vec![8]), ("chapter[../p:price = 4]", vec![4, 8]),
    ] {
        assert_eq!(eval(input), Ok(Nodes(ids)), "{input}");
    }
}

#[test]
fn comparisons_and_precedence() {
    for input in [
        "chapter = 3 and chapter != 3", "chapter = '12' and chapter = true()",
        "chapter = chapter and chapter != chapter", "5 < chapter and chapter < 5",
        "not(missing != 'x')", "false() = missing", "1 + 2 * 3 = 7",
        "2 * -3 + 7 = 1", "5 mod -2 = 1", "8 div 4 div 2 = 1",
        "true() or $unbound", "not(false() and count('x'))", "true() or false() and false()",
        "number('1e3') != number('1e3')", "count(chapter | p:*) = 3",
        "floor(-1.2) = -2 and ceiling(-1.2) = -1", "boolean('0')",
    ] {
        assert_eq!(eval(input), Ok(Boolean(true)), "{input}");
    }
}

#[test]
fn core_library_and_published_examples() {
    for (input, expected) in [
        ("string(.)", "1234"), ("concat(name(p:*), '/', local-name(p:*), namespace-uri(p:*))", "x:price/priceurn:x"),
        ("string(sum(chapter))", "15"), ("string(id('missing one'))", "12"),
        ("substring('12345', 1.5, 2.6)", "234"), ("substring('12345', 0, 3)", "12"),
        ("substring('12345', 0 div 0, 3)", ""), ("substring('12345', -42, 1 div 0)", "12345"),
        ("substring('12345', -1 div 0, 1 div 0)", ""), ("substring('a🍏z', 2, 1)", "🍏"),
        ("substring-before('1999/04/01','/')", "1999"), ("substring-after('1999/04/01','/')", "04/01"),
        ("translate('bar','abc','ABC')", "BAr"), ("translate('aba','aab','YZ')", "YY"),
        ("normalize-space('  a  b  ')", "a b"), ("string(1 div round(-0.5))", "-Infinity"),
        ("string(round(-1.5))", "-1"), ("string(0 div 0)", "NaN"),
        ("string(contains('abc','b') and starts-with('abc','a'))", "true"),
        ("string(string-length('a🍏'))", "2"), ("string(-0)", "0"),
    ] {
        assert_eq!(eval(input), Ok(TextValue(expected.into())), "{input}");
    }
}

#[test]
fn malformed_and_unavailable() {
    for input in ["", "()", "//", ".[]", "..[1]", "a/", "a/(b)", "a//1", "a[", "a]",
        "a///b", "a[b]z", "foo::x", "1 2", "child::", "a::b::c", "count(,)", "$",
        "a +", "unknown()", "contains('a')", "node(2)", "1e3", "'open", "1 | /", "1[1]"] {
        assert!(eval(input).is_err(), "{input}");
    }
    assert_eq!(eval("q:a"), Err(Error::Namespace));
    assert_eq!(eval("$no"), Err(Error::Variable));
    assert_eq!(eval("count(3)"), Err(Error::Type));
    let mut invalid = tree();
    invalid[4].parent = Some(4);
    assert_eq!(evaluate(&invalid, 1, ".", &Bindings::default(), limits(), &mut || false), Err(Error::Tree));
}

#[test]
fn bounded_and_interruptible() {
    let run = |l| evaluate(&tree(), 1, "//chapter", &Bindings::default(), l, &mut || false);
    assert_eq!(run(Limits { bytes: 2, ..limits() }), Err(Error::Size));
    assert_eq!(run(Limits { work: 1, ..limits() }), Err(Error::Work));
    assert_eq!(eval(&"(".repeat(5000)), Err(Error::Depth));
    let deep = format!("{}1{}", "(".repeat(3000), ")".repeat(3000));
    assert_eq!(evaluate(&tree(), 1, &deep, &Bindings::default(),
        Limits { depth: 4000, ..limits() }, &mut || false), Ok(Number(1.0)));
    let mut calls = 0;
    assert_eq!(evaluate(&tree(), 1, "//*", &Bindings::default(), limits(),
        &mut || { calls += 1; calls > 20 }), Err(Error::Cancelled));
}

#[test]
fn xml_snapshot_and_expanded_names() {
    let input = "<b xmlns:q='urn:q'><q:x q:a='ok' key='k'>a<![CDATA[b]]>c</q:x></b>";
    let doc = crate::html::xml::parse(input, 100, &mut |_| Ok(())).unwrap();
    let nodes = xml::from_xml(&doc, limits(), &mut || false, &|_, key| key == "key").unwrap();
    let mut env = Bindings::default();
    env.namespaces.insert("p".into(), "urn:q".into());
    let run = |s| evaluate(&nodes, 0, s, &env, limits(), &mut || false);
    assert_eq!(run("name(/b/p:x)"), Ok(TextValue("q:x".into())));
    assert_eq!(run("string(//p:x/@p:a)"), Ok(TextValue("ok".into())));
    assert_eq!(run("count(//text())"), Ok(Number(1.0)));
    assert_eq!(run("string(id('k'))"), Ok(TextValue("abc".into())));
    assert_eq!(run("string(//p:x/namespace::q)"), Ok(TextValue("urn:q".into())));
}

#[test]
fn revision_invalidates_cursor_only() {
    let result = eval("chapter").unwrap();
    let mut cursor = result.cursor(3).unwrap();
    assert_eq!(cursor.next(3), Ok(Some(4)));
    assert_eq!(cursor.next(4), Err(Error::Invalidated));
    assert_eq!(cursor.next(3), Err(Error::Invalidated));
    assert_eq!(result, Nodes(vec![4, 8]));
}
