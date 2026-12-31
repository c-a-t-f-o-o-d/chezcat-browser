use super::*;

fn ids(doc: &Document, selector: &str) -> String {
    let nodes: Vec<usize> = (0..doc.nodes.len()).filter(|&node| matches!(doc.nodes[node].kind, NodeKind::Element { .. })).collect();
    let mut budget = usize::MAX;
    query_all(doc, selector, &nodes, None, &mut budget).unwrap().iter().filter_map(|&node| doc.attr(node, "id")).collect::<Vec<_>>().join(" ")
}

fn page(markup: &str) -> Document { crate::html::parse(&format!("<!doctype html><html><head></head><body>{markup}</body></html>")) }

#[test]
fn a_link_is_an_element_with_an_address_and_never_a_visited_one() {
    let doc = page("<a id=a href=''>x</a><a id=b>x</a><a id=c name=c>x</a><map><area id=d href=x><area id=e></map><link id=f href=x>\
        <button id=g href=x></button><svg><a id=h href=x></a><a id=i xlink:href=x></a><a id=j></a><g id=k href=x></g></svg><math><a id=l href=x></a></math>");
    for selector in [":link", ":any-link", ":LINK", ":is(:link,:visited)", ":link:not(:visited)"] {
        assert_eq!(ids(&doc, selector), "a d h i", "{selector}");
    }
    for selector in [":visited", ":link:visited", "a:not(:link):visited", ":has(:visited)"] { assert_eq!(ids(&doc, selector), "", "{selector}"); }
    assert_eq!(ids(&doc, "a:not(:any-link)"), "b c j l");
}

#[test]
fn a_range_finds_languages_by_their_parts() {
    // The table of RFC 4647, 3.3.2, and the examples of Selectors 4.
    for tag in ["de-DE", "de-de", "de-Latn-DE", "de-Latf-DE", "de-DE-x-goethe", "de-Latn-DE-1996", "de-Deva-DE"] {
        for range in ["de-DE", "de-*-DE", "*-DE", "de", "*", "DE-de"] { assert!(facts::in_range(range, tag), "{range} {tag}"); }
    }
    for tag in ["de", "de-x-DE", "de-Deva"] {
        for range in ["de-DE", "de-*-DE"] { assert!(!facts::in_range(range, tag), "{range} {tag}"); }
    }
    for (range, tag, found) in [
        ("", "", true), ("*", "", false), ("de", "", false), ("", "de", false), ("*", "und", true), ("und", "und", true),
        ("fr", "french", false), ("fr", "fr", true), ("*-CH", "rm-CH", true), ("*-CH", "ch", false), ("de-*", "de", true), ("de-", "de", false),
    ] { assert_eq!(facts::in_range(range, tag), found, "{range:?} {tag:?}"); }
}

#[test]
fn a_language_comes_from_the_nearest_element_that_has_one() {
    let markup = "<div id=a lang=de-AT><p id=b>x</p><p id=c lang=''><b id=d>x</b></p><p id=e LANG=FR-ch><b id=f>x</b></p>\
        <svg id=g xml:lang=ja><text id=h>x</text></svg><svg id=i lang=it xml:lang=ja></svg></div><p id=k>x</p>";
    let doc = page(markup);
    for (selector, found) in [
        (":lang(de)", "a b"), (":lang('de')", "a b"), (":lang( de , fr )", "a b e f"), (":lang(FR)", "e f"), (":lang(\"*-CH\",\\*-at)", "a b e f"),
        (":lang(\\*)", "a b e f g h i"), (":lang('')", "c d k"), ("[lang|=de]", "a"), (":lang(ja)", "g h i"), ("b:not(:lang(fr))", "d"), (":lang(it)", ""),
        ("[lang]:lang(de)", "a"), (":lang(d\\65)", "a b"), (":lang(/**/de/**/)", "a b"),
    ] { assert_eq!(ids(&doc, selector), found, "{selector}"); }
    // The language of the whole document.
    for (meta, found) in [
        ("<meta http-equiv=Content-Language content=' en-GB x'>", "k"), ("<meta http-equiv=content-language content='en,de'>", ""),
        ("<meta http-equiv=content-language content=''>", ""), ("<meta http-equiv=content-language content=en><meta http-equiv=content-language content=pl>", ""),
        ("<template><meta http-equiv=content-language content=en></template>", ""), ("<meta name=content-language content=en>", ""),
    ] {
        let doc = crate::html::parse(&format!("<!doctype html><html><head>{meta}</head><body>{markup}</body></html>"));
        assert_eq!(ids(&doc, ":lang(en)"), found, "{meta}");
        assert_eq!(ids(&doc, "[id]:lang('')"), if meta.contains("template") || found.is_empty() && !meta.contains("pl") { "c d k" } else { "c d" }, "{meta}");
    }
}

