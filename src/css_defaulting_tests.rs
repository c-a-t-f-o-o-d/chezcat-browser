use super::*;

/// A property with two values that are neither the initial one nor each other.
pub(in crate::css) const VALUES: &[(&str, &str, &str)] = &[
    ("color", "#123456", "#654321"), ("font-family", "Arial", "Georgia"), ("font-size", "20px", "30px"),
    ("unicode-bidi", "embed", "isolate"),
    ("font-weight", "700", "300"), ("font-style", "italic", "oblique 20deg"), ("font-width", "75%", "125%"),
    ("font-synthesis-weight", "none", "none"), ("font-synthesis-style", "none", "oblique-only"),
    ("font-synthesis-small-caps", "none", "none"), ("font-synthesis-position", "none", "none"),
    ("font-feature-settings", "\"smcp\"", "\"tnum\""), ("font-variation-settings", "\"wght\" 300", "\"wght\" 500"),
    ("font-variant-ligatures", "none", "no-contextual"), ("font-variant-caps", "small-caps", "unicase"),
    ("font-variant-alternates", "historical-forms", "historical-forms"), ("font-variant-numeric", "ordinal", "slashed-zero"),
    ("font-variant-east-asian", "ruby", "jis78"), ("font-variant-position", "sub", "super"), ("font-kerning", "none", "none"),
    ("line-height", "2", "30px"), ("letter-spacing", "1px", "2px"), ("word-spacing", "1px", "2px"),
    ("text-align", "center", "right"), ("text-indent", "10px", "20px"), ("text-transform", "math-auto", "math-auto"),
    ("text-decoration-line", "underline", "underline"), ("white-space-collapse", "preserve", "break-spaces"),
    ("text-wrap-mode", "nowrap", "nowrap"), ("tab-size", "3", "10px"), ("overflow-wrap", "anywhere", "break-word"),
    ("word-break", "break-all", "keep-all"), ("line-break", "anywhere", "loose"), ("hyphens", "none", "auto"),
    ("math-style", "compact", "compact"), ("math-shift", "compact", "compact"), ("math-depth", "2", "3"),
    ("list-style-type", "square", "none"), ("caption-side", "bottom", "bottom"), ("border-spacing", "5px", "6px"),
    ("visibility", "hidden", "hidden"), ("pointer-events", "none", "all"), ("image-rendering", "pixelated", "pixelated"),
    ("display", "flex", "inline-block"), ("position", "relative", "absolute"), ("top", "1px", "2px"), ("right", "1px", "2px"),
    ("bottom", "1px", "2px"), ("left", "1px", "2px"), ("z-index", "3", "4"), ("order", "3", "4"), ("opacity", "0.5", "0.25"),
    ("overflow-x", "hidden", "scroll"), ("overflow-y", "hidden", "scroll"), ("content-visibility", "hidden", "hidden"),
    ("touch-action", "none", "pan-x"),
    ("transform", "translateX(5px)", "translateY(6px)"), ("translate", "5px", "6px"),
    ("width", "10px", "20px"), ("height", "10px", "20px"), ("min-width", "10px", "20px"), ("min-height", "10px", "20px"),
    ("max-width", "10px", "20px"), ("max-height", "10px", "20px"), ("box-sizing", "border-box", "border-box"),
    ("margin-top", "1px", "2px"), ("margin-right", "1px", "2px"), ("margin-bottom", "1px", "2px"), ("margin-left", "1px", "2px"),
    ("padding-top", "1px", "2px"), ("padding-right", "1px", "2px"), ("padding-bottom", "1px", "2px"), ("padding-left", "1px", "2px"),
    ("scroll-margin-top", "1px", "2px"), ("scroll-margin-right", "1px", "2px"), ("scroll-margin-bottom", "1px", "2px"), ("scroll-margin-left", "1px", "2px"),
    ("scroll-padding-top", "1px", "2px"), ("scroll-padding-right", "1px", "2px"), ("scroll-padding-bottom", "1px", "2px"), ("scroll-padding-left", "1px", "2px"),
    ("border-top-width", "1px", "2px"), ("border-right-width", "1px", "2px"), ("border-bottom-width", "1px", "2px"), ("border-left-width", "1px", "2px"),
    ("border-top-style", "solid", "solid"), ("border-right-style", "solid", "solid"), ("border-bottom-style", "solid", "solid"), ("border-left-style", "solid", "solid"),
    ("border-top-color", "#112233", "#332211"), ("border-right-color", "#112233", "#332211"), ("border-bottom-color", "#112233", "#332211"), ("border-left-color", "#112233", "#332211"),
    ("border-top-left-radius", "1px", "2px"), ("border-top-right-radius", "1px", "2px"), ("border-bottom-right-radius", "1px", "2px"), ("border-bottom-left-radius", "1px", "2px"),
    ("background-color", "#112233", "#332211"), ("background-image", "url(a.png)", "url(b.png)"), ("background-repeat", "no-repeat", "repeat-x"),
    ("background-position", "1px 2px", "3px 4px"), ("background-size", "contain", "cover"), ("background-clip", "padding-box", "content-box"),
    ("background-origin", "border-box", "content-box"), ("object-fit", "contain", "cover"), ("object-position", "1px 2px", "3px 4px"),
    ("flex-direction", "column", "row-reverse"), ("flex-wrap", "wrap", "wrap-reverse"), ("flex-grow", "2", "3"), ("flex-shrink", "2", "3"),
    ("flex-basis", "10px", "20px"), ("justify-content", "center", "flex-end"), ("align-content", "center", "flex-end"),
    ("align-items", "center", "flex-end"), ("align-self", "center", "flex-end"), ("justify-items", "center", "end"), ("justify-self", "center", "end"),
    ("row-gap", "1px", "2px"), ("column-gap", "1px", "2px"), ("grid-template-columns", "10px 20px", "30px"),
    ("grid-column-start", "2", "3"), ("grid-column-end", "2", "3"),
];

