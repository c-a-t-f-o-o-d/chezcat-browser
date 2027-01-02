use super::*;

/// What stands in the boxes of a page, in the order of the document.
fn shown(sheet: &str, body: &str) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style>{body}"));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    output.computed_properties.generated().iter().map(|made| made.text()).collect::<Vec<_>>().join(" ")
}

/// The numbers of the items of lists.
fn numbers(body: &str) -> Vec<i32> {
    let doc = crate::html::parse(&format!("<!doctype html>{body}"));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    (0..doc.nodes.len()).filter(|&node| output.styles[node].list_item() && output.styles[node].display != Display::None).map(|node| output.computed_properties.ordinal(node)).collect()
}

fn computed(property: &str, text: &str) -> Option<String> {
    let mut own = None;
    literal(&mut own, None, property, text).then(|| super::text(own.as_deref(), property))
}

#[test]
fn values_of_the_properties() {
    for (property, source, wanted) in [
        (RESET, "a", "a 0"), (RESET, "a 3 b", "a 3 b 0"), (RESET, "a b -4 a 2", "a 0 b -4 a 2"), (RESET, "NONE", "none"), (RESET, "initial", "none"),
        (RESET, "reversed(a)", "reversed(a)"), (RESET, "REVERSED( a ) 5 b", "reversed(a) 5 b 0"), (RESET, "reversed(a)5", "reversed(a) 5"), (RESET, "reversed(a)b", "reversed(a) b 0"),
        (INCREMENT, "a", "a 1"), (INCREMENT, "a -1 A +2", "a -1 A 2"), (INCREMENT, "a 007", "a 7"), (INCREMENT, "a calc(1 + 1.6) b", "a 3 b 1"), (INCREMENT, "a-1 -b 2", "a-1 1 -b 2"),
        (SET, "a", "a 0"), (SET, "a 99999999999 b -99999999999", "a 2147483647 b -2147483648"), (SET, "--x 1", "--x 1"), (SET, "\\31 b", "\\31 b 0"), (SET, "a\n\t2", "a 2"),
    ] { assert_eq!(computed(property, source).as_deref(), Some(wanted), "{property}: {source}"); }
    for source in ["", "1", "1 a", "a 1 2", "a 1.5", "a 1.0", "a 1e1", "a 1px", "a 5%", "a 1b", "none a", "a none", "a inherit", "a, b", "'a'", "a 'b'", "a calc(1px)", "f(a)", "a default", "a + 1", "revert-layer a", "reversed()", "reversed(none)", "reversed(a b)", "reversed (a)"] {
        for property in [RESET, INCREMENT, SET] { assert_eq!(computed(property, source), None, "{property}: {source}"); }
    }
    for property in [INCREMENT, SET] { assert_eq!(computed(property, "reversed(a)"), None); }
}

#[test]
fn values_of_the_two_functions() {
    for (value, wanted) in [
        ("counter(a)", "3"), ("COUNTER( a , Upper-Roman )", "III"), ("counter(a, none)", ""), ("counter(a, mine)", "3"), ("counter(a,lower-alpha)'.'counter(b)", "c.0"),
        ("counters(a, '.')", "1.3"), ("counters( a , '<' , lower-roman )", "i<iii"), ("counters(b, '.')", "0"), ("counters(a,'')", "13"), ("counter(A)", "0"), ("counter(a, disc)", "\u{2022}"),
        ("counter(a) / 'word' counter(a)", "3"),
    ] { assert_eq!(shown(&format!("div{{counter-reset:a 1}}p{{counter-reset:a 3}}p::before{{content:{value}}}"), "<div><p>x</p></div>"), wanted, "{value}"); }
    for value in ["counter()", "counter(none)", "counter(a b)", "counter('a')", "counter(a, 'b')", "counter(a, b, c)", "counter(a,)", "counter(a, inherit)", "counters(a)", "counters(a, b)", "counters(a, '.', b, c)", "counters(a '.')", "counter (a)", "counter(1)"] {
        assert!(!generated_content::valid("content", value), "{value}");
    }
    for (value, wanted) in [("counter( a )", "counter(a)"), ("counter(a,DECIMAL)", "counter(a)"), ("counter(a,Mine)", "counter(a, Mine)"), ("counters(a,'.',Lower-Roman)", "counters(a, \".\", lower-roman)"), ("'x'/counter(a)", "\"x\" / counter(a)")] {
        let mut style = Style::default();
        assert!(generated_content::literal(&mut style, None, "content", value, None));
        assert_eq!(generated_content::content_text(style.content.as_deref()), wanted);
    }
}

