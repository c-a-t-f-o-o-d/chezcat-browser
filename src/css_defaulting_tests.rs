use super::*;

/// A property with two values that are neither the initial one nor each other.
pub(in crate::css) const VALUES: &[(&str, &str, &str)] = &[
    ("color", "#123456", "#654321"), ("font-family", "Arial", "Georgia"), ("font-size", "20px", "30px"),
    ("unicode-bidi", "embed", "isolate"),
    ("font-weight", "700", "300"), ("font-style", "italic", "oblique 20deg"), ("font-width", "75%", "125%"),
    ("font-synthesis-weight", "none", "none"), ("font-synthesis-style", "none", "oblique-only"),
    ("font-synthesis-small-caps", "none", "none"), ("font-synthesis-position", "none", "none"),
    ("font-feature-settings", "\"smcp\"", "\"tnum\""), ("font-variation-settings", "\"wght\" 300", "\"wght\" 500"), ("font-language-override", "\"SRB\"", "\"TRK\""),
    ("font-variant-ligatures", "none", "no-contextual"), ("font-variant-caps", "small-caps", "unicase"),
    ("font-variant-alternates", "historical-forms", "historical-forms"), ("font-variant-numeric", "ordinal", "slashed-zero"),
    ("font-variant-east-asian", "ruby", "jis78"), ("font-variant-position", "sub", "super"), ("font-kerning", "none", "none"),
    ("line-height", "2", "30px"), ("letter-spacing", "1px", "2px"), ("word-spacing", "1px", "2px"),
    ("text-align-all", "center", "justify"), ("text-align-last", "center", "justify"), ("text-justify", "none", "inter-word"), ("hanging-punctuation", "first", "allow-end last"), ("ruby-position", "over", "under"), ("ruby-align", "start", "center"), ("ruby-merge", "merge", "auto"), ("ruby-overhang", "none", "none"), ("initial-letter", "3 2", "2"), ("initial-letter-align", "border-box hanging", "leading"), ("initial-letter-wrap", "first", "5px"), ("text-indent", "10px", "20px"), ("text-transform", "uppercase full-width", "math-auto"),
    ("text-decoration-line", "underline", "overline line-through"), ("text-decoration-style", "dotted", "wavy"), ("text-decoration-color", "red", "blue"), ("text-decoration-thickness", "3px", "from-font"),
    ("text-shadow", "1px 2px", "red 3px 3px 4px"), ("text-overflow", "ellipsis", "'A' fade"), ("content", "'A' open-quote", "none"), ("quotes", "none", "'A' 'B'"), ("contain", "style", "none"), ("counter-reset", "a 1", "reversed(b)"), ("counter-increment", "a 1", "b 2"), ("counter-set", "a 1", "b 2"), ("text-emphasis-style", "dot", "'Ab'"), ("text-emphasis-color", "red", "blue"), ("text-emphasis-position", "under", "over left"), ("text-decoration-skip-ink", "none", "all"), ("text-underline-position", "under", "from-font left"), ("text-underline-offset", "3px", "4px"), ("white-space-collapse", "preserve", "break-spaces"),
    ("white-space-trim", "discard-inner", "discard-before discard-after"), ("text-wrap-mode", "nowrap", "nowrap"),
    ("baseline-source", "first", "last"), ("alignment-baseline", "middle", "text-top"), ("baseline-shift", "3px", "bottom"), ("dominant-baseline", "middle", "hanging"), ("tab-size", "3", "10px"), ("overflow-wrap", "anywhere", "break-word"),
    ("word-break", "break-all", "keep-all"), ("line-break", "anywhere", "loose"), ("hyphens", "none", "auto"),
    ("math-style", "compact", "compact"), ("math-shift", "compact", "compact"), ("math-depth", "2", "3"),
    ("list-style-type", "square", "none"), ("list-style-image", "url(a.png)", "url(b.png)"), ("list-style-position", "inside", "inside"), ("marker-side", "match-parent", "match-parent"), ("caption-side", "bottom", "bottom"), ("border-spacing", "5px", "6px"),
    ("visibility", "hidden", "hidden"), ("pointer-events", "none", "all"), ("image-rendering", "pixelated", "pixelated"),
    ("display", "flex", "inline-block"), ("position", "relative", "absolute"), ("float", "left", "right"), ("clear", "left", "both"), ("top", "1px", "2px"), ("right", "1px", "2px"),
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
        let output = compute_with_environment_and_properties(&document, &HashMap::new(), None, None);
        output.computed_properties.generated().iter().any(|made| made.style.padding[0] == Length::Px(5.0))
    };
    assert!(padding(""));
    assert!(!padding("all:unset"));
}

