use super::*;

/// The boxes that a page gets, as the names of their elements with the text.
fn boxes(sheet: &str, body: &str) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><html lang=en><style>{sheet}</style><body>{body}"));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    output.computed_properties.generated().iter().map(|made| {
        let name = doc.attr(made.element, "id").unwrap_or_else(|| match &doc.nodes[made.element].kind { NodeKind::Element { tag, .. } => tag, _ => "?" });
        format!("{name}{}{}", match made.side { Side::Before => ">", Side::After => "<", _ => "*" }, made.text())
    }).collect::<Vec<_>>().join(" ")
}

fn style(sheet: &str, body: &str) -> Arc<Style> {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><body>{body}"));
    compute_with_environment_and_properties(&doc, &HashMap::new(), None, None).computed_properties.generated()[0].style.clone()
}

#[test]
fn boxes_need_content() {
    let body = "<p id=a>x</p>";
    for (sheet, wanted) in [
        ("p::before{content:'A'}p::after{content:'B'}", "a>A a<B"),
        ("p:before{content:'A'}p:AFTER{content:'B'}", "a>A a<B"),
        ("p::before{color:red}", ""),
        ("p::before{content:none}", ""),
        ("p::before{content:normal}", ""),
        ("p::before{content:'A'}p::before{content:none}", ""),
        ("p::before{content:''}", "a>"),
        ("p::before{content:'A';display:none}", ""),
        ("p{display:none}p::before{content:'A'}", ""),
        ("p{content:'A'}", ""),
        // `content: inherit` takes the value of the element itself.
        ("p{content:'A'}p::before{content:inherit}", "a>A"),
        ("p::before{content:contents}", ""),
        ("p::before{content:contents 'A'}", "a>A"),
        ("p::before{content:'A' 1}", ""),
        ("p::before{content:'A';content:'B' wrong}", "a>A"),
        ("p::before{content:'A' 'b' \"C\"}", "a>AbC"),
        ("p::before{content:'\\41\\a b'}", "a>A\u{a}b"),
        ("p::before{content:'A' / 'word'}", "a>A"),
        (":root{--t:'V'}p::before{content:var(--t) '!'}", "a>V!"),
        ("p::before{--t:'V';content:var(--t)}", "a>V"),
        ("p::before{content:var(--none)}", ""),
        ("p::before{content:var(--none,'W')}", "a>W"),
    ] { assert_eq!(boxes(sheet, body), wanted, "{sheet}"); }
}

/// A marker never gets what is in its item, and a picture that is not there
/// does not bring the type of the list back.
#[test]
fn a_marker_shows_only_its_own_content() {
    for (value, wanted) in [("contents", "a*"), ("contents 'A'", "a*A"), ("url()", "a*"), ("url(a.png)", "a*[a.png]"), ("'A' url() 'B'", "a*AB"), ("none", "a*"), ("normal", "a*\u{2022} ")] {
        assert_eq!(boxes(&format!("li::marker{{content:{value}}}"), "<ul><li id=a>x</ul>"), wanted, "{value}");
    }
}

/// Contents that are skipped inside of contained ones leave the marks around
/// them as they were.
#[test]
fn skipped_contents_keep_the_depth_of_quotations() {
    for hidden in ["visible", "hidden"] {
        assert_eq!(boxes(&format!("#a,#b{{contain:style}}#b{{content-visibility:{hidden}}}q{{quotes:'<' '>' '(' ')'}}"), "<q>1<div id=a><q>2<div id=b></div></q></div><q>3</q></q>"), "q>< q>( q<) q>( q<) q<>", "{hidden}");
    }
}