/// The example in section 4.3 of the standard.
#[test]
fn lists_in_lists_have_counters_in_counters() {
    let sheet = "ol{counter-reset:item}li{display:block;counter-increment:item}li::before{content:counters(item,'.')}";
    let body = "<ol><li></li><li><ol><li></li><li></li><li><ol><li></li></ol></li><li><ol><li></li></ol></li><li></li></ol></li><li></li><li></li></ol><ol><li></li><li></li></ol>";
    assert_eq!(shown(sheet, body), "1 2 2.1 2.2 2.3 2.3.1 2.4 2.4.1 2.5 3 4 1 2");
}

#[test]
fn a_counter_is_seen_in_its_scope() {
    let show = "b::before{content:counters(n,'.')}";
    for (sheet, body, wanted) in [
        // Later siblings and what is in them see it, and nothing else does.
        ("i{counter-reset:n 5}", "<div><i></i><b></b><p><b></b></p></div><b></b>", "5 5 0"),
        // The same name on a sibling takes its place, and in an element it is nested.
        ("i{counter-reset:n 5}u{counter-reset:n 7}", "<i></i><u><b></b><i><b></b></i><b></b></u><b></b>", "7 7.5 7.5 7"),
        // A value that changes in there is the value for what follows.
        ("div{counter-reset:n}p,s{counter-increment:n}", "<div><p><s></s></p><b></b></div>", "2"),
        // Without a counter each parent gets its own.
        ("p{counter-increment:n}", "<div><p></p><p><b></b></p></div><div><p></p><b></b></div>", "2 1"),
        ("p{counter-set:n 4}", "<div><p></p><b></b></div><b></b>", "4 0"),
        // First the new counters, then the steps, then the values.
        ("i{counter-set:n 9;counter-increment:n 2;counter-reset:n 3}u{counter-reset:n 3;counter-increment:n 2 n 4 m}", "<i></i><b></b><u></u><b></b>", "9 9"),
        ("u{counter-increment:n 2 n 4 m;counter-reset:n 3}", "<u></u><b></b>", "9"),
        ("u{counter-reset:n 3 n 8}", "<u><b></b></u>", "8"),
        // What has no box does nothing.
        ("i{display:none;counter-reset:n 5}u{counter-increment:n}", "<i><u></u></i><b></b><u style='visibility:hidden'></u><b></b>", "0 1"),
        // The element itself counts if its contents are skipped, and they do not.
        ("div{counter-reset:n}i{content-visibility:hidden;display:block;counter-increment:n 5}i::before{counter-increment:n;content:''}u{counter-increment:n 2}", "<div><i><u></u><b></b></i><b></b></div>", "5"),
        ("i{display:contents;counter-increment:n 5}", "<i><u style='counter-increment:n 2'></u><b></b></i><b></b>", "2 0"),
    ] { assert_eq!(shown(&format!("{show}{sheet}"), body), wanted, "{sheet} {body}"); }
}