/// The style of the element with the name `t`, without what a declaration
/// leaves as a trace of itself.
fn look(sheet: &str, body: &str) -> String {
    let document = crate::html::parse(&format!("<!doctype html><style>{sheet}</style>{body}"));
    let node = document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { attrs, .. }
        if attrs.iter().any(|attr| attr.name.qualified == "id" && attr.value == "t"))).expect("no element");
    let cascade = compute_with_environment_and_properties(&document, &HashMap::new(), None, None);
    let mut style = Style::clone(&cascade.styles[node]);
    style.sized = [false; 2];
    let properties = &cascade.computed_properties;
    format!("touch {:?} opacity {:?} {style:?}", properties.read_touch_action(node), properties.read_opacity(node))
}

fn body(attributes: &str) -> String { format!("<div id=p><div id=t {attributes}>a</div></div>") }

/// Where two looks differ.
fn difference(name: &str, own: &str, wanted: &str) -> Option<String> {
    if own == wanted { return None; }
    let at = own.bytes().zip(wanted.bytes()).position(|(own, wanted)| own != wanted).unwrap_or(0).saturating_sub(40);
    let part = |text: &str| text.chars().skip(at).take(120).collect::<String>();
    Some(format!("{name}\n is     {}\n wanted {}", part(own), part(wanted)))
}

#[track_caller]
fn same(name: &str, own: &str, wanted: &str) {
    if let Some(difference) = difference(name, own, wanted) { panic!("{difference}"); }
}

/// The same for every property, with all differences at once.
#[track_caller]
fn none(differences: Vec<Option<String>>) {
    let differences: Vec<String> = differences.into_iter().flatten().collect();
    assert!(differences.is_empty(), "{} differences\n{}", differences.len(), differences.join("\n"));
}