/// Pictures stand between the texts, in the order of the value.
#[test]
fn pictures_are_parts_of_the_content() {
    let body = "<p id=a>x</p>";
    for (value, wanted) in [
        ("url(a.png)", "a>[a.png]"), ("url('a b.png')", "a>[a b.png]"), ("URL( \"a.png\" )", "a>[a.png]"), ("url(a/b.png)", "a>[a/b.png]"),
        ("'A' url(a.png) 'B' 'C' url(b.png)", "a>A[a.png]BC[b.png]"), ("'A'url(a.png)'B'", "a>A[a.png]B"), ("url(a.png)open-quote", "a>[a.png]\u{201c}"),
        ("url(a.png) / 'word'", "a>[a.png]"), ("url(a.png)/'word'", "a>[a.png]"), ("url(a/b.png)/'word'attr(id)", "a>[a/b.png]"), ("url('a)/(b.png')", "a>[a)/(b.png]"),
        ("url(data:image/gif;base64,AA//==)", "a>[data:image/gif;base64,AA//==]"),
        // There is nothing at an empty address, but the box stays.
        ("url()", "a>"), ("'A' url('')", "a>A"),
        ("url(a b.png)", ""), ("url(a.png) 1", ""), ("url(a.png),url(b.png)", ""), ("url(a.png) /", ""), ("'A' / url(a.png)", ""), ("/ 'A'", ""),
    ] { assert_eq!(boxes(&format!("p::before{{content:{value}}}"), body), wanted, "{value}"); }
    assert_eq!(boxes("p{--i:url(Ab.png)}p::before{content:var(--i) 'x'}", body), "a>[Ab.png]x");
    // An address is relative to the sheet that names it.
    let doc = crate::html::parse("<!doctype html><link id=l rel=stylesheet href=x><style>q::before{content:url(c)}</style><p>x</p><q></q>");
    let link = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("l")).unwrap();
    let output = compute_with_environment_and_properties(&doc, &HashMap::from([(link, "p::before{--a:url(b);content:url(a) var(--a)}p::after{content:var(--a)}p{--a:url(d)}".to_string())]), None, None);
    let owners: Vec<_> = output.computed_properties.generated().iter().flat_map(|made| made.pictures()).map(|(_, image)| (image.url.as_str(), image.stylesheet == Some(link), image.stylesheet.is_some())).collect();
    assert_eq!(owners, [("a", true, true), ("b", true, true), ("d", true, true), ("c", false, true)]);
}

/// Files inside of a sheet can be long.
#[test]
fn long_pictures_inside_of_a_sheet() {
    let data = format!("data:image/gif;base64,{}", "A".repeat(300_000));
    assert_eq!(boxes(&format!("p::before{{content:'x' url({data})}}"), "<p id=a>y</p>").len(), data.len() + 5);
    assert_eq!(boxes(&format!("p::before{{content:url({}) 'x'}}", "a".repeat(3_000)), "<p id=a>y</p>"), "");
}

#[test]
fn rules_for_a_box_follow_the_cascade() {
    let body = "<p id=a class=k>x</p>";
    for (sheet, wanted) in [
        ("p.k::before{content:'A'}p::before{content:'B'}", "a>A"),
        ("p::before{content:'A'!important}p.k::before{content:'B'}", "a>A"),
        ("@layer one{p.k::before{content:'A'}}p::before{content:'B'}", "a>B"),
        ("p::before{content:'A'}p::before{all:unset}", ""),
        ("@layer one{p::before{content:'A'}}p::before{content:'B';content:revert-layer}", "a>A"),
        ("p::before,p::after{content:'A'}", "a>A a<A"),
        ("@media print{p::before{content:'A'}}", ""),
        ("i::before{content:'A'}", ""),
    ] { assert_eq!(boxes(sheet, body), wanted, "{sheet}"); }
}

#[test]
fn attributes_give_their_text() {
    for (value, wanted) in [
        ("attr(title)", "a>T t"), ("attr(TITLE)", "a>T t"), ("'[' attr( data-x ) ']'", "a>[1]"), ("attr(none)", "a>"), ("attr(none, 'else')", "a>else"),
        ("attr(title, 'else')", "a>T t"), ("attr(title raw-string)", "a>T t"), ("attr(|title)", "a>T t"), ("attr(empty,'else')", "a>"),
    ] { assert_eq!(boxes(&format!("p::before{{content:{value}}}"), "<p id=a title='T t' data-x=1 empty>x</p>"), wanted, "{value}"); }
    // Names in documents that are no HTML keep their case.
    let (doc, _) = crate::html::xml::parse_page("<html xmlns='http://www.w3.org/1999/xhtml'><head><style>p::before{content:attr(Aa)}p::after{content:attr(aa)}</style></head><body><p Aa='1'/></body></html>", None, false, &|| Ok(())).unwrap();
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    assert_eq!(output.computed_properties.generated().iter().map(|made| made.text()).collect::<Vec<_>>(), ["1", ""]);
}

#[test]
fn elements_with_other_content_have_no_boxes() {
    let sheet = "*::before{content:'A'}html::before,body::before,head::before{content:none}";
    assert_eq!(boxes(sheet, "<img id=a><br id=b><input id=c><textarea id=d></textarea><video id=e></video><hr id=f><svg id=g><rect id=h /></svg><b id=i></b>"), "i>A");
}

