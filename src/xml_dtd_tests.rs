//! Declarations of the internal subset and what they change.
use super::super::tests::{message, read, refused, tree};

fn subset(declarations: &str, element: &str) -> String { format!("<!DOCTYPE a [{declarations}]>{element}") }

/// The tree below the document type.
fn with(declarations: &str, element: &str) -> String {
    let text = tree(&subset(declarations, element));
    text.strip_prefix("<!a||>").unwrap().to_owned()
}

#[test]
fn the_document_type_keeps_its_name_and_identifiers() {
    assert_eq!(tree("<!DOCTYPE a><a/>"), "<!a||><a></>");
    assert_eq!(tree("<!DOCTYPE a SYSTEM 'b\"c.dtd' ><a/>"), "<!a||b\"c.dtd><a></>");
    assert_eq!(tree("<!DOCTYPE p:a\nPUBLIC \"-//X//Y 1.0//EN\"\n'http://x.test/y.dtd'[]><b/>"), "<!p:a|-//X//Y 1.0//EN|http://x.test/y.dtd><b></>");
    assert_eq!(tree("<!DOCTYPE a [ <!-- ]> --> <?b ]>?> ] ><a/>"), "<!a||><a></>");
    refused(&[
        ("White space", "<!DOCTYPEa><a/>"), ("name", "<!DOCTYPE ><a/>"), ("\">\"", "<!DOCTYPE a b><a/>"), ("\">\"", "<!DOCTYPE a system 'x'><a/>"),
        ("White space", "<!DOCTYPE a PUBLIC 'x'><a/>"), ("White space", "<!DOCTYPE a PUBLIC 'x''y'><a/>"), ("public identifier", "<!DOCTYPE a PUBLIC '{}' 'y'><a/>"),
        ("White space", "<!DOCTYPE a SYSTEM'x'><a/>"), ("too early", "<!DOCTYPE a ["), ("too early", "<!DOCTYPE a [<a/>".trim_end_matches("<a/>")), ("not a declaration", "<!DOCTYPE a [<a/>]><a/>"),
        ("not a declaration", "<!DOCTYPE a [x]><a/>"), ("one prefix", "<!DOCTYPE a:><a/>"), ("not allowed here", "<!doctype a><a/>"),
    ]);
}

#[test]
fn element_declarations_must_have_the_right_form() {
    for content in ["EMPTY", "ANY", "(#PCDATA)", "( #PCDATA )*", "(#PCDATA | b|c )*", "(b)", "(b?,c*,d+)", "( b | (c , d)* | e )+", "((((b))))", "(p:b)"] {
        assert_eq!(with(&format!("<!ELEMENT a {content}>"), "<a/>"), "<a></>", "{content}");
    }
    for content in ["", "b", "empty", "(#PCDATA|b)", "(#PCDATA,b)*", "()", "(b,c|d)", "(b", "(b))", "(b ?)", "(b,)", "(|b)", "(b c)", "(#pcdata)", "(b)(c)"] {
        message(&subset(&format!("<!ELEMENT a {content}>"), "<a/>"));
    }
    message(&subset("<!ELEMENT a(b)>", "<a/>"));
    message(&subset("<!ELEMENT 1 ANY>", "<a/>"));
    // Whether the document obeys them is not checked.
    assert_eq!(with("<!ELEMENT a EMPTY><!ELEMENT a EMPTY>", "<a><b/></a>"), "<a><b></></>");
    let deep = format!("<!ELEMENT a {}b{}>", "(".repeat(50_000), ")".repeat(50_000));
    assert_eq!(with(&deep, "<a/>"), "<a></>");
}