#[test]
fn values_of_the_cases_change_the_look() {
    let plain = look("", &body(""));
    for (name, one, _) in VALUES.iter().filter(|(name, ..)| *name != "touch-action") {
        assert_ne!(look(&format!("#t{{{name}:{one}}}"), &body("")), plain, "{name}");
    }
}

/// https://www.w3.org/TR/2022/CR-css-cascade-5-20220113/#defaulting-keywords
#[test]
fn initial_inherit_and_unset_act_on_every_property() {
    let mut found = Vec::new();
    let page = "<div id=p><span id=t>a</span></div>";
    for (name, one, two) in VALUES {
        let inherited = LONGHANDS[property_table::place(name).unwrap()].inherited;
        // Without a line a border has no width that a child could take.
        let lines = if name.ends_with("-width") { "#p,#t{border-style:solid}" } else { "" };
        let with = |value: &str| look(&format!("{lines}#p{{{name}:{two}}}#t{{{name}:{one};{name}:{value}}}"), page);
        let explicit = with(two);
        let mut parent_only = look(&format!("{lines}#p{{{name}:{two}}}"), page);
        if !inherited { found.push(difference(&format!("{name}: initial"), &with("initial"), &parent_only)); }
        else { parent_only = with("unset"); assert_ne!(with("initial"), explicit, "{name}: initial"); }
        found.push(difference(&format!("{name}: inherit"), &with("inherit"), &explicit));
        found.push(difference(&format!("{name}: unset"), &with("unset"), &parent_only));
        if inherited { found.push(difference(&format!("{name}: unset as inherit"), &with("unset"), &explicit)); }
        // Other words in capitals, and out of a variable.
        found.push(difference(&format!("{name}: INHERIT"), &with("INHERIT"), &explicit));
        found.push(difference(&format!("{name}: var"), &with("var(--none, inherit)"), &explicit));
    }
    none(found);
}

#[test]
fn initial_values_do_not_depend_on_the_parent() {
    let mut found = Vec::new();
    for (name, one, two) in VALUES {
        if LONGHANDS[property_table::place(name).unwrap()].take.is_none() { continue; }
        let place = property_table::place(name).unwrap();
        let read = |sheet: &str| {
            let document = crate::html::parse(&format!("<style>{sheet}</style><div id=p><b id=t></b></div>"));
            let node = document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "b")).unwrap();
            let mut style = Style::clone(&compute(&document, &HashMap::new())[node]);
            style.sized = [false; 2];
            let (mut own, mut status) = (Style::default(), Status::INITIAL);
            copy(&[place], (&mut own, &mut status), (&style, &Status::INITIAL));
            format!("{own:?}")
        };
        let initial = read(&format!("#p{{{name}:{two}}}#t{{{name}:{one};{name}:initial}}"));
        // Without a line of its own an element shows the one its parent draws.
        if *name == "text-decoration-line" { continue; }
        found.push(difference(name, &initial, &format!("{:?}", Style::default())));
    }
    none(found);
}