#[test]
fn quotations_have_marks() {
    assert_eq!(boxes("", "<q id=a>x <q id=b>y</q> z</q>"), "a>“ b>‘ b<’ a<”");
    assert_eq!(boxes("", "<q id=a><q id=b><q id=c></q></q></q>"), "a>“ b>‘ c>‘ c<’ b<’ a<”");
    assert_eq!(boxes("q{quotes:'<' '>' '(' ')'}", "<q id=a><q id=b><q id=c></q></q></q><q id=d></q>"), "a>< b>( c>( c<) b<) a<> d>< d<>");
    assert_eq!(boxes("q{quotes:none}", "<q id=a>x</q>"), "a> a<");
    assert_eq!(boxes("q::before{content:none}", "<q id=a>x</q>"), "a<");
    assert_eq!(boxes("q::before{content:'-'}", "<q id=a>x</q>"), "a>- a<");
    assert_eq!(boxes("q::before{content:'-';content:revert}q::after{content:initial}", "<q id=a>x</q>"), "a>“");
    // What does not show does not count.
    assert_eq!(boxes("", "<q id=a><q id=b hidden>y</q><q id=c>z</q></q>"), "a>“ c>‘ c<’ a<”");
}

#[test]
fn the_depth_of_quotations_runs_through_the_page() {
    let paragraphs = "<div><p id=a>x</p><p id=b>y</p><p id=c>z</p></div>";
    assert_eq!(boxes("p::before{content:open-quote}p::after{content:no-close-quote}p:last-child::after{content:close-quote}", paragraphs), "a>“ a< b>“ b< c>“ c<”");
    assert_eq!(boxes("p::before{content:no-open-quote}#c::after{content:close-quote close-quote close-quote close-quote 'x'}", paragraphs), "a> b> c> c<’’”x");
    assert_eq!(boxes("p::before{content:close-quote 'x'}", "<p id=a>x</p>"), "a>x");
}

#[test]
fn marks_follow_the_language_around_the_element() {
    let of = |language: &str| boxes("", &format!("<p lang={language}><q id=a><q id=b></q></q>"));
    for (language, marks) in [("en", "“‘’”"), ("de", "„‚‘“"), ("pl", "„«»”"), ("sv", "”’’”"), ("ru", "«„“»"), ("ja", "「『』」"), ("zh-TW", "「『』」"), ("zh-CN", "“‘’”"), ("es", "«“”»"), ("he", "”’’”"), ("xx", "“‘’”")] {
        let marks: Vec<char> = marks.chars().collect();
        assert_eq!(of(language), format!("a>{} b>{} b<{} a<{}", marks[0], marks[1], marks[2], marks[3]), "{language}");
    }
    assert_eq!(of("fr"), "a>«\u{202f} b>‹\u{202f} b<\u{202f}› a<\u{202f}»");
    // A quotation in another language has the marks of the text around it.
    assert_eq!(boxes("", "<p lang=en><q id=a lang=de>x <q id=b>y</q></q>"), "a>“ b>‚ b<‘ a<”");
    assert_eq!(boxes("#b{quotes:match-parent}", "<p lang=en><q id=a lang=de>x <q id=b>y</q></q>"), "a>“ b>‘ b<’ a<”");
    assert_eq!(boxes("#a{quotes:'1' '2' '3' '4'}#b{quotes:match-parent}", "<q id=a>x <q id=b>y</q></q>"), "a>1 b>3 b<4 a<2");
}