#[test]
fn internal_entities_are_replaced_in_content_and_in_values() {
    assert_eq!(with("<!ENTITY e 'one'>", "<a b='&e;-&e;'>[&e;]</a>"), r#"<a b="one-one">"[one]"</>"#);
    // Markup in the text makes nodes, in the namespaces of the place.
    assert_eq!(with("<!ENTITY e 'x<b c=\"1\">y</b><!--z-->'>", "<a xmlns='u'>&e;w</a>"),
        r#"<{u}a {http://www.w3.org/2000/xmlns/}xmlns="u">"x"<{u}b c="1">"y"</><!--z-->"w"</>"#);
    // The first declaration counts, and a reference may come before it.
    assert_eq!(with("<!ENTITY f '&e;!'><!ENTITY e '1'><!ENTITY e '2'>", "<a>&f;</a>"), r#"<a>"1!"</>"#);
    // Characters are put in when the entity is declared, other names later.
    // https://www.w3.org/TR/xml/#sec-entexpand
    assert_eq!(with("<!ENTITY e '<p>An ampersand (&#38;#38;) may be escaped\nnumerically (&#38;#38;#38;) or with a general entity\n(&amp;amp;).</p>' >", "<a>&e;</a>"),
        r#"<a><p>"An ampersand (&) may be escaped\nnumerically (&#38;) or with a general entity\n(&amp;)."</></>"#);
    assert_eq!(with("<!ENTITY lt '&#38;#60;'><!ENTITY amp 'other'>", "<a b='&lt;'>&lt;&amp;</a>"), r#"<a b="<">"<&"</>"#);
    assert_eq!(with("<!ENTITY e ''>", "<a b='&e;'>&e;</a>"), r#"<a b=""></>"#);
    refused(&[
        ("not declared", &subset("<!ENTITY e '1'>", "<a>&f;</a>")), ("not declared", &subset("<!ENTITY e '&f;'>", "<a>&e;</a>")), ("not contain \"<\"", &subset("<!ENTITY e '<b/>'>", "<a c='&e;'/>")),
        ("not contain \"<\"", &subset("<!ENTITY e '&#60;'>", "<a c='&e;'/>")), ("White space", &subset("<!ENTITY e'1'>", "<a/>")), ("colon", &subset("<!ENTITY e:f '1'>", "<a/>")),
        ("quoted value", &subset("<!ENTITY e>", "<a/>").replace("e>", "e >")), ("begin a reference", &subset("<!ENTITY e 'a & b'>", "<a/>")), ("no semicolon", &subset("<!ENTITY e '&b'>", "<a/>")),
        ("not complete", &subset("<!ENTITY e '&#xZ;'>", "<a/>")), ("\">\"", &subset("<!ENTITY e '1' '2'>", "<a/>")),
    ]);
    // An entity that nothing refers to may contain anything.
    assert_eq!(with("<!ENTITY e '<b>&f;'>", "<a/>"), "<a></>");
}

#[test]
fn elements_and_references_must_end_in_the_entity_that_they_begin_in() {
    refused(&[
        ("must end in the entity", &subset("<!ENTITY e '<b>'>", "<a>&e;</b></a>")), ("must end in the entity", &subset("<!ENTITY e '</b>'>", "<a><b>&e;</a>")),
        ("must end in the entity", &subset("<!ENTITY e '</b><b>'>", "<a><b>&e;</b></a>")), ("too early", &subset("<!ENTITY e '<!--'>", "<a>&e; --></a>")),
        ("too early", &subset("<!ENTITY e '<b'>", "<a>&e;/></a>")), ("begin a reference", &subset("<!ENTITY e '&#38;'>", "<a>&e;</a>")),
        ("no semicolon", &subset("<!ENTITY e '&#38;amp'>", "<a>&e;;</a>")), ("not contain \"]]>\"", &subset("<!ENTITY e ']]>'>", "<a>&e;</a>")),
        ("only at the start", &subset("<!ENTITY e '<?xml version=\"1.0\"?>'>", "<a>&e;</a>")),
    ]);
    assert_eq!(with("<!ENTITY e '<b/><c></c>'>", "<a><d>&e;</d></a>"), "<a><d><b></><c></></></>");
}

#[test]
fn entities_that_contain_themselves_are_refused() {
    let itself = "contains itself";
    refused(&[
        (itself, &subset("<!ENTITY e '&e;'>", "<a>&e;</a>")), (itself, &subset("<!ENTITY e 'x&f;'><!ENTITY f '<b>&g;</b>'><!ENTITY g '&e;'>", "<a>&e;</a>")),
        (itself, &subset("<!ENTITY e '&f;'><!ENTITY f '&e;'>", "<a b='&e;'/>")), (itself, &subset("<!ENTITY % p '&#37;p;'>%p;", "<a/>")),
        (itself, &subset("<!ENTITY % p '&#37;q;'><!ENTITY % q ' &#37;p; '>%q;", "<a/>")),
    ]);
    // The same entity twice in a row is no recursion.
    assert_eq!(with("<!ENTITY e '1'><!ENTITY f '&e;&e;'>", "<a b='&f;&f;'>&f;&f;</a>"), r#"<a b="1111">"1111"</>"#);
}

#[test]
fn growing_entities_are_bound_by_the_work_that_a_document_may_cost() {
    let mut declarations = "<!ENTITY e0 'aaaaaaaaaa'>".to_owned();
    for level in 1..12 { declarations += &format!("<!ENTITY e{level} '{}'>", format!("&e{};", level - 1).repeat(10)); }
    for element in ["<a>&e11;</a>", "<a b='&e11;'/>"] {
        let mut left = 1_000_000usize;
        let outcome = super::super::parse(&subset(&declarations, element), 100, &mut |units| { left = left.checked_sub(units).ok_or("no work left")?; Ok(()) });
        assert!(matches!(outcome, Err(super::super::Failure::Stopped(message)) if message == "no work left"));
    }
    assert_eq!(with(&declarations, "<a>&e2;</a>").len(), "<a>\"\"</>".len() + 1000);
    // Many levels of entities do not need the native stack.
    let mut deep = "<!ENTITY e0 'x'>".to_owned();
    for level in 1..20_000 { deep += &format!("<!ENTITY e{level} '&e{};'>", level - 1); }
    std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        assert!(read(&subset(&deep, "<a b='&e2000;'>&e2000;</a>")).is_ok());
    }).unwrap().join().unwrap();
}

#[test]
fn parameter_entities_stand_only_between_declarations() {
    assert_eq!(with("<!ENTITY % p '<!ENTITY e \"1\">'> %p; ", "<a>&e;</a>"), r#"<a>"1"</>"#);
    assert_eq!(with("<!ENTITY % p '<!ENTITY e \"1\"><!--x-->'><!ENTITY % q ' &#37;p; <?y?>'>%q;%q;", "<a>&e;</a>"), r#"<a>"1"</>"#);
    // General and parameter entities do not share names.
    assert_eq!(with("<!ENTITY e 'g'><!ENTITY % e '<!ATTLIST a b CDATA \"p\">'>%e;", "<a>&e;%e;</a>"), r#"<a b="p">"g%e;"</>"#);
    refused(&[
        ("inside of a declaration", &subset("<!ENTITY % p '1'><!ENTITY e '%p;'>", "<a/>")), ("inside of a declaration", &subset("<!ENTITY e '10%'>", "<a/>")),
        ("\"(\"", &subset("<!ENTITY % p 'ANY'><!ELEMENT a %p;>", "<a/>")), ("not a declaration", &subset("<!ENTITY % p 'x'>%p;", "<a/>")),
        ("too early", &subset("<!ENTITY % p '<!ELEMENT a '>%p; ANY>", "<a/>")), ("not a declaration", &subset("<!ENTITY % p ']'>%p;", "<a/>")),
        ("\";\"", &subset("<!ENTITY % p ''>%p ", "<a/>")), ("name", &subset("<!ENTITY % p ''>% p;", "<a/>")),
        ("only outside", &subset("<![INCLUDE[<!ENTITY e '1'>]]>", "<a/>")), ("only outside", &subset("<!ENTITY % p '<![IGNORE[x]]>'>%p;", "<a/>")),
    ]);
}

#[test]
fn declared_attributes_give_defaults_that_the_tag_can_replace() {
    let list = "<!ATTLIST a b CDATA 'x' c CDATA #IMPLIED d CDATA #REQUIRED e CDATA #FIXED \"y&#33;\" f (g|h) 'h'>";
    assert_eq!(with(list, "<a/>"), r#"<a b="x" e="y!" f="h"></>"#);
    assert_eq!(with(list, "<a f='g' b=''><a/><i/></a>"), r#"<a f="g" b="" e="y!"><a b="x" e="y!" f="h"></><i></></>"#);
    // Lists add up, and the first declaration of an attribute counts.
    assert_eq!(with("<!ATTLIST a b CDATA '1'><!ATTLIST a b CDATA '2' c CDATA '3'><!ATTLIST a>", "<a/>"), r#"<a b="1" c="3"></>"#);
    // Defaults can declare namespaces and use them.
    assert_eq!(with("<!ATTLIST a xmlns CDATA 'u' xmlns:p CDATA 'v' p:q CDATA 'w'>", "<a><b/></a>"),
        r#"<{u}a {http://www.w3.org/2000/xmlns/}xmlns="u" {http://www.w3.org/2000/xmlns/}xmlns:p="v" {v}p:q="w"><{u}b></></>"#);
    assert_eq!(with("<!ENTITY e '1'><!ATTLIST a b CDATA '&e;'>", "<a/>"), r#"<a b="1"></>"#);
    refused(&[
        ("not declared", &subset("<!ATTLIST a b CDATA '&e;'><!ENTITY e '1'>", "<a/>")), ("not a type", &subset("<!ATTLIST a b TEXT 'x'>", "<a/>")), ("quoted value", &subset("<!ATTLIST a b CDATA>", "<a/>").replace("A>", "A >")),
        ("White space", &subset("<!ATTLIST a b (c)'c'>", "<a/>")), ("name is missing", &subset("<!ATTLIST a b () 'c'>", "<a/>")), ("\"|\"", &subset("<!ATTLIST a b (c,d) 'c'>", "<a/>")),
        ("not contain \"<\"", &subset("<!ATTLIST a b CDATA '<'>", "<a/>")), ("White space", &subset("<!ATTLIST a b CDATA 'x'c CDATA 'y'>", "<a/>")),
        ("not a name", &subset("<!ATTLIST a b NOTATION (1) #IMPLIED>", "<a/>")), ("reserved", &subset("<!ATTLIST a xmlns:xml CDATA 'u'>", "<a/>")),
    ]);
    assert_eq!(with("<!ATTLIST a b NOTATION ( n | m ) 'm' c (1|-x) '1'>", "<a/>"), r#"<a b="m" c="1"></>"#);
}

#[test]
fn values_are_normalized_by_their_declared_type() {
    // https://www.w3.org/TR/xml/#AVNormalize
    let entities = "<!ENTITY d '&#xD;'><!ENTITY a '&#xA;'><!ENTITY da '&#xD;&#xA;'>";
    let value = "\n\nxyz";
    assert_eq!(with(entities, &format!("<a b='{value}' c='&d;&d;A&a;&#x20;&a;B&da;' e='&#xd;&#xd;A&#xa;&#xa;B&#xd;&#xa;'/>")), r#"<a b="  xyz" c="  A   B  " e="\r\rA\n\nB\r\n"></>"#);
    let list = format!("{entities}<!ATTLIST a b NMTOKENS #IMPLIED c ID #IMPLIED e IDREFS #IMPLIED>");
    assert_eq!(with(&list, &format!("<a b='{value}' c='&d;&d;A&a;&#x20;&a;B&da;' e='&#xd;&#xd;A&#xa;&#xa;B&#xd;&#xa;' f=' x  y '/>")),
        r#"<a b="xyz" c="A B" e="\r\rA\n\nB\r\n" f=" x  y "></>"#);
    assert_eq!(with("<!ATTLIST a b (x) ' x ' c ENTITY '\tx\n'>", "<a/>"), r#"<a b="x" c="x"></>"#);
}

#[test]
fn a_document_that_stands_alone_must_declare_its_entities_itself() {
    let missing = "<a b='1&e;2'>3&e;4</a>";
    // The declaration may be in a part that is not read.
    let known = r#"<a b="12">"34"</>"#;
    assert_eq!(tree(&format!("<!DOCTYPE a SYSTEM 'x.dtd'>{missing}")), format!("<!a||x.dtd>{known}"));
    assert_eq!(with("<!ENTITY % p SYSTEM 'x'>%p;", missing), known);
    assert_eq!(with("%unknown;", missing), known);
    for start in ["<!DOCTYPE a SYSTEM 'x.dtd'>", "<!DOCTYPE a [<!ENTITY % p SYSTEM 'x'>%p;]>", "<!DOCTYPE a [<!ENTITY % p '<!ENTITY e \"1\">'>%p;]>"] {
        assert!(message(&format!("<?xml version='1.0' standalone='yes'?>{start}{missing}")).contains("not declared"), "{start}");
    }
    assert!(message(&format!("<!DOCTYPE a>{missing}")).contains("not declared"));
    // After a part that is not read other declarations could be replaced.
    let later = "<!ENTITY e '1'><!ENTITY % p SYSTEM 'x'>%p;<!ENTITY f '2'><!ATTLIST a b CDATA '3'>";
    assert_eq!(with(later, "<a>&e;&f;</a>"), r#"<a>"1"</>"#);
    assert_eq!(tree(&format!("<?xml version='1.0' standalone='yes'?>{}", subset(later, "<a>&e;&f;</a>"))), r#"<!a||><a b="3">"12"</>"#);
    // They must have the right form all the same.
    message(&subset(&format!("{later}<!ENTITY g '&'>"), "<a/>"));
    message(&subset(&format!("{later}<!ATTLIST a c CDATA '&'>"), "<a/>"));
    message(&subset(&format!("{later}<!ATTLIST a c CDATA '<'>"), "<a/>"));
}

#[test]
fn entities_outside_of_the_document_are_never_read() {
    let external = "<!ENTITY e SYSTEM 'file:///C:/secret.txt'><!ENTITY f PUBLIC 'p' 'http://x.test/'>";
    assert_eq!(with(external, "<a>1&e;2&f;3</a>"), r#"<a>"123"</>"#);
    refused(&[
        ("outside of the document", &subset(external, "<a b='&e;'/>")), ("outside of the document", &subset(&format!("{external}<!ENTITY g '&f;'>"), "<a b='&g;'/>")),
        ("quoted value", &subset("<!ENTITY e PUBLIC 'p'>", "<a/>").replace("'p'", "'p' ")), ("White space", &subset("<!ENTITY e SYSTEM>", "<a/>")),
    ]);
}

#[test]
fn unparsed_entities_and_notations_are_declared_but_not_referred_to() {
    let picture = "<!NOTATION gif SYSTEM 'viewer.exe'><!NOTATION n PUBLIC 'x'><!NOTATION m PUBLIC 'x' 'y' ><!ENTITY pic SYSTEM 'a.gif' NDATA gif>";
    assert_eq!(with(&format!("{picture}<!ATTLIST a b ENTITY #IMPLIED>"), "<a b=' pic '/>"), r#"<a b="pic"></>"#);
    refused(&[
        ("not XML", &subset(picture, "<a>&pic;</a>")), ("outside of the document", &subset(picture, "<a b='&pic;'/>")), ("\">\"", &subset("<!ENTITY % p SYSTEM 'x' NDATA gif>", "<a/>")),
        ("\">\"", &subset("<!ENTITY e 'x' NDATA gif>", "<a/>")), ("White space", &subset("<!ENTITY e SYSTEM 'x' NDATA>", "<a/>")), ("\">\"", &subset("<!ENTITY e SYSTEM 'x'NDATA gif>", "<a/>")),
        ("needs an identifier", &subset("<!NOTATION n 'x'>", "<a/>")), ("quoted value", &subset("<!NOTATION n SYSTEM >", "<a/>")), ("colon", &subset("<!NOTATION n:m SYSTEM 'x'>", "<a/>")),
    ]);
}

#[test]
fn an_error_in_one_document_leaves_the_next_one_alone() {
    message(&subset("<!ENTITY e 'first'><!ATTLIST a b CDATA 'x'><!ELEMENT a>", "<a/>"));
    assert_eq!(tree("<a/>"), "<a></>");
    assert!(message("<a>&e;</a>").contains("not declared"));
}
