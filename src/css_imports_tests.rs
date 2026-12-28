use super::*;

fn list(source: &str) -> Vec<(String, Option<String>, String)> {
    imports(source).into_iter().map(|import| (import.address, import.layer, import.media)).collect()
}

/// The sheet with the text of each address from a list, as for files in a folder.
fn filled(source: &str, files: &[(&str, &str)]) -> String {
    let found = imports(source);
    inserted(source, &found.iter().collect::<Vec<_>>(), |at, _| Ok((String::new(), files.iter().find(|(name, _)| *name == found[at].address).map(|(_, text)| enclosed(text).into_owned()))), None, &mut Room { left: 1 << 20 }).unwrap()
}

/// The color of the only paragraph.
fn color(source: &str) -> u32 {
    let doc = crate::html::parse(&format!("<html><head><style>{source}</style></head><body><p id=a class=b>x</p></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    compute(&doc, &HashMap::new())[node].color
}

#[test]
fn an_import_has_an_address_a_layer_and_media_queries() {
    for (rule, address, layer, media) in [("@import 'a.css';", "a.css", None, ""), ("@import \"a.css\"", "a.css", None, ""), ("@IMPORT url(a.css);", "a.css", None, ""), ("@import url( 'a b.css' ) ;", "a b.css", None, ""),
        ("@import/**/url(a.css)/**/print;", "a.css", None, "print"), ("@import'a.css'screen and (min-width:1px),print;", "a.css", None, "screen and (min-width:1px),print"), (r"@\69mport 'a\2e css';", "a.css", None, ""),
        ("@import 'a.css' layer;", "a.css", Some(""), ""), ("@import 'a.css' layer(x.y) screen;", "a.css", Some("x.y"), "screen"), ("@import url(a.css)LAYER( x )print;", "a.css", Some("x"), "print"), ("@import '';", "", None, ""),
        ("@import 'a.css' layer();", "a.css", None, "layer()"), ("@import 'a.css' layer(a,b);", "a.css", None, "layer(a,b)"), ("@import 'a.css' layer(inherit) all;", "a.css", None, "layer(inherit) all"),
        ("@import 'a.css' supports(display:block) screen;", "a.css", None, "screen"), ("@import 'a.css' layer(x) supports((display:block));", "a.css", Some("x"), ""),
        ("@import 'a.css' supports(float:middle) screen;", "a.css", None, "not all"), ("@import 'a.css' supports(not (float:middle)) print;", "a.css", None, "print"), ("@import 'a.css' supports(selector(a) and (color:red));", "a.css", None, ""), ("@import 'a.css' supports();", "a.css", None, "not all"), ("@import 'a.css' supports (display:block);", "a.css", None, "supports (display:block)"),
        ("@import 'a.css' screen supports(display:block);", "a.css", None, "screen supports(display:block)"), ("@import src('a.css');", "a.css", None, ""), ("@import 'a.css' screen } p;", "a.css", None, "not all"), ("@import 'a.css' (min-width:1px", "a.css", None, "(min-width:1px)")] {
        assert_eq!(list(rule), [(address.to_owned(), layer.map(str::to_owned), media.to_owned())], "{rule}");
    }
    for rule in ["@import;", "@import a.css;", "@import url(a b.css);", "@import 'a.css", "@import {}", "@import 'a.css' {}", "@import foo('a.css');", "@imports 'a.css';", "@import src(a.css);", "import 'a.css';", "@import 1 'a.css';"] {
        assert_eq!(list(rule).len(), usize::from(rule == "@import 'a.css"), "{rule}");
    }
    for (media, wanted) in [("", true), ("screen", true), ("(min-width:99999px)", true), ("print", false), ("not all", false), ("layer()", false), ("supports(float:middle)", false), ("supports(color:red)", true), ("supports(color:red) print", false)] {
        assert_eq!(imports(&format!("@import 'a' {media};"))[0].wanted(), wanted, "{media}");
    }
}

#[test]
fn imports_stand_before_the_other_rules() {
    for (before, counts) in [("", true), ("@charset 'utf-8';", true), ("@layer x;", true), ("@layer x,y;@layer z;", true), ("/* p{} */ <!-- ", true), ("@unknown x;", true), ("@unknown{a{b:c}}", true), ("}", true), (".1{}", true), ("@import;", true),
        ("p{}", false), ("@media print{}", false), ("@layer x{}", false), ("@namespace url(x);", false), ("@font-face{}", false), ("@import 'x';@layer y;", false), ("@import 'x';@import 'y';p{}", false), ("p{color:red", false)] {
        let source = format!("{before}@import 'last';");
        // The bracket and the wrong selector take the rule behind them with them.
        let counts = counts && before != "}";
        assert_eq!(list(&source).iter().any(|import| import.0 == "last"), counts, "{before}");
    }
    let source = "@import 'a';@import 'b';";
    assert_eq!(list(source).iter().map(|import| &*import.0).collect::<Vec<_>>(), ["a", "b"]);
}

#[test]
fn rules_of_an_import_count_in_its_place() {
    const RED: u32 = 0xff0000;
    const BLUE: u32 = 0x0000ff;
    let files = [("red", "p{color:red}"), ("blue", "p{color:blue}"), ("strong", "p.b{color:blue}"), ("open", "p{color:blue"), ("open media", "@media all{p{color:blue}"), ("brackets", "}p{color:red} p{color:blue}}"), ("words", "p{color:blue} trailing } words"),
        ("string", "p{color:blue}q{content:'a"), ("comment", "p{color:blue}/* a"), ("important", "p{color:blue!important}"), ("empty", "")];
    for (source, expected) in [("@import 'red';p{color:blue}", BLUE), ("@import 'strong';p{color:red}", BLUE), ("@import 'red';@import 'blue';", BLUE), ("@import 'blue';@import 'red';", RED), ("@import 'red';@import 'blue';@import 'red';", RED),
        ("@import 'blue' print;p{}", 0), ("@import 'blue' screen;", BLUE), ("@import 'blue' (min-width:99999px);", 0), ("@import 'blue' print,screen;", BLUE), ("@import 'blue' junk junk;", 0), ("@import 'blue' supports(color:red);", BLUE), ("@import 'blue' supports(float:middle);", 0), ("@import 'blue' supports(color:red) print;", 0), ("@import 'red' layer(a) supports(float:middle);@import 'blue' layer(b);", BLUE),
        ("@import 'strong' layer;p{color:red}", RED), ("@import 'red' layer(a);@import 'blue' layer(b);", BLUE), ("@layer b,a;@import 'red' layer(a);@import 'blue' layer(b);", RED), ("@import 'important' layer(a);p{color:red!important}", BLUE),
        ("@import 'missing' layer(b);@import 'blue' layer(a);@layer b{p{color:red}}", BLUE), ("@import 'missing' layer(b) print;@import 'blue' layer(a);@layer b{p{color:red}}", RED), ("@import 'missing';p{color:blue}", BLUE),
        ("@import 'open';@import 'red' print;p.c{color:red}", BLUE), ("@import 'open media' screen;p.c{color:red}", BLUE), ("@import 'brackets' screen;.c{color:red}", BLUE), ("@import 'words' layer;@layer x{.c{color:red}}", BLUE),
        ("@import 'string' screen;.c{color:red}", BLUE), ("@import 'comment' screen;.c{color:red}", BLUE), ("@import 'empty';p{color:red}", RED), ("p{color:red}@import 'blue';", RED)] {
        // A paragraph without a rule is black.
        let expected = if expected == 0 { color("") } else { expected };
        assert_eq!(color(&filled(source, &files)), expected, "{source}: {}", filled(source, &files));
    }
}

#[test]
fn a_sheet_in_a_block_means_the_same_as_alone() {
    for source in ["p{color:blue}", "p{color:red}}p{color:green}q{} p{color:blue}", "}p{color:red}", "@media all}{p{color:red}}p{color:blue}", "@layer a}; p{color:blue}", "p{color:blue;x:(}", "p{color:blue}@import 'x", "(}) p{color:red} p{color:blue}",
        "<!-- p{color:blue} -->", "<!--/*-->*/p{color:blue}/*<!--", "p{color:red}--><!-- p{color:blue}", "p{color:blue}\\", "@font-face{a:b", "p{color:url(a", ";p{color:red}p{color:blue}", "--a:{p{color:red}}p{color:blue}", "p{}}"] {
        for block in ["@media all{", "@layer{"] {
            assert_eq!(color(&format!("{block}{}}}.c{{color:red}}", enclosed(source))), color(source), "{source}: {}", enclosed(source));
        }
    }
}

#[test]
fn addresses_follow_the_sheet_that_has_them() {
    let resolve = |address: &str| (!address.starts_with("https:")).then(|| format!("https://a.test/css/{address}"));
    let text = |source: &str| inserted(source, &[], |_, _| Ok((String::new(), None)), Some(&resolve), &mut Room { left: 1000 }).unwrap();
    for (source, expected) in [("a{b:url(x.png)}", "a{b:url(\"https://a.test/css/x.png\")}"), ("a{b:URL( 'x y' ) c}", "a{b:url(\"https://a.test/css/x y\") c}"), (r#"a{b:url(x\"y)}"#, r#"a{b:url("https://a.test/css/x\"y")}"#),
        ("url(a),url(b)", "url(\"https://a.test/css/a\"),url(\"https://a.test/css/b\")"), ("@font-face{src:url(f.woff2) format('woff2')}", "@font-face{src:url(\"https://a.test/css/f.woff2\") format('woff2')}")] {
        assert_eq!(text(source), expected, "{source}");
    }
    for source in ["a{b:url(#p)}", "a{b:url()}", "a{b:url(data:,x)}", "a{b:url(https://b.test/x)}", "a{b:'url(x)'}", "/*url(x)*/", "a{b:curl(x)}", "a{b:url(x y)}", "a{b:url"] { assert_eq!(text(source), source); }
    assert!(inserted("0123456789", &[], |_, _| Ok((String::new(), None)), None, &mut Room { left: 9 }).is_err());
}

/// The sheet of `main.css` with its imports from a list of files, and the
/// addresses that were asked for.
fn loaded(files: &[(&str, &str)], limit: usize) -> (Result<Option<String>, String>, Vec<String>, Vec<String>) {
    let location = |path: &str| navigation::resolve(path, &navigation::address("https://a.test/", &Location::home()).unwrap()).unwrap();
    let file = |path: &str| files.iter().find(|(name, _)| *name == path).map(|(_, text)| Sheet { source: (*text).into(), base: location(path), encoding: Encoding::UTF8 });
    let (mut asked, mut events) = (Vec::new(), Vec::new());
    let result = whole(file("/main.css").unwrap(), limit, &mut |wanted, _| Ok(wanted.iter().map(|wanted| {
        let path = wanted.target.url.as_ref().unwrap().path.clone();
        asked.push(path.clone());
        file(&path).ok_or("HTTP 404".into())
    }).collect()), &mut events);
    (result, asked, events)
}

#[test]
fn a_graph_of_imports_ends_and_asks_once() {
    let text = |files: &[(&str, &str)]| loaded(files, 1 << 20).0.unwrap();
    assert_eq!(text(&[("/main.css", "p{color:red}")]), None);
    assert_eq!(text(&[("/main.css", "@media print{p{color:red}}")]), None);
    // Back to itself, back to the one before, and a good one behind each.
    let (result, asked, events) = loaded(&[("/main.css", "@import '/main.css';@import '/x/a.css';p{}"), ("/x/a.css", "@import 'b.css#x';@import '../c.css';a{}"), ("/x/b.css", "@import 'a.css';@import '/main.css';@import '/c.css' layer;b{}"), ("/c.css", "c{}")], 1 << 20);
    assert_eq!(result.unwrap().unwrap(), "@layer {c{}}b{}c{}a{}p{}");
    assert_eq!(asked, ["/x/a.css", "/x/b.css", "/c.css"]);
    assert!(events.is_empty(), "{events:?}");
    // The same file in two layers is two sheets.
    assert_eq!(text(&[("/main.css", "@import 'a.css' layer(x);@import 'a.css' layer(y) screen;"), ("/a.css", "a{b:url(c)}")]).unwrap(),
        "@layer x{a{b:url(\"https://a.test/c\")}}@media screen{@layer y{a{b:url(\"https://a.test/c\")}}}");
    // Nothing is asked for a medium that never comes, and for no address.
    let (result, asked, events) = loaded(&[("/main.css", "@import 'a.css' print;@import '';@import 'gone.css?secret=1';p{}"), ("/a.css", "a{}")], 1 << 20);
    assert_eq!(result.unwrap().unwrap(), "p{}");
    assert_eq!(asked, ["/gone.css"]);
    assert!(events.len() == 1 && events[0].contains("HTTP 404") && !events[0].contains("secret"), "{events:?}");
}

/// Each sheet gives its elements another width, with the same prefix for
/// another namespace.
#[test]
fn a_sheet_keeps_its_namespaces_to_itself() {
    let rules = "a|p{width:1px}b|p{width:2px}[c|t]{width:3px}p{height:4px}@supports selector(b|p){i{width:5px}}@supports not selector(b|p){i{width:6px}}";
    let main = format!("@layer x;@import 'one.css';@import 'gone.css' layer(x);@import 'two.css' layer(x) all;@namespace a 'urn:main';@namespace c 'urn:main';{rules}");
    let one = format!("@import 'two.css';@namespace 'urn:one';@namespace a 'urn:one';@namespace b url(one);{rules}");
    let two = "a|p{width:7px}p{height:8px}".to_string();
    let text = loaded(&[("/main.css", &main), ("/one.css", &one), ("/two.css", &two)], 1 << 20).0.unwrap().unwrap();
    let mut rules = Vec::new();
    parse_sheet(&text, &mut rules);
    let read: Vec<_> = rules.iter().map(|rule| {
        let part = &rule.selectors[0].parts[0];
        format!("{}{}{} {}", part.namespace.as_deref().unwrap_or("*"), if part.tag.is_some() { "|" } else { "" }, part.tag.as_deref().unwrap_or(""), rule.declarations[0].value)
    }).collect();
    // The address of a namespace is a name. It does not follow the sheet.
    assert_eq!(read, ["*|p 8px", "urn:one|p 1px", "one|p 2px", "urn:one|p 4px", "urn:one|i 5px", "*|p 8px", "urn:main|p 1px", "* 3px", "*|p 4px", "*|i 6px"], "{text}");
    // Sheets without namespaces need no mark.
    assert_eq!(loaded(&[("/main.css", "@import 'a.css';p{}"), ("/a.css", "a{}")], 1 << 20).0.unwrap().unwrap(), "a{}p{}");
}

#[test]
fn imports_have_a_depth_and_a_size() {
    let chain = |length: usize| -> Vec<(String, String)> {
        (0..=length).map(|at| (if at == 0 { "/main.css".into() } else { format!("/{at}.css") }, format!("@import '/{}.css';p{{width:{at}px}}", at + 1))).collect()
    };
    let run = |files: &[(String, String)], limit: usize| loaded(&files.iter().map(|(name, text)| (&**name, &**text)).collect::<Vec<_>>(), limit);
    let (result, asked, events) = run(&chain(MAX_DEPTH), 1 << 20);
    assert_eq!(asked.len(), MAX_DEPTH);
    let text = result.unwrap().unwrap();
    assert!(text.starts_with(&format!("p{{width:{MAX_DEPTH}px}}")) && text.ends_with("p{width:0px}"), "{text}");
    assert!(events.iter().any(|event| event.contains("64 sheets")), "{events:?}");
    // Each one imports the next one twice, which doubles the text each time.
    let double: Vec<_> = (0..40).map(|at| (if at == 0 { "/main.css".into() } else { format!("/{at}.css") }, format!("@import '/{0}.css';@import '/{0}.css';", at + 1))).collect();
    assert!(run(&double, 1 << 16).0.unwrap_err().contains("byte allowance"));
    let files = [("/main.css", "@import 'a.css';p{}"), ("/a.css", "a{width:1px}")];
    let needed = (1..200).find(|&limit| loaded(&files, limit).0.is_ok()).unwrap();
    assert_eq!(loaded(&files, needed).0.unwrap().unwrap(), "a{width:1px}p{}");
    assert_eq!(needed, files.iter().map(|(_, text)| text.len()).sum::<usize>());
}

#[test]
fn a_sheet_tells_whether_it_imports() {
    for sheet in ["@import 'a';", "@layer a;@import url(a)", "@IMPORT 'a' print;", "@\\69mport 'a';"] { assert!(any(sheet), "{sheet}"); }
    for sheet in ["", "a{color:red}", "a{}@import 'a';", "@media print{@import 'a';}", "/*@import 'a';*/", "@import a;", "@layer a{}@import 'a';"] { assert!(!any(sheet), "{sheet}"); }
}