#[test]
fn the_content_of_a_template_inherits_nothing_from_its_place() {
    let doc = page("<div lang=de dir=rtl contenteditable><template><b id=a>x</b><i id=b lang=fr dir=rtl contenteditable>x</i></template></div>");
    for (selector, found) in [("[id]:lang('')", "a"), ("[id]:lang(fr)", "b"), ("[id]:dir(ltr)", "a"), ("[id]:read-only", "a")] { assert_eq!(ids(&doc, selector), found, "{selector}"); }
}

#[test]
fn a_language_in_xml_can_have_the_name_of_xml() {
    let doc = crate::html::xml::parse_page("<r id='a' xml:lang='nl'><b id='b'/><h:p xmlns:h='http://www.w3.org/1999/xhtml' id='c' lang='de'/>\
        <h:p xmlns:h='http://www.w3.org/1999/xhtml' id='d' lang='de' xml:lang='sv'/><b id='e' lang='de'/><b id='f' xml:lang=''/></r>", None, false, &|| Ok(())).unwrap().0;
    for (selector, found) in [(":lang(nl)", "a b e"), (":lang(de)", "c"), (":lang(sv)", "d"), (":lang('')", "f")] { assert_eq!(ids(&doc, selector), found, "{selector}"); }
}

#[test]
fn a_direction_comes_from_the_markup_and_not_from_the_style() {
    let doc = page("<div id=a dir=RTL><p id=b>x</p><p id=c dir=ltr style='direction:rtl'><b id=d>x</b></p><p id=e dir=x>x</p><bdi id=f>x</bdi><bdi id=g>\u{5d0}</bdi>\
        <input id=h type=tel><input id=i><svg id=j><text id=k>x</text></svg></div><p id=l dir=auto>1 \u{5d0} <b id=m>x</b></p><p id=n dir=auto>1</p>\
        <input id=o dir=auto value='\u{5d0}'><p id=p style='direction:rtl'>x</p>");
    assert_eq!(ids(&doc, "[id]:dir(rtl)"), "a b e g i j k l m o");
    assert_eq!(ids(&doc, "[id]:dir( LTR )"), "c d f h n p");
    assert_eq!(ids(&doc, ":dir(auto)"), "");
    assert_eq!(ids(&doc, "[id]:not(:dir(auto)):not(:dir(rtl))"), "c d f h n p");
}

#[test]
fn a_control_tells_what_it_is_and_allows() {
    let doc = page("<input id=a><input id=b type=hidden required><input id=c type=checkbox required><input id=d readonly><textarea id=e required></textarea>\
        <textarea id=f readonly></textarea><select id=g required></select><fieldset id=h disabled><legend><input id=i></legend><input id=j><button id=k></button></fieldset>\
        <button id=l required readonly></button><input id=m type=RANGE required><p id=n contenteditable>x<b id=o>x</b><i id=p contenteditable=false>x</i><u id=q contenteditable=x>x</u></p>\
        <p id=r contenteditable=no>x</p><a id=s href=x>x</a><input id=t type=wrong required><svg id=u contenteditable></svg><input id=v disabled><optgroup id=w></optgroup><p id=x required>x</p>");
    for (selector, found) in [
        ("[id]:enabled", "a b c d e f g i l m t w"), ("[id]:disabled", "h j k v"), (":required", "c e g t"), (":optional", "a d f i j v"),
        (":read-write", "a e i n o q t"), ("[id]:read-only", "b c d f g h j k l m p r s v w x"),
    ] { assert_eq!(ids(&doc, selector), found, "{selector}"); }
    let doc = page("<form id=f><button id=a type=button></button><input id=b type=checkbox checked><input id=c type=radio><button id=d disabled></button><button id=e type=submit></button></form>\
        <button id=g form=h></button><form id=h><input id=i type=submit><input id=j type=text checked></form><button id=k></button><button id=l form=no></button>\
        <form><button id=m form=none></button><input id=n type=image></form><select><option id=o selected><option id=p></select><details id=q open></details><details id=r></details><dialog id=s open></dialog><p id=t open>x</p>\
        <form><button id=u form=q></button></form><form id=h><button id=v form=h></button><button id=w></button></form>\
        <form><template><button id=x></button><i id=z></i></template><button id=y form=z></button><button id=aa></button></form><b id=z></b>");
    assert_eq!(ids(&doc, ":default"), "b d g n o w aa");
    assert_eq!(ids(&doc, ":open"), "q s");
    assert_eq!(ids(&doc, "form:has(:default)"), "f h");
}