#[test]
fn custom_properties_follow_keywords_that_come_from_var() {
    let page = "<div id=p><span id=t>a</span></div>";
    let red = look("#t{color:red}", page);
    for sheet in [
        "#p{--c:red}#t{--c:blue;--c:var(--none,inherit);color:var(--c)}",
        "#p{--c:red}#t{--c:var(--none, UNSET );color:var(--c)}",
        "#p{--c:blue}#t{--c:var(--none,initial);color:var(--c,red)}",
        "#p{--c:red}#t{--c:blue;--c:var(--none,revert);color:var(--c)}",
        "@layer a{#t{--c:red}}#t{--c:blue;--c:var(--none,Revert-Layer);color:var(--c)}",
        "@layer a{#t{--c:red}}@layer b{#t{--c:blue}}#t{--c:var(--none,revert-layer);color:red;color:var(--c)}@layer b{#t{--c:var(--none,revert-layer)}}",
        // What uses the property sees the value below, in any order.
        "@layer a{#t{--c:red}}#t{--b:var(--c);--c:var(--none,revert-layer);--d:var(--b);color:var(--d)}",
        "@layer a{#t{--c:red}}#t{--b:var(--c,revert-layer);--c:var(--none,revert-layer);color:var(--b)}",
        "@layer a{#t{--w:revert-layer;--c:red}}#t{--c:var(--w,revert-layer);color:var(--c)}",
        // A keyword with other words is an ordinary value.
        "#p{--c:blue}#t{--c:var(--none,inherit) x;--d:red;color:var(--d)}",
        // The property of a cycle has no value.
        "#p{--c:blue}#t{--c:var(--c,inherit);color:var(--c,red)}",
    ] { same(sheet, &look(sheet, page), &red); }
}

/// A value that turns out to be wrong only after `var()` took the place of
/// all others already. An invalid declaration was never there.
/// https://www.w3.org/TR/css-variables-1/#invalid-at-computed-value-time
#[test]
fn a_value_that_becomes_invalid_acts_like_unset() {
    const WRONG: &str = "#p{--wrong:12garbage();--loop:var(--loop);--empty:;--first:var(--second);--second:var(--first)}";
    let page = "<div id=p><span id=t>a</span></div>";
    let mut found = Vec::new();
    let shorthands = [("margin", "1px 2px"), ("margin-inline", "1px"), ("margin-block", "1px"), ("padding", "1px 2px"), ("padding-inline", "1px"), ("padding-block", "1px"),
        ("border", "2px solid red"), ("border-top", "2px solid red"), ("border-width", "2px"), ("border-style", "solid"), ("border-color", "red"), ("border-radius", "3px"),
        ("inset", "1px"), ("gap", "1px 2px"), ("flex", "2 3 4px"), ("flex-flow", "column wrap"), ("font", "italic 700 20px/2 Arial"), ("font-variant", "small-caps"),
        ("font-synthesis", "none"), ("background", "red"), ("overflow", "hidden"), ("list-style", "square"), ("text-decoration", "underline"), ("text-emphasis", "dot"), ("white-space", "pre"),
        ("place-content", "center"), ("place-items", "center"), ("place-self", "center"), ("grid-column", "2 / 3"), ("scroll-margin", "1px"), ("scroll-padding", "1px"),
        ("inset-inline", "1px 2px"), ("inset-block", "1px"), ("border-inline", "2px solid red"), ("border-block-end", "2px solid red"), ("border-inline-width", "2px 4px"),
        ("border-inline-style", "solid"), ("border-block-color", "red"), ("scroll-margin-inline", "1px 2px"), ("scroll-padding-block", "1px"),
        ("inline-size", "7px"), ("max-block-size", "7px"), ("inset-inline-start", "1px"), ("border-start-start-radius", "3px")];
    for (name, one) in VALUES.iter().map(|&(name, one, _)| (name, one)).chain(shorthands) {
        let lines = if name.ends_with("-width") { "#p,#t{border-style:solid}" } else { "" };
        let with = |last: &str| look(&format!("{WRONG}{lines}#t{{{name}:{one}}}#t{{{last}}}"), page);
        let unset = with(&format!("{name}:unset"));
        for value in ["var(--none)", "var(--wrong)", "var(--loop)", "var(--first)", "var(--none,var(--none))", "var(--wrong) var(--wrong)", "var(--none,12garbage())"] {
            found.push(difference(&format!("{name}: {value}"), &with(&format!("{name}:{value}")), &unset));
            found.push(difference(&format!("{name}: important {value}"), &with(&format!("{name}:{value}!important;{name}:{one}")), &unset));
        }
        let kept = with("");
        for value in ["12garbage()", "var(none)", "var()", "var(--none))", ")", "var(--a b)"] {
            found.push(difference(&format!("{name}: {value}"), &with(&format!("{name}:{value}")), &kept));
        }
    }
    none(found);
}