#[test]
fn revert_shows_the_look_of_the_browser() {
    // Elements with a look of their own, and attributes that count as rules of the page.
    let bodies = ["<div id=t>a</div>", "<h1 id=t>a</h1>", "<a href=x id=t>a</a>", "<ul id=t></ul>", "<ul dir=rtl id=t></ul>", "<button id=t>a</button>",
        "<table><tr><th id=t>a</th></tr></table>", "<div hidden id=t></div>", "<pre id=t></pre>", "<b><i id=t></i></b>"];
    let mut found = Vec::new();
    for (name, one, two) in VALUES {
        for (at, body) in bodies.iter().enumerate() {
            let own = look("", body);
            let label = format!("{name} in {body}");
            found.push(difference(&label, &look(&format!("#t{{{name}:{one}}}#t{{{name}:revert}}"), body), &own));
            if at > 1 { continue; }
            found.push(difference(&label, &look(&format!("@layer a{{#t{{{name}:{one}}}}}#t{{{name}:{two};{name}:ReVert!important}}"), body), &own));
            found.push(difference(&label, &look(&format!("#t{{{name}:{one}!important;{name}:var(--none, revert)!important}}"), body), &own));
        }
    }
    none(found);
    let table = "<table id=t cellspacing=7 width=300 align=center></table>";
    same("attributes", &look("#t{border-spacing:revert;width:revert;margin:revert}", table), &look("", "<table id=t></table>"));
    same("cell", &look("#t{padding:revert;white-space:revert}", "<table cellpadding=9><tr><td nowrap id=t></table>"), &look("", "<table><tr><td id=t></table>"));
    let letter = |attributes: &str| format!("<math><mi id=t {attributes}>a</mi></math>");
    same("letter", &look("#t{color:revert;background-color:revert;font-size:revert}", &letter("mathcolor=red mathbackground=blue mathsize=30px")), &look("", &letter("")));
    same("face", &look("#t{font-family:revert}", "<font face=Arial id=t></font>"), &look("", "<font id=t></font>"));
}

#[test]
fn revert_layer_shows_the_layer_below_for_every_property() {
    let mut found = Vec::new();
    for (name, one, two) in VALUES {
        let low = look(&format!("#t{{{name}:{one}}}"), &body(""));
        let plain = look("", &body(""));
        for sheet in [
            format!("@layer a{{#t{{{name}:{one}}}}}#t{{{name}:{two}}}#t{{{name}:revert-layer}}"),
            format!("@layer a,b;@layer b{{#t{{{name}:{two};{name}:revert-layer}}}}@layer a{{#t{{{name}:{one}}}}}"),
            format!("@layer a{{#t{{{name}:{one}}}}}#t{{{name}:{two};{name}:var(--none, revert-layer)}}"),
            // An important one goes below the normal part of its layer.
            format!("@layer a{{#t{{{name}:{one}}}}}@layer b{{#t{{{name}:{two};{name}:revert-layer!important}}}}#t{{{name}:{two}}}"),
        ] { found.push(difference(&format!("{name}: {sheet}"), &look(&sheet, &body("")), &low)); }
        found.push(difference(name, &look(&format!("#t{{{name}:{one};{name}:revert-layer}}"), &body("")), &plain));
        found.push(difference(name, &look(&format!("#t{{{name}:{one}}}"), &body(&format!("style='{name}:{two};{name}:revert-layer'").replace('"', "&quot;"))), &low));
        found.push(difference(name, &look(&format!("#t{{{name}:{one}!important}}"), &body(&format!("style='{name}:{two}!important;{name}:revert-layer!important'").replace('"', "&quot;"))), &low));
    }
    none(found);
}