#[test]
fn mistakes_in_these_functions_drop_the_rule() {
    for selector in [":lang()", ":lang", ":lang(,de)", ":lang(de,)", ":lang(de fr)", ":lang(1)", ":lang(*)", ":lang(de-*)", ":lang(-)", ":lang(de", ":dir()", ":dir", ":dir('rtl')",
        ":dir(ltr,rtl)", ":dir(ltr rtl)", ":link()", ":enabled(x)", ":open(", "::link", "::lang(de)", ":lang (de)"] {
        assert!(parse_selector(selector).is_none(), "{selector}");
    }
    for selector in [":link", ":lang(de,'fr')", ":dir(rtl)", ":dir(x)", ":read-only", ":default", "a:hover:link", ":lang('')"] {
        assert_eq!(parse_selector(selector).unwrap().specificity.1, 1 + u16::from(selector.contains("hover")), "{selector}");
        assert_eq!(parse_selector(&format!(":where({selector})")).unwrap().specificity, (0, 0, 0));
    }
}

#[test]
fn many_links_buttons_and_automatic_directions_take_one_walk_each() {
    let mut markup = String::from("<div dir=auto>");
    for at in 0..4000 { markup.push_str(&format!("<p id=p{at}><form><button id=b{at}></button></form></p>")); }
    let doc = page(&(markup + "</div>"));
    let nodes: Vec<usize> = (0..doc.nodes.len()).collect();
    for (selector, found) in [("button:default", 4000), ("button:dir(ltr)", 4000), ("button:lang('')", 4000)] {
        let start = usize::MAX / 2;
        let mut budget = start;
        assert_eq!(query_all(&doc, selector, &nodes, None, &mut budget).unwrap().len(), found, "{selector}");
        assert!(start - budget < 40 * doc.nodes.len(), "{selector} {}", (start - budget) / doc.nodes.len());
    }
    // Without the work a query says so and finds nothing else.
    for selector in [":default", ":dir(ltr)", ":lang(de)", ":read-only", ":not(:lang(de))", ":not(:default)"] {
        assert!(query_all(&doc, selector, &nodes, None, &mut 3000).is_err(), "{selector}");
    }
}

#[test]
fn text_without_a_language_has_that_of_the_document() {
    let of = |head: &str, body: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><html><head>{head}</head><body>{body}</body></html>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
        compute(&doc, &HashMap::new())[node].language
    };
    let meta = "<meta http-equiv=content-language content=ja>";
    assert_eq!(of("", "<p id=t>x</p>"), None);
    assert_eq!(of(meta, "<p id=t>x</p>"), Some(*b"JAN "));
    assert_eq!(of(meta, "<p id=t lang=ko>x</p>"), Some(*b"KOR "));
    assert_eq!(of(meta, "<div lang=''><p id=t>x</p></div>"), None);
}