/// Shorthands with values that leave out what they can. Those of drawings
/// have no part in the look of an element.
const SHORT: &[(&str, &[&str])] = &[
    ("background", &["none", "#abcdef", "url(c.png)", "0 0 / 3px 4px repeat-y #abcdef", "content-box", "border-box content-box"]),
    ("border", &["none", "solid", "7px", "7px solid #abcdef"]), ("border-top", &["solid", "7px solid #abcdef"]), ("border-right", &["solid", "#abcdef"]),
    ("border-bottom", &["solid", "7px"]), ("border-left", &["solid", "7px solid #abcdef"]), ("border-width", &["7px", "7px 8px", "7px 8px 9px 6px"]),
    ("border-style", &["solid", "none solid"]), ("border-color", &["#abcdef", "#abcdef #fedcba"]), ("border-radius", &["7px", "7px 8px 9px", "7px / 8px"]),
    ("flex", &["none", "auto", "5", "5 7px", "7px"]), ("flex-flow", &["column-reverse", "wrap", "nowrap row"]),
    ("font", &["15px Verdana", "oblique 15px/3 Verdana", "small-caps 600 expanded 15px Verdana"]), ("font-synthesis", &["none", "weight", "style small-caps"]),
    ("font-variant", &["normal", "none", "all-small-caps tabular-nums"]), ("gap", &["7px", "7px 8px"]), ("grid-column", &["4", "4 / 5", "span 2"]),
    ("inset", &["7px", "7px auto", "7px 8px 9px"]), ("list-style", &["none", "circle", "inside", "url(c.png) inside"]), ("margin", &["7px", "7px auto", "7px 8px 9px 6px"]),
    ("overflow", &["clip", "auto", "visible"]), ("padding", &["7px", "7px 8px"]), ("place-content", &["end", "start end"]), ("place-items", &["end", "start end"]),
    ("place-self", &["end", "start end"]), ("scroll-margin", &["7px", "7px 8px"]), ("scroll-padding", &["7px", "auto 8px"]),
    ("text-decoration", &["none", "line-through", "dotted"]), ("text-emphasis", &["none", "open dot", "'x' red"]), ("white-space", &["normal", "pre-line", "nowrap", "preserve discard-after"]), ("vertical-align", &["baseline", "first text-top", "middle 2px", "super"]),
    ("margin-inline", &["7px", "7px 8px"]), ("margin-block", &["7px"]), ("padding-inline", &["7px 8px"]), ("padding-block", &["7px"]),
    ("inset-inline", &["7px", "7px auto"]), ("inset-block", &["7px 8px"]), ("scroll-margin-inline", &["7px", "7px 8px"]), ("scroll-margin-block", &["7px 8px"]),
    ("scroll-padding-inline", &["auto 8px"]), ("scroll-padding-block", &["7px"]),
    ("border-inline", &["none", "solid", "7px solid #abcdef"]), ("border-block", &["solid", "7px solid #abcdef"]),
    ("border-inline-start", &["solid", "7px solid #abcdef"]), ("border-inline-end", &["solid", "7px"]), ("border-block-start", &["solid", "#abcdef"]), ("border-block-end", &["7px solid"]),
    ("border-inline-width", &["7px", "7px 8px"]), ("border-block-width", &["7px 8px"]), ("border-inline-style", &["solid", "none solid"]), ("border-block-style", &["solid none"]),
    ("border-inline-color", &["#abcdef", "#abcdef #fedcba"]), ("border-block-color", &["#abcdef"]),
    ("text-align", &["right", "justify", "justify-all"]),
];