/// The examples of css-contain-2, section 3.3, and what follows from them.
#[test]
fn a_contained_element_is_a_boundary() {
    for (sheet, body, wanted) in [
        // The steps of the element itself count outside, those in it do not.
        ("div{contain:style;counter-increment:n}div::before,div::after{content:counters(n,'.')}div::after{counter-increment:n 2}", "<div></div>", "1 1.2"),
        ("i{contain:style}u{counter-increment:n}b::before{content:counters(n,'.')}", "<div style='counter-reset:n 5'><i><u></u><b></b></i><b></b><u></u><b></b></div>", "5.1 5 6"),
        ("i{contain:style}u{counter-set:n 8}b::before{content:counters(n,'.')}", "<div style='counter-reset:n 5'><i><p><u></u></p><b></b></i><b></b></div>", "5.8 5"),
        // What is shown alone sees the counter outside, and boundaries are in boundaries.
        ("i,s{contain:style}u{counter-increment:n}b::before{content:counters(n,'.')}", "<div style='counter-reset:n 5'><i><b></b><u></u><s><b></b><u></u><u></u><b></b></s><b></b><u></u><b></b></i><b></b></div>", "5 5.1 5.1.2 5.1 5.2 5"),
        // A counter that is made inside is stepped as usual, and seen behind its element.
        ("i{contain:style}p{counter-reset:n 3}u{counter-increment:n}b::before{content:counters(n,'.')}", "<div style='counter-reset:n 5'><i><p><u></u><b></b></p><b></b></i><b></b></div>", "5.4 5.4 5"),
        // Without boxes it is a boundary as well.
        ("i{contain:style;display:contents}u{counter-increment:n}b::before{content:counters(n,'.')}", "<div style='counter-reset:n 5'><i><u></u></i><b></b></div>", "5"),
        // Marks that are opened inside are closed outside.
        ("i{contain:style;quotes:'a' 'b' 'c' 'd'}div{quotes:'a' 'b' 'c' 'd'}i::before,b::before{content:open-quote}", "<div><b></b><i><b></b></i><b></b></div>", "a c c c"),
        ("i{contain:style}i::before{content:close-quote}div::before{content:open-quote}div::after{content:close-quote}div{quotes:'a' 'b'}", "<div><i></i></div>", "a b b"),
    ] { assert_eq!(shown(sheet, body), wanted, "{sheet} {body}"); }
    assert_eq!(numbers("<style>ul{contain:style;list-style:decimal}</style><ol><li><li><ul><li></ul><li></ol>"), [1, 2, 1, 3]);
    assert_eq!(numbers("<style>div{contain:style}p{display:list-item;list-style:decimal}</style><ol><li><div><p></p><p></p></div></li><li></li></ol>"), [1, 1, 2, 2]);
    assert_eq!(numbers("<style>div{contain:style}p{display:list-item;list-style:decimal}</style><ol reversed><li><div><p></p><p></p></div></li><li></li></ol>"), [2, 1, 2, 1]);
}

#[test]
fn boxes_count_too() {
    // What a box makes ends with its element.
    assert_eq!(shown("p::before{counter-increment:n;content:counter(n)}", "<p></p><p></p>"), "1 1");
    assert_eq!(shown("div{counter-reset:n}p::before{counter-increment:n;content:counter(n)}p::after{content:counter(n)}s{counter-increment:n}", "<div><p><s></s></p><p></p></div>"), "1 2 3 3");
    // A name that is only shown begins there, and what follows goes on with it.
    assert_eq!(shown("p::before{content:counter(n)}s{counter-increment:n}p::after{content:counter(n)}", "<p><s></s><s></s></p><p></p>"), "0 2 0 0");
    // A box that is none does nothing.
    assert_eq!(shown("div{counter-reset:n}p::before{counter-increment:n}i::before{counter-increment:n;content:none}u::before{counter-increment:n;content:'';display:none}b::before{content:counter(n)}", "<div><p></p><i></i><u></u><b></b></div>"), "0");
    assert_eq!(shown("div{counter-reset:n}p::before{counter-increment:n;content:''}b::before{content:counter(n)}", "<div><p></p><b></b></div>"), " 1");
}