#[test]
fn a_box_has_a_style_of_its_own() {
    let own = style("p{color:red;font-size:20px;margin:7px;text-decoration:underline}p::before{content:'x';font-size:50%;width:2em;height:1em;padding:1em;position:relative;z-index:3;overflow:hidden;transform:translate(1em,2px);background:currentcolor;border:1px solid;order:4;opacity:.5;text-shadow:1em 0 red}", "<p>y</p>");
    assert_eq!((own.color, own.font_size, own.background), (0xff0000, 10., Some(0xff0000)));
    assert_eq!((&own.padding[0], &own.margin[0], &own.height), (&Length::Em(1.), &Length::Px(0.), &Length::Px(10.)));
    assert_eq!((own.position, own.z_index.is_some(), own.order == Style::default().order, own.opacity), (Position::Relative, true, false, 0.5));
    assert!(own.overflow.clips_x() && own.decoration.is_none() && own.shadows.is_some());
    assert!(!own.transform.is_none());
    assert_eq!(own.display, Display::Inline);
    for (rest, display) in [("display:block", Display::Block), ("float:left", Display::Block), ("position:absolute", Display::Block), ("display:table", Display::Table), ("display:inline-block", Display::InlineBlock), ("display:flex", Display::Flex)] {
        assert_eq!(style(&format!("p::after{{content:'';{rest}}}"), "<p>y</p>").display, display, "{rest}");
    }
    assert_eq!(style("p{display:flex}p::after{content:''}", "<p>y</p>").display, Display::Block);
    assert_eq!(style("p{display:flex}p::after{content:'';display:inline-flex}", "<p>y</p>").display, Display::Flex);
    assert!(style("p::after{content:'';direction:rtl}", "<p>y</p>").spacing_rtl);
    assert!(style("p::after{content:'';writing-mode:vertical-rl}", "<p>y</p>").writing.mode.vertical());
    assert_eq!(style("p{--a:3px}p::after{content:'';margin-left:var(--a);margin-inline-end:4px}", "<p>y</p>").margin, [Length::Px(0.), Length::Px(4.), Length::Px(0.), Length::Px(3.)]);
}

/// Large style sheets are searched by an index, which leaves rules for boxes
/// without content out.
#[test]
fn quotations_ask_all_rules_of_a_large_sheet() {
    let many = (0..600).map(|at| format!(".c{at}{{margin-top:{at}px}}")).collect::<String>();
    let of = |rule: &str| style(&format!("{many}{rule}"), "<q class=a>x</q>").color;
    assert_eq!((of(".a::before{color:red}"), of("::before{color:red}"), of(".a::before{color:red;content:'x'}")), (0xff0000, 0xff0000, 0xff0000));
    assert_eq!(boxes(&format!("{many}.a::after{{content:'x'}}.a::before{{color:red}}"), "<p id=a class=a>y</p>"), "a<x");
}

/// Many elements with the same rules share one style for their boxes.
#[test]
fn equal_elements_share_the_styles_of_their_boxes() {
    let doc = crate::html::parse(&format!("<!doctype html><style>li::before{{content:attr(title)}}</style><ul>{}</ul>", "<li title=a>x</li><li title=b>y</li>".repeat(50)));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let made = output.computed_properties.generated();
    assert_eq!(made.len(), 100);
    assert!(made.iter().all(|one| Arc::ptr_eq(&one.style, &made[0].style)));
    assert_eq!((made[0].text().as_str(), made[1].text().as_str()), ("a", "b"));
}

#[test]
fn values_read_back_in_one_form() {
    for (source, wanted) in [("normal", "normal"), ("NONE", "none"), ("'a'  \"b\"", "\"a\" \"b\""), ("attr( x )", "attr(x)"), ("URL( a/B.png )'x'/'y'", "url(\"a/B.png\") \"x\" / \"y\""), ("attr(x raw-string,'y')", "attr(x, \"y\")"), ("open-quote'x'NO-close-quote/'z'", "open-quote \"x\" no-close-quote / \"z\"")] {
        assert_eq!(content_text(read_content(source, None).unwrap().as_deref()), wanted, "{source}");
    }
    for (source, wanted) in [("Auto", "auto"), ("none", "none"), ("match-parent", "match-parent"), ("'a''b'", "\"a\" \"b\"")] { assert_eq!(quotes_text(&read_quotes(source).unwrap()), wanted, "{source}"); }
}

/// The styles of `counter()` are those of lists, without what stands around a
/// number in a marker.
#[test]
fn counters_in_content_have_every_style() {
    let text = |value: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>@counter-style Own{{system:cyclic;symbols:'<' '>';prefix:'(';suffix:')'}}p{{counter-set:n 12}}p::before{{content:'-';content:{value}}}</style><p>a</p>"));
        let page = crate::layout::layout(&doc, 400);
        page.runs.iter().filter(|run| run.text != "a").map(|run| run.text.as_str()).collect::<String>()
    };
    for (value, wanted) in [("counter(n,hebrew)", "\u{5d9}\u{5d1}"), ("counter(n,Own)", ">"), ("counter(n,own)", "12"), ("counter(n,symbols(cyclic 'a' 'b' 'c' 'd' 'e'))", "b"), ("counters(n,'.',lower-armenian)", "\u{56a}\u{562}"),
        ("counter(n,none)", ""), ("counter(n,'x')", "-"), ("counter(n,symbols())", "-"), ("counter(n,a b)", "-")] {
        assert_eq!(text(value), wanted, "{value}");
    }
}
