//! Where tokens, declarations and rules end, and what a mistake costs.
//! https://www.w3.org/TR/css-syntax-3/
use super::*;
use super::super::*;

/// Style sheets that make the box `a` green when a mistake in them costs no
/// more than the standard says.
const SHEETS: &[(&str, &str)] = &[
    ("a line break ends a string",
        "#a{background:green;content:\"abc\n;color:red}\n#a{width:20px}#a{background:red;content:\"x\n;background:green}"),
    ("quote in url",
        "#a{background:red;background:url(a'b);background:green}"),
    ("quote in url, next rule",
        "#b{background:url(a\"b)}#a{background:green}"),
    ("comment sign in url",
        "#b{background:url(//x/*.png)}#a{background:green}"),
    ("brace in url",
        "#b{background:url(a{b)}#a{background:green}"),
    ("closing brace in url",
        "#b{background:url(a}b)}#a{background:green}"),
    ("bad url with paren",
        "#b{background:url(a b(c)}#a{background:green}"),
    ("CDO CDC",
        "<!-- #a{background:green} -->"),
    ("CDC then rule",
        "--> #a{background:green}"),
    ("stray } drops rule",
        "#a{background:green} } #a{background:red}"),
    ("; drops rule",
        "#a{background:green} foo; #a{background:red}"),
    ("[ not closed by )",
        "#a{background:green} #a{width:[);background:red;]}"),
    ("( not closed by ]",
        "#a{background:green} #a{width:(];background:red;)}"),
    ("} in ( of declaration",
        "#a{background:green} #a{width:(};background:red)}"),
    ("escaped at-name",
        "@\\6d edia screen{#a{background:green}}"),
    ("at-rule in block",
        "#a{background:red; @foo{a:b} background:green}"),
    ("at-statement in block",
        "#a{background:red; @foo a; background:green}"),
    ("rule in block",
        "#a{background:red; .y{color:red} background:green}"),
    ("important spaced",
        "#a{background:green ! important;background:red}"),
    ("important comment",
        "#a{background:green!/**/important;background:red}"),
    ("important escaped",
        "#a{background:green !\\69mportant;background:red}"),
    ("important upper",
        "#a{background:green !IMPORTANT;background:red}"),
    ("escaped property",
        "#a{b\\61 ckground:green}"),
    ("escaped keyword",
        "#a{background:gr\\65 en}"),
    ("unclosed comment",
        "#a{background:green} /* a"),
    ("unclosed block",
        "#a{background:green"),
    ("unclosed url",
        "#a{background:green;background-image:url(a"),
    ("number comment unit",
        "#a{background:red;width:20px;background:green;width:1/**/0px}"),
    ("nbsp in value",
        "#a{background:green;background:red\u{a0}}"),
    ("ideographic space",
        "#a{background:green;background:red\u{3000}}"),
    ("nbsp before name",
        "#a{background:green;\u{a0}background:red}"),
    ("form feed space",
        "#a\u{c}{background:\u{c}green\u{c}}"),
    ("block in value",
        "#a{background:green;background:red {}}"),
    ("empty decls",
        "#a{;;;background:green;;}"),
    ("colonless",
        "#a{background red;background:green}"),
    ("space before colon",
        "#a{background :green}"),
    ("unknown at with block",
        "@foo a{b{c:d}} #a{background:green}"),
    ("unknown at with ;",
        "@foo a; #a{background:green}"),
    ("at with } in (",
        "@foo (}) ; #a{background:green}"),
    ("import with url ;",
        "@import url(a;b); #a{background:green}"),
    ("import quote in url",
        "@import url(a'b); #a{background:green}"),
    ("media unclosed",
        "@media screen{#a{background:green}"),
    ("escaped newline in string",
        "#a{background:red;content:\"a\\\nb\";background:green}"),
    ("escaped brace id",
        "#a\\{b{color:red}#a{background:green}"),
    ("hash comment",
        "#a/**/{background:green}"),
    ("bad selector in list",
        "#a{background:green}#a,&&{background:red}"),
    ("string in selector",
        "#a[title=\"}\"],#a{background:green}"),
    ("dollar name",
        "#a{background:green;$background:red}"),
    ("star hack",
        "#a{background:green;*background:red}"),
    ("nested media in body",
        "#a{background:red;@media print{a:b;c:d} background:green}"),
    ("escape at end of value",
        "#a{background:green;color:\\"),
    ("url upper",
        "#b{background:URL(a'b)}#a{background:green}"),
    ("escaped url name",
        "#b{background:u\\72l(a'b)}#a{background:green}"),
    ("url quoted with brace",
        "#b{background:url( \"a}b\" )}#a{background:green}"),
    ("src url with ;",
        "#a{background:red;background-image:url(a;b);background-color:green}"),
    ("a name longer than any property",
        "#a{xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx:1;background:green}"),
];