/// The numbers fall to one, or to what the last value says.
#[test]
fn reversed_counters_find_their_start() {
    for (sheet, body, wanted) in [
        ("div{counter-reset:reversed(n)}b{counter-increment:n -1}", "<div><b></b><b></b><b></b></div>", "3 2 1"),
        ("div{counter-reset:reversed(n)}b{counter-increment:n -2}", "<div><b></b><b></b></div><div><b></b></div>", "4 2 2"),
        ("div{counter-reset:reversed(n) 9}b{counter-increment:n -1}", "<div><b></b><b></b></div>", "8 7"),
        // A value that is set ends the search.
        ("div{counter-reset:reversed(n)}b{counter-increment:n -1}.s{counter-set:n 10}", "<div><b></b><b></b><b class=s></b><b></b></div>", "12 11 10 9"),
        ("div{counter-reset:reversed(n)}b{counter-increment:n -1}.z{counter-increment:n 0}", "<div><b></b><b class=z></b><b></b><b class=z></b></div>", "2 2 1 1"),
        // An inner one is another counter, and what follows it belongs to that.
        ("div{counter-reset:reversed(n)}b{counter-increment:n -1}", "<div><b></b><div><b></b><b></b></div><p><b></b></p></div>", "1 3 2 1"),
        ("div{counter-reset:reversed(n)}b{counter-increment:n -1}", "<div><b></b><p><b></b><u><b></b></u></p><b></b></div>", "4 3 2 1"),
        ("div{counter-reset:reversed(n)}", "<div><b></b></div>", "0"),
    ] { assert_eq!(shown(&format!("b::before{{content:counter(n)}}{sheet}"), body), wanted, "{sheet} {body}"); }
}

#[test]
fn lists_count_their_items() {
    for (body, wanted) in [
        ("<ol><li><li><li></ol>", &[1, 2, 3][..]), ("<ol start=5><li><li value=9><li></ol>", &[5, 9, 10]), ("<ol start=' +7x'><li><li value=x><li value='-2.9'><li></ol>", &[7, 8, -2, -1]),
        ("<ol reversed><li><li><li></ol>", &[3, 2, 1]), ("<ol reversed start=10><li><li></ol>", &[10, 9]), ("<ol reversed><li><li value=7><li></ol>", &[8, 7, 6]), ("<ol reversed start=x><li><li></ol>", &[2, 1]),
        ("<ol reversed><li><li style=display:none><li><ul style=list-style:decimal><li><li></ul></ol>", &[2, 1, 1, 2]), ("<ol start=2147483647><li><li></ol>", &[i32::MAX, i32::MAX]), ("<ol start=-2147483648><li></ol>", &[i32::MIN + 1]),
        ("<ol><li><ol><li><li></ol><li></ol><ol><li></ol>", &[1, 1, 2, 2, 1]), ("<menu><li style=list-style-type:decimal><li style=list-style-type:decimal></menu>", &[1, 2]),
        // Items without a list around them count as well.
        ("<div><p style=display:list-item;list-style:decimal></p><p style=display:list-item;list-style:decimal></p></div>", &[1, 2]),
        // Style sheets have the last word.
        ("<style>li{counter-increment:list-item 2}</style><ol start=3><li><li></ol>", &[4, 6]), ("<style>li{counter-increment:none}</style><ol><li><li></ol>", &[1, 2]),
        ("<style>li{counter-increment:x}</style><ol><li><li></ol>", &[1, 2]), ("<style>ol{counter-reset:list-item 4}li{counter-set:none}</style><ol start=9><li value=2><li></ol>", &[5, 6]),
        ("<style>ol{counter-reset:none}</style><ol><li><li></ol>", &[1, 2]), ("<style>ol{counter-reset:revert}</style><ol start=9><li><li></ol>", &[1, 2]), ("<style>ol{counter-reset:reversed(list-item)}</style><ol><li><li></ol>", &[2, 1]),
    ] { assert_eq!(numbers(body), wanted, "{body}"); }
}

/// Long and deep pages are counted in one way through them.
#[test]
fn many_counters_end_in_time() {
    let body = format!("<div>{}</div>", "<p></p>".repeat(6_000));
    let text = shown("div{counter-reset:reversed(n)}p{counter-increment:n -1}p::before{content:counter(n)}", &body);
    assert!(text.starts_with("6000 5999 ") && text.ends_with(" 2 1"));
    let names: String = (0..300).map(|at| format!("n{at} ")).collect();
    assert_eq!(shown(&format!("p{{counter-reset:{names};counter-increment:{names}}}p::before{{content:counter(n299)}}"), "<p></p><p></p>"), "1 1");
}