#[test]
fn a_shorthand_can_be_taken_back_in_part() {
    for (name, value, part, wanted) in [
        ("margin", "1px 2px 3px 4px", "margin-left", "margin:1px 2px 3px 9px"),
        ("margin", "1px 2px 3px 4px", "margin-inline-end", "margin:1px 9px 3px 4px"),
        ("padding", "1px", "padding-block", "padding:9px 1px"),
        ("inset", "1px", "top", "inset:9px 1px 1px"),
        ("border", "2px solid red", "border-left-width", "border:2px solid red;border-left-width:9px"),
        ("border", "2px solid red", "border-width", "border:9px solid red"),
        ("border-radius", "1px 2px 3px 4px", "border-top-right-radius", "border-radius:1px 9px 3px 4px"),
        ("gap", "1px 2px", "row-gap", "gap:9px 2px"),
        ("scroll-margin", "1px", "scroll-margin-top", "scroll-margin:9px 1px 1px"),
        ("scroll-padding", "1px", "scroll-padding-left", "scroll-padding:1px 1px 1px 9px"),
        ("font", "italic 700 condensed 20px/2 Arial", "font-size", "font:italic 700 condensed 9px/2 Arial"),
        ("font", "italic 700 condensed 20px/2 Arial", "line-height", "font:italic 700 condensed 20px/9px Arial"),
    ] {
        let sheet = format!("@layer a{{#t{{{part}:9px}}}}#t{{{name}:{value};{part}:revert-layer}}");
        same(&sheet, &look(&sheet, &body("")), &look(&format!("#t{{{wanted}}}"), &body("")));
    }
    for (sheet, wanted) in [
        ("@layer a{#t{font-width:75%;font-weight:300}}#t{font:italic small-caps 700 20px Arial;font-width:revert-layer;font-weight:revert-layer}",
            "font:italic small-caps 300 20px Arial;font-width:75%"),
        ("@layer a{#t{font-kerning:none}}#t{font:small-caps 20px Arial;font-kerning:revert-layer}", "font:small-caps 20px Arial;font-kerning:none"),
        ("@layer a{#t{overflow-x:hidden;overflow-y:scroll}}#t{overflow:auto;overflow-y:revert-layer}", "overflow:auto scroll"),
        ("@layer a{#t{text-wrap-mode:nowrap}}#t{white-space:pre-wrap;text-wrap-mode:revert-layer}", "white-space:pre"),
        ("@layer a{#t{background-repeat:repeat-x}}#t{background:url(a.png) no-repeat red;background-repeat:revert-layer}", "background:url(a.png) repeat-x red"),
        ("@layer a{#t{justify-self:end}}#t{place-self:center;justify-self:revert-layer}", "place-self:center end"),
        ("@layer a{#t{flex-grow:7}}#t{flex:1 2 3px;flex-grow:revert-layer}", "flex:7 2 3px"),
        // Two longhands from different layers below.
        ("@layer a{#t{margin-top:7px}}@layer b{#t{margin:5px;margin-top:revert-layer}}#t{margin:1px;margin-top:revert-layer;margin-left:revert-layer}", "margin:7px 1px 1px 5px"),
        // A later value counts, also a part of a later shorthand.
        ("@layer a{#t{margin:9px}}#t{margin:1px;margin-left:revert-layer;margin-left:4px}", "margin:1px 1px 1px 4px"),
        ("@layer a{#t{margin:9px}}#t{margin-left:revert-layer;margin:3px}", "margin:3px"),
        // A value that is not valid leaves the one before.
        ("@layer a{#t{margin:9px}}#t{margin:1px;margin-left:revert-layer;margin-left:red}", "margin:1px 1px 1px 9px"),
    ] {
        same(sheet, &look(sheet, &body("")), &look(&format!("#t{{{wanted}}}"), &body("")));
    }
}

#[test]
fn all_resets_an_element() {
    let everything: String = VALUES.iter().map(|(name, one, _)| format!("{name}:{one};")).collect();
    let page = "<div id=p><span id=t>a</span></div>";
    let kept = "direction:rtl;unicode-bidi:embed;";
    let plain = look(&format!("#t{{{kept}}}"), page);
    for keyword in ["unset", "revert", "revert-layer", "UNSET", "var(--none)", "var(--none, revert)"] {
        same(keyword, &look(&format!("#t{{{everything}{kept}all:{keyword}}}"), page), &plain);
    }
    same("inline", &look(&format!("#t{{{everything}{kept}}}"), &page.replace("id=t", "id=t style='all:unset'")), &plain);
    same("important", &look(&format!("#t{{{everything}{kept}}}#t{{all:unset!important}}#p #t{{color:red}}"), page), &plain);
    same("lower layer", &look(&format!("@layer a{{#t{{all:unset}}}}#t{{color:red}}"), page), &look("#t{color:red}", page));
    same("not a keyword", &look("#t{all:red;all:unset red;color:red}", page), &look("#t{color:red}", page));
    same("in order", &look("#t{color:blue;all:unset;margin:3px}", page), &look("#t{margin:3px}", page));
    // The look that the browser gives is no part of `unset`, but of `revert`.
    let heading = "<h1 id=t>a</h1>";
    same("revert", &look("#t{margin:3px;color:red;all:revert}", heading), &look("", heading));
    same("initial", &look("#t{all:initial}", heading), &look("", "<section><span id=t>a</span></section>"));
    same("unset in a colored box", &look("#p{color:red;margin:4px}#t{all:unset}", page), &look("#p{color:red;margin:4px}", page));
    let parent = look("#p{color:red;margin:4px;opacity:.5}#t{display:block;border-width:0;color:red;margin:4px;opacity:.5}", page);
    same("inherit", &look("#p{color:red;margin:4px;opacity:.5}#t{all:inherit}", page), &parent);
}