#[test]
fn a_press_activates_an_element_with_all_that_hold_it_and_the_control_of_its_label() {
    use crate::html::user_action::By;
    let doc = page("<div id=a><button id=b><i id=c>x</i></button><b id=d>x</b></div><label id=e for=g><b id=f>x</b></label><p id=h><input id=g></p>\
        <label id=i><b id=j>x</b><input id=k type=hidden><select id=l></select><input id=m></label><label id=n for=a><b id=o>x</b></label><a id=p href=x>x</a>");
    let id = |name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    assert_eq!(ids(&doc, ":active"), "");
    for (pressed, found) in [("c", "a b c"), ("b", "a b"), ("d", "a d"), ("f", "e f g"), ("j", "i j l"), ("m", "i l m"), ("o", "n o"), ("p", "p"), ("g", "h g")] {
        doc.press(Some(id(pressed)), By::Pointer);
        assert_eq!(ids(&doc, "[id]:ACTIVE"), found, "{pressed}");
        assert_eq!(ids(&doc, "[id]:not(:active)").split(' ').count() + found.split(' ').count(), 16, "{pressed}");
    }
    doc.press(Some(id("c")), By::Pointer);
    assert_eq!(ids(&doc, "button:active > i, div:has(:active), html:active #d"), "a c d");
    doc.press(None, By::Pointer);
    assert_eq!(ids(&doc, ":active"), "");
}

#[test]
fn the_pointer_hovers_an_element_with_all_that_hold_it_and_the_control_of_its_label() {
    // The example of the standard, and labels around their control.
    let doc = page("<p id=p><label id=l for=c><input id=a></label><span id=b><input id=c></span></p>\
        <label id=i><b id=j>x</b><input id=k type=hidden><select id=m></select><input id=n></label><label id=o for=p><b id=q>x</b></label>");
    let id = |name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    for (over, found) in [("a", "p l a c"), ("c", "p b c"), ("j", "i j m"), ("n", "i m n"), ("q", "o q"), ("b", "p b")] {
        doc.native_hover.set(Some(id(over)));
        assert_eq!(ids(&doc, "[id]:HOVER"), found, "{over}");
        assert_eq!(ids(&doc, "[id]:not(:hover)").split(' ').count() + found.split(' ').count(), 12, "{over}");
    }
    doc.native_hover.set(None);
    assert_eq!(ids(&doc, ":hover"), "");
}

#[test]
fn a_label_hovers_and_presses_every_element_that_it_can_name() {
    let doc = page("<label id=a for=m><b id=over>x</b></label><meter id=m></meter><label id=b><i id=in>x</i><progress id=p></progress><input id=n></label>\
        <label id=c for=o><u id=out>x</u></label><output id=o></output><label id=d for=s><s id=list>x</s></label><select id=s multiple></select>");
    let id = |name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    for (over, found) in [("over", "a over m"), ("in", "b in p"), ("out", "c out o"), ("list", "d list s")] {
        doc.native_hover.set(Some(id(over)));
        assert_eq!(ids(&doc, "[id]:hover"), found, "{over}");
        doc.press(Some(id(over)), crate::html::user_action::By::Pointer);
        assert_eq!(ids(&doc, "[id]:active"), found, "{over}");
        doc.press(None, crate::html::user_action::By::Pointer);
    }
    // A click has no control to work on, also when one comes later.
    let targets = crate::forms::label_targets(&doc);
    assert!(["a", "b", "c"].iter().all(|label| !targets.contains_key(&id(label))));
    let named = crate::forms::labeled_elements(&doc);
    for (label, element) in [("a", "m"), ("b", "p"), ("c", "o"), ("d", "s")] { assert_eq!(named.get(&id(label)), Some(&id(element)), "{label}"); }
}

#[test]
fn many_controls_find_the_hovered_label_in_one_walk() {
    let mut doc = page(&format!("<style>input:hover{{color:red}}input:active{{width:9px}}</style><label for=last><b id=over>x</b></label>{}<input id=last>", "<input>".repeat(4_000)));
    let id = |doc: &Document, name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    let (over, last) = (id(&doc, "over"), id(&doc, "last"));
    doc.native_hover.set(Some(over));
    let styles = compute(&doc, &HashMap::new());
    assert_eq!((styles[last].color, styles[last - 1].color), (0xff0000, styles[0].color));
    assert_ne!(styles[last].width, Length::Px(9.));
    // A press is kept apart from the pointer.
    doc.native_hover.set(None);
    doc.press(Some(over), crate::html::user_action::By::Pointer);
    let styles = compute(&doc, &HashMap::new());
    assert_eq!((styles[last].width.clone(), styles[last].color), (Length::Px(9.), styles[0].color));
    doc.mode = crate::html::DocumentMode::Quirks;
    assert_eq!(compute(&doc, &HashMap::new())[last].width, Length::Px(9.));
}