/// CSS Cascade 5, section 3: a shorthand sets all its parts, those that it
/// leaves out to their first value, and all with one importance.
#[test]
fn a_shorthand_acts_like_all_of_its_parts_at_once() {
    let page = "<div id=p><span id=t>a</span></div>";
    let mut found = Vec::new();
    for (name, values) in SHORT {
        let parts: Vec<&str> = property_table::places(name, false).into_iter().map(|at| LONGHANDS[at].name).collect();
        assert!(parts.len() > 1, "{name}");
        let others: Vec<_> = VALUES.iter().filter(|(own, ..)| parts.contains(own)).collect();
        assert_eq!(others.len(), parts.len(), "{name}");
        let all = |end: &str| others.iter().map(|(part, one, _)| format!("{part}:{one}{end};")).collect::<String>();
        let own = |text: &str| look(&format!("#t{{{text}}}"), page);
        for value in *values {
            let (short, alone) = (format!("{name}:{value}"), own(&format!("{name}:{value}")));
            for (what, text) in [
                ("after its parts", format!("{}{short}", all(""))),
                ("twice", format!("{name}:{};{short}", values[values.len() - 1])),
                ("above later parts", format!("{short}!important;{}", all(""))),
                ("after important parts", format!("{}{short}!important", all("!important"))),
                ("from a variable", format!("--v:{value};{}{name}:var(--v)", all(""))),
                ("important from a variable", format!("--v:{value};{name}:var(--v)!important;{}", all(""))),
                ("before a wrong one", format!("{short};{name}:{value} bogus!;{name}:;{name}:{value} 7garbage()")),
            ] { found.push(difference(&format!("{short} {what}"), &own(&text), &alone)); }
            for (part, _, two) in &others {
                let late = own(&format!("{short};{part}:{two}"));
                found.push(difference(&format!("{short} and {part} by importance"), &own(&format!("{part}:{two}!important;{short}")), &late));
                found.push(difference(&format!("{short} and {part} by layer"), &look(&format!("@layer a{{#t{{{short}}}}}#t{{{part}:{two}}}"), page), &late));
                found.push(difference(&format!("{short} and {part} by variable"), &own(&format!("--v:{value};{name}:var(--v);{part}:{two}")), &late));
            }
        }
        for keyword in ["initial", "inherit", "unset", "revert", "revert-layer"] {
            let each: String = parts.iter().map(|part| format!("{part}:{keyword};")).collect();
            let with = |text: &str| look(&format!("#p{{{}}}@layer a{{#t{{{}}}}}#t{{{}{text}}}", all(""), others.iter().map(|(part, _, two)| format!("{part}:{two};")).collect::<String>(), all("")), page);
            found.push(difference(&format!("{name}:{keyword}"), &with(&format!("{name}:{keyword}")), &with(&each)));
        }
    }
    none(found);
    // Every shorthand of the table is here, but those of drawings.
    let missing: Vec<_> = supports::PROPERTIES.iter().filter(|name| property_table::places(name, false).len() > 1 && !SHORT.iter().any(|(own, _)| own == *name)).collect();
    assert!(missing.iter().all(|name| matches!(**name, "all" | "mask" | "marker")), "{missing:?}");
}