#[test]
fn custom_properties_go_back_too() {
    let page = "<div id=p><span id=t>a</span></div>";
    let red = look("#t{color:red}", page);
    for sheet in [
        "@layer a{#t{--c:red}}#t{--c:blue;--c:revert-layer;color:var(--c)}",
        "#p{--c:red}#t{--c:blue;--c:revert;color:var(--c)}",
        "#t{--c:red;all:initial;all:unset;color:var(--c)}",
        "#p{--c:red}#t{--c:blue;--c: Revert-Layer ;color:var(--c)}",
        "@layer a{#t{--c:red}}@layer b{#t{--c:blue;--c:revert-layer!important}}#t{--c:blue;color:var(--c)}",
    ] { same(sheet, &look(sheet, page), &red); }
}

#[test]
fn the_direction_goes_back_before_logical_sides_are_read() {
    let page = body("");
    for (sheet, wanted) in [
        ("@layer a{#t{direction:rtl}}#t{direction:ltr;direction:revert-layer;margin-inline-start:4px}", "direction:rtl;margin-right:4px"),
        ("#t{direction:rtl;direction:revert;margin-inline-start:4px}", "margin-left:4px"),
        ("@layer a{#t{margin-right:7px}}#t{direction:rtl;margin:1px;margin-inline-start:revert-layer}", "direction:rtl;margin:1px 7px 1px 1px"),
    ] { same(sheet, &look(sheet, &page), &look(&format!("#t{{{wanted}}}"), &page)); }
}

#[test]
fn drawings_follow_the_keywords() {
    let shape = "<svg><rect id=t fill=lime width=10 height=10 /></svg>";
    for (sheet, wanted) in [
        ("@layer a{#t{fill:red}}#t{fill:blue;fill:revert-layer}", "#t{fill:red}"),
        ("#t{fill:blue;fill:revert-layer}", ""),
        ("#t{fill:blue;fill:revert}", "#t{fill:unset}"),
        ("#t{fill:blue;stroke:red;all:revert}", "#t{all:unset}"),
        ("@layer a{#t{stroke-width:3px}}#t{stroke-width:9px;stroke-width:revert-layer}", "#t{stroke-width:3px}"),
        ("@layer a{#t{marker-mid:url(#a)}}#t{marker:url(#b);marker-mid:revert-layer}", "#t{marker:url(#b);marker-mid:url(#a)}"),
    ] { same(sheet, &look(sheet, shape), &look(wanted, shape)); }
    let text = "<svg><text id=t>a</text></svg>";
    same("text", &look("@layer a{#t{font-weight:300}}#t{font:italic 700 20px Arial;font-weight:revert-layer}", text), &look("#t{font:italic 700 20px Arial;font-weight:300}", text));
}

#[test]
fn a_box_before_the_content_follows_all() {
    let padding = |rest: &str| {
        let document = crate::html::parse(&format!("<style>p::before{{content:'';display:block;padding-top:5px;{rest}}}</style><p>a</p>"));
        compute(&document, &HashMap::new()).iter().any(|style| style.before_block_padding_top.is_some())
    };
    assert!(padding(""));
    assert!(!padding("all:unset"));
}