#[test]
fn a_bare_hover_or_press_matches_links_alone_in_quirks_mode() {
    let markup = "<html id=h><body id=y><div id=d class=k><a id=a href=x><b id=b>x</b></a><a id=n>x</a></div></body></html>";
    let quirks = crate::html::parse(markup);
    let strict = crate::html::parse(&format!("<!doctype html>{markup}"));
    let limited = crate::html::parse(&format!("<!doctype html public '-//W3C//DTD XHTML 1.0 Transitional//EN'>{markup}"));
    for (doc, old) in [(&quirks, true), (&strict, false), (&limited, false)] {
        assert_eq!(selector_names::quirks(doc), old);
        let id = |name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
        doc.native_hover.set(Some(id("b")));
        doc.press(Some(id("b")), crate::html::user_action::By::Pointer);
        let all = "h y d a b";
        for name in [":hover", ":active", ":hover:active", ":active:hover:hover"] {
            // Alone it is meant for links.
            assert_eq!(ids(doc, name), if old { "a" } else { all }, "{name}");
            assert_eq!(ids(doc, &format!("div {name}")), if old { "a" } else { "a b" }, "{name}");
            assert_eq!(ids(doc, &format!("{name} > b")), "b", "{name}");
            assert_eq!(ids(doc, &format!("{name} > a")), if old { "" } else { "a n" }, "{name}");
            // Everything else in the compound ends that, and so does a function.
            for whole in ["*NAME", "[id]NAME", ":is(NAME)", ":where(NAME)", ":not(:not(NAME))", "NAME:not(p)", "NAME:nth-child(n)", "NAME:lang(\"\")"] {
                assert_eq!(ids(doc, &whole.replace("NAME", name)), all, "{whole} {name}");
            }
            for (whole, found) in [("divNAME", "d"), (".kNAME", "d"), ("#dNAME", "d"), (":rootNAME", "h"), ("NAME:any-link", "a"), (":has(> NAME)", "h y d a"), ("bNAME", "b")] {
                assert_eq!(ids(doc, &whole.replace("NAME", name)), found, "{whole} {name}");
            }
        }
        doc.native_hover.set(Some(id("n")));
        assert_eq!(ids(doc, ":hover"), if old { "" } else { "h y d n" });
    }
}

#[test]
fn a_bare_hover_with_a_pseudo_element_matches_everything_in_quirks_mode() {
    for (selector, bare) in [(":hover", true), (":active", true), (":hover::before", false), (":hover:after", false), (":hover .a::before", true), (":focus-visible", false), (":active:focus", false)] {
        assert_eq!(parse_selector(selector).unwrap().parts[0].bare_action, bare, "{selector}");
    }
}

#[test]
fn a_shown_focus_belongs_to_the_focused_element_alone() {
    let doc = page("<div id=a><button id=b>x</button></div><input id=c>");
    let id = |name: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    doc.user_action.show_focus(true);
    assert_eq!(ids(&doc, ":focus-visible"), "");
    doc.native_focus.set(Some(id("b")));
    for (selector, found) in [(":focus-visible", "b"), (":FOCUS-visible", "b"), (":focus:not(:focus-visible)", ""), ("div:has(:focus-visible)", "a")] {
        assert_eq!(ids(&doc, selector), found, "{selector}");
    }
    doc.user_action.show_focus(false);
    for (selector, found) in [(":focus-visible", ""), (":focus:not(:focus-visible)", "b"), (":is(:focus-visible, #c)", "c")] {
        assert_eq!(ids(&doc, selector), found, "{selector}");
    }
}

#[test]
fn the_new_states_count_as_classes_and_take_no_arguments() {
    for name in [":active", ":focus-visible"] {
        assert_eq!(parse_selector(name).unwrap().specificity, (0, 1, 0), "{name}");
        assert!(parse_selector(&format!("{name}(a)")).is_none() && parse_selector(&format!("{name}()")).is_none(), "{name}");
    }
}