fn color(page: &str, external: &[&str]) -> Option<u32> {
    let doc = crate::html::parse(page);
    let find = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id));
    let sheets = external.iter().enumerate().map(|(index, sheet)| (find(&format!("sheet{index}")).unwrap(), (*sheet).to_owned())).collect();
    compute(&doc, &sheets)[find("a").unwrap()].background
}

#[test]
fn a_mistake_in_a_style_sheet_costs_the_declaration_or_rule_that_holds_it() {
    let mut wrong = Vec::new();
    for (what, sheet) in SHEETS {
        for sheet in [(*sheet).to_owned(), sheet.replace('\n', "\r\n"), sheet.replace('\n', "\r")] {
            if color(&format!("<html><body><style>{sheet}</style><div id=a>x</div>"), &[]) != Some(0x008000) { wrong.push(format!("{what} in a style element: {sheet:?}")); }
            if color("<html><body><link id=sheet0 rel=stylesheet href=a.css><div id=a>x</div>", &[&sheet]) != Some(0x008000) { wrong.push(format!("{what} in a file: {sheet:?}")); }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_mistake_in_a_style_attribute_costs_one_declaration() {
    for (style, expected) in [
        ("background:green;width:url(a'b);height:1px", true),
        ("background:url(a'b);background:green", true),
        ("background:red;@media print{a:b} background:green", true),
        ("background:red;b{c:d} background:green", true),
        ("background:gr\\65 en", true),
        ("b\\61 ckground:green", true),
        ("background:green", true),
        ("background:green;/* a", true),
        ("--x:{a;b};background:green", true),
        ("background:url(a{b) no-repeat;background-color:green", true),
        ("background:url(a{b/*c\\'d) no-repeat green", true),
        ("background:gr/**/een;background:/**/green/**/", true),
        // The block of the attribute ends at this bracket.
        ("background:green;} background:red", true),
        ("background:green;background:red}", false),
        ("background:green;background:red;)", false),
        ("background:green;background:red)", true),
        ("background:green;background:red !", true),
        ("background:green;background:red !important !important", true),
    ] {
        assert_eq!(color(&format!("<html><body><div id=a style=\"{style}\">x</div>"), &[]) == Some(0x008000), expected, "{style}");
    }
}

#[test]
fn tokens_end_where_the_standard_says() {
    for (text, end) in [
        ("url(a;b);", 8), ("url( \"a;b\" );", 12), ("url(a'b;c);", 10), ("url(a b;c);", 10), ("url(a\\);b);", 10), ("url(a(b);c;", 8),
        ("URL(//x/*;*/);", 13), ("u\\72l(a';b);", 11), ("\\75\\72\\6c(a';b);", 15), ("\\000075 \\000072 \\00006c (a';b);", 30),
        ("curl(a';b);c;';", 15), ("#url(a';b);';", 13), ("url /**/(a';b);';", 17),
        ("\"a;\\\";b\";", 8), ("\"a;\n;", 4), ("\"a;\\\r\n;b\";", 9), ("'a;\\\n;b';", 8), ("'\\\\';", 4),
        ("(;[;{;};];);", 11), ("(;];);", 5), ("[;(;];);", 8), ("\\;a;", 3), ("/*;*/;", 5), ("/*;", 3), ("a\\", 2), ("", 0),
    ] {
        assert_eq!(find(text, 0, |byte| byte == b';'), end, "{text:?}");
    }
    let deep = "[({".repeat(700) + ";" + &"})]".repeat(700) + ";";
    assert_eq!(find(&deep, 0, |byte| byte == b';'), deep.len() - 1);
    assert_eq!(block(&deep, 0), (deep.len() - 2, deep.len() - 1));
    assert_eq!(closed(&deep[..2100]), deep.replace(';', ""));
    assert_eq!(block("url(a'b) c", 3), (7, 8));
    assert_eq!(block("url(a\\)", 3), (7, 7));
}

#[test]
fn the_end_of_the_text_closes_what_is_open() {
    for (text, expected) in [
        ("a", "a"), ("url(a", "url(a)"), ("url(a\\", "url(a\\\u{fffd})"), ("url(\"a", "url(\"a\")"), ("\"a\\", "\"a\""), ("'a", "'a'"), ("'a'", "'a'"),
        ("f(1, [2", "f(1, [2])"), ("a\\", "a\\\u{fffd}"), ("a/*b", "a/*b*/"), ("a/*b*/", "a/*b*/"), ("a/*/", "a/*/*/"), ("url(a)", "url(a)"),
    ] {
        assert_eq!(closed(text), expected, "{text}");
        assert!(whole(&closed(text)), "{text}");
        assert_eq!(whole(text), text == expected, "{text}");
    }
    for text in ["a)", "a]", "(]", "([)]", "\"a\n\"", "url(a b)", "url(a'b)", "url(a(b)", "a;b", "a!b", "}"] {
        assert!(!whole(text), "{text}");
    }
    for text in ["", "(a;b)", "[!]", "{a;b}", "\"a;b!\"", "url(a;b!c)", "a\\;b", "url(a\\'b)"] {
        assert!(whole(text), "{text}");
    }
}

#[test]
fn comments_leave_the_words_next_to_them_apart() {
    for (text, expected) in [
        ("a/**/b", "a b"), ("a/*b", "a "), ("url(//x/*.png) /*y*/c", "url(//x/*.png)  c"), ("'/*a*/'/*b*/", "'/*a*/' "),
        ("url(\"a\"/*b*/)", "url(\"a\" )"), ("\"a\n/*b*/\"", "\"a\n \""), ("a\\/*b*/", "a\\/*b*/"), ("/*\u{e9}*/\u{e9}/*'*/", " \u{e9} "),
    ] {
        assert_eq!(without_comments(text), expected, "{text}");
    }
}

#[test]
fn words_are_written_out_only_when_they_stay_the_same_token() {
    for (text, expected) in [
        ("gr\\65 en", "green"), ("\\72 ed", "red"), ("\\72\r\ned", "red"), ("\\000072ed", "red"), ("\\72ed", "\u{72ed}"), ("a\\_b", "a_b"),
        ("--\\66oo", "--\u{66}oo"), ("\\2d-a", "--a"), ("\\31 a", "\\31 a"), ("a\\31 ", "a1"), ("#\\31 a", "#1a"), ("a\\.b", "a\\.b"), ("a\\20 b", "a\\20 b"),
        ("10\\70 x", "10px"), ("-10\\70 x", "-10px"), ("1.5\\65 m", "1.5em"), ("1\\65 3", "1\\65 3"), ("1\\65-3", "1\\65-3"), ("1\\33 px", "1\\33 px"),
        ("'\\72 ed' \\72 ed", "'\\72 ed' red"), ("url(\\72 ed) \\72 ed", "url(\\72 ed) red"), ("\\72 gb(1 2 3)", "rgb(1 2 3)"), ("u\\72l(\\61)", "url(\\61)"),
        ("\\e9 a", "\u{e9}a"), ("\\0 a", "\u{fffd}a"), ("\\d800 a", "\u{fffd}a"), ("\\110000 a", "\u{fffd}a"), ("a\\", "a\u{fffd}"),
    ] {
        assert_eq!(plain(text), expected, "{text:?}");
    }
}

/// Tokens next to each other, with a comment only where it is needed, are the
/// same tokens when the text is read again.
/// https://www.w3.org/TR/css-syntax-3/#serialization
#[test]
fn written_tokens_are_the_same_when_they_are_read_again() {
    let read = |text: &str| {
        let (mut found, mut at) = (Vec::new(), 0);
        while at < text.len() {
            let (kind, end) = piece(text, at);
            if !text[at..].starts_with("/*") { found.push((kind, text[at..end].to_owned())); }
            at = end;
        }
        found
    };
    let tokens = ["i", "e3", "E", "--x", "-i", "\\31 a", "\u{e9}", "f(", "-f(", "url(u)", "url(a\\)b)", "url(", "@i", "@-i", "#i", "#1", "#-", "1", "+1", "-1", "1.5", ".5", "1e3", "-1E-3", "1%", "+.5%", "1px", "1e", "1\\65 3", "1e-", "1--x",
        "-->", "<!--", "'s'", "\"s\"", "-", "+", ".", "#", "@", "/", "*", "%", "<", "!", ",", ":", ";", "=", ")", "(", "[", "]", "{", "}", " ", "\\\n"];
    for left in tokens {
        // The bracket of an address is a part of its token.
        if left == "url(" { continue; }
        assert_eq!(read(left).iter().map(|(_, text)| text.as_str()).collect::<String>(), left);
        for right in tokens {
            let (Some((_, last)), Some((first, _))) = (pieces(left), pieces(right)) else { panic!("{left} {right}") };
            let text = format!("{left}{}{right}", if last.joins(first) { "/**/" } else { "" });
            let expected: Vec<_> = read(left).into_iter().chain(read(right)).collect();
            assert_eq!(read(&text), expected, "{text}");
            // The same with words that are written out.
            let plain_text = plain(&text);
            assert_eq!(read(&plain_text).iter().map(|token| token.0).collect::<Vec<_>>(), expected.iter().map(|token| token.0).collect::<Vec<_>>(), "{text} {plain_text}");
        }
    }
}

#[test]
fn declarations_come_without_the_rules_between_them() {
    let items = |text: &'static str| declaration_items(text).map(trim).filter(|item| !item.is_empty()).collect::<Vec<_>>();
    assert_eq!(items("a:b;c:d"), ["a:b", "c:d"]);
    assert_eq!(items("a:b;;c d;e:f;"), ["a:b", "e:f"]);
    assert_eq!(items("a:hover{b:c} d:e"), ["d:e"]);
    assert_eq!(items("a:{b;c};d:{e}f;g:h"), ["a:{b;c}", "g:h"]);
    assert_eq!(items("--a:hover{b;c} d;e:f"), ["--a:hover{b;c} d", "e:f"]);
    assert_eq!(items("&.x{a:b} @media x{c:d} e:f"), ["e:f"]);
    assert_eq!(items("@x y;a:b"), ["a:b"]);
    assert_eq!(items("a:b}c:d"), ["a:b"]);
    assert_eq!(items("a:url(;}{)b;c:(;});d:e"), ["a:url(;}{)b", "c:(;})", "d:e"]);
    let text = "a:b;x{y}c:d";
    assert_eq!(declaration_items(text).map(|item| offset(text, item)).collect::<Vec<_>>(), [0, 8]);
    for (item, expected) in [("a/*:*/ : b:c", Some(("a", " b:c"))), (" -a:b", Some(("-a", "b"))), ("a\\:b:c", Some(("a\\:b", "c"))), ("*a:b", None), ("1a:b", None), ("a b:c", None), ("-1:b", None)] {
        assert_eq!(declaration_parts(item), expected, "{item}");
    }
}

#[test]
fn priorities_are_words_of_their_own() {
    for (value, expected) in [
        (" red ! important ", ("red", true)), ("red!IMPORTANT", ("red", true)), ("red !\\69mportant", ("red", true)), ("red !\\69 mportant", ("red", true)),
        ("red !importan", ("red !importan", false)), ("red important", ("red important", false)), ("!important", ("", true)), ("'!important'", ("'!important'", false)),
    ] {
        assert_eq!(priority(value), expected, "{value}");
    }
}

#[test]
fn names_have_the_characters_of_the_standard() {
    // The first and the last character of each range.
    let ranges = [('-', '-'), ('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z'), ('\u{b7}', '\u{b7}'), ('\u{c0}', '\u{d6}'), ('\u{d8}', '\u{f6}'), ('\u{f8}', '\u{37d}'), ('\u{37f}', '\u{1fff}'), ('\u{200c}', '\u{200d}'),
        ('\u{203f}', '\u{2040}'), ('\u{2070}', '\u{218f}'), ('\u{2c00}', '\u{2fef}'), ('\u{3001}', '\u{d7ff}'), ('\u{f900}', '\u{fdcf}'), ('\u{fdf0}', '\u{fffd}'), ('\u{10000}', '\u{10ffff}')];
    for code in (0..=0x10ffff).filter_map(char::from_u32) {
        let expected = ranges.iter().any(|&(first, last)| (first..=last).contains(&code));
        if name_character(code) != expected { panic!("U+{:04X}", u32::from(code)); }
    }
    for (first, last) in ranges {
        for character in [first, last] {
            let text = format!("a{character}b\u{a0}c");
            assert_eq!(name_at(&text, 0), Some((text[..text.len() - 3].into(), text.len() - 3)), "{text:?}");
            let start = format!("{character}b)");
            assert_eq!(name_at(&start, 0).is_some(), !character.is_ascii_digit(), "{start:?}");
        }
    }
}

#[test]
fn a_name_begins_as_the_standard_says() {
    for (text, name, end) in [
        ("a", "a", 1), ("_a:", "_a", 2), ("-a", "-a", 2), ("--", "--", 2), ("--1", "--1", 3), ("-_", "-_", 2), ("\\31 a", "1a", 5), ("-\\31", "-1", 4), ("\\-", "-", 2), ("a\\", "a\u{fffd}", 2), ("\\", "\u{fffd}", 1),
        ("a\\\nb", "a", 1), ("\\41 \\42  c", "AB", 8), ("\\0000411", "A1", 8), ("\\000000", "\u{fffd}", 7), ("\\dfff-", "\u{fffd}-", 6), ("\\10ffff", "\u{10ffff}", 7), ("\\110000", "\u{fffd}", 7), ("\\41\r\nb", "Ab", 6), ("\\g", "g", 2), ("\u{e9}\u{d7}", "\u{e9}", 2),
    ] {
        assert_eq!(name_at(text, 0), Some((name.into(), end)), "{text:?}");
    }
    for text in ["", "1a", "-", "-1", " a", ".a", "\\\n", "\\\r\na", "-\\\n", "\u{d7}", "\u{a0}a", "\"a\"", "+a"] { assert_eq!(name_at(text, 0), None, "{text:?}"); }
    // Numbers of colors need no name, those of elements do.
    assert_eq!([piece("#1a", 0), piece("#a", 0), piece("#", 0), piece("# a", 0)], [(Piece::Hash, 3), (Piece::Hash, 2), (Piece::Sign(b'#'), 1), (Piece::Sign(b'#'), 1)]);
    assert_eq!([piece("@a", 0), piece("@-a", 0), piece("@1", 0), piece("@", 0), piece("@\\61", 0)], [(Piece::At, 2), (Piece::At, 3), (Piece::Sign(b'@'), 1), (Piece::Sign(b'@'), 1), (Piece::At, 4)]);
    assert_eq!([piece("-->", 0), piece("--a", 0), piece("<!--", 0), piece("<!-", 0)], [(Piece::Arrow, 3), (Piece::Word, 3), (Piece::Sign(b'<'), 1), (Piece::Sign(b'<'), 1)]);
}

#[test]
fn strings_leave_out_the_line_breaks_that_have_a_backslash() {
    for (text, content, end) in [
        ("'a'b", "a", 3), ("''", "", 2), ("\"a'b\"", "a'b", 5), ("'a\\'b'", "a'b", 6), ("'a\\\nb'", "ab", 6), ("'a\\\r\nb'", "ab", 7), ("'a\\\u{c}b'", "ab", 6), ("'\\61 b'", "ab", 7), ("'\\\\'", "\\", 4), ("'\\0'", "\u{fffd}", 4), ("'/*a*/'", "/*a*/", 7),
    ] {
        assert_eq!(string_at(text, 0), Some((content.into(), end)), "{text:?}");
    }
    for text in ["'", "'a", "'a\n'", "'a\\'", "'a\\\\\\'", "'a\"", "'a\r'"] { assert_eq!(string_at(text, 0), None, "{text:?}"); }
    // The end of the text closes a string, a line break breaks it.
    assert_eq!([string_end(b"'a", 0), string_end(b"'a\nb'", 0), string_end(b"'a\\", 0).clone()], [(Kind::Whole, 2), (Kind::Broken, 2), (Kind::Whole, 3)]);
}

#[test]
fn addresses_without_quotes_have_no_space_quotes_or_controls() {
    for text in ["(a)", "( a )", "(\ta\n)", "()", "( )", "(a\\ b)", "(a\\)b)", "(a\\'b)", "(a;b{c}d!,)", "(\u{e9}\u{a0})", "(a", "(a "] { assert_eq!(address_end(text, 0), (Kind::Whole, text.trim_end_matches(')').len(), text.len()), "{text:?}"); }
    for (text, end) in [("(a b)c)", 5), ("(a'b)c)", 5), ("(a\"b)c)", 5), ("(a(b)c)", 5), ("(a\\\nb)c)", 6), ("(a\u{1}b)", 5), ("(a\u{8}b)", 5), ("(a\u{b}b)", 5), ("(a\u{e}b)", 5), ("(a\u{7f}b)", 5), ("(a b\\)c)", 8), ("(a b(c)", 7)] {
        assert_eq!(address_end(text, 0), (Kind::Broken, end - 1, end), "{text:?}");
    }
    // One with quotes is a function around a string.
    assert_eq!([address("url('a')", 3), address("url( \"a\")", 3), address("url(a)", 3), address("URL( a)", 3), address("xurl(a)", 4), address("\u{d7}url(a)", 5), address("\u{e9}url(a)", 5)], [false, false, true, true, false, true, false]);
}

#[test]
fn ordinary_values_keep_the_word_and_signed_number_of_unicode_range_text_separate() {
    assert_eq!(piece("u+0041", 0), (Piece::Word, 1));
    assert_eq!(piece("u+0041", 1), (Piece::Number, 6));
    assert_eq!(pieces("U+4??"), Some((Piece::Word, Piece::Sign(b'?'))));
}
