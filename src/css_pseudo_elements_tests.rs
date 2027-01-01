//! Which letter a block styles, and the values that it has.
use super::*;

fn cascade(style: &str, body: &str) -> (Document, CascadeOutput) {
    let doc = crate::html::parse(&format!("<!doctype html><style>{style}</style><body>{body}"));
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    (doc, output)
}

/// The letters with their punctuation, and the color of the innermost box.
fn letters(style: &str, body: &str) -> Vec<String> {
    let (doc, output) = cascade(style, body);
    output.computed_properties.first_letters().iter().map(|letter| {
        let NodeKind::Text(text) = &doc.nodes[letter.text].kind else { panic!("no text") };
        text.chars().skip(letter.range.start).take(letter.range.len()).collect()
    }).collect()
}

fn letter(style: &str, body: &str) -> Style {
    let (_, output) = cascade(style, body);
    let letters = output.computed_properties.first_letters();
    assert_eq!(letters.len(), 1, "{style} {body}");
    Style::clone(letters[0].boxes.last().unwrap())
}

const RED: &str = "p::first-letter{color:red}";

#[test]
fn a_first_letter_takes_its_punctuation_along() {
    for (text, wanted) in [
        ("Abc", "A"), ("  \n Abc", "A"), ("\u{201c}Abc\u{201d}", "\u{201c}A"), ("(a) b", "(a)"), ("A, b", "A,"), ("A.) b", "A.)"), ("1. b", "1."), ("12", "1"),
        ("A-b", "A"), ("A\u{2014}b", "A"), ("A(b", "A"), ("-A", "-A"), ("\u{ab}\u{a0}A\u{a0}\u{bb}", "\u{ab}\u{a0}A"), ("\u{201c} \u{2018}Twas", "\u{201c} \u{2018}T"),
        ("A\u{2009}! b", "A\u{2009}!"), ("A\u{2009}b", "A"), ("\u{2026}a", "\u{2026}a"), ("$5", "$"), ("e\u{301}t", "e\u{301}"), ("\u{1f469}\u{200d}\u{1f680} up", "\u{1f469}\u{200d}\u{1f680}"),
        ("\u{65e5}\u{672c}", "\u{65e5}"), ("\u{300c}\u{65e5}\u{300d}\u{3002}", "\u{300c}\u{65e5}\u{300d}\u{3002}"), ("ij", "i"),
    ] {
        assert_eq!(letters(RED, &format!("<p>{text}</p>")), [wanted], "{text:?}");
    }
    for text in ["", "   ", "...", "\u{201c}", "\u{3000}A", "\u{200b}A", "- \u{3000}A"] { assert!(letters(RED, &format!("<p>{text}</p>")).is_empty(), "{text:?}"); }
}

#[test]
fn two_letters_are_one_in_dutch() {
    for (body, wanted) in [("<p lang=nl>ijs</p>", "ij"), ("<p lang=nl-BE>IJs</p>", "IJ"), ("<p lang=nl>\u{2018}ij\u{2019}s</p>", "\u{2018}ij\u{2019}"), ("<p lang=nl>Ijs</p>", "I"),
        ("<p lang=en>ijs</p>", "i"), ("<p lang=en><b lang=nl>ijs</b></p>", "ij")] {
        assert_eq!(letters(RED, body), [wanted], "{body}");
    }
}

#[test]
fn a_first_letter_stands_on_the_first_line() {
    for (body, wanted) in [
        ("<p><b><i></i><i>bold</i></b> x</p>", "b"), ("<p> <b> </b> <i>x</i></p>", "x"), ("<p><!-- a -->b</p>", "b"),
        ("<p><span style=float:left>1</span>b</p>", "b"), ("<p><span style=position:absolute>1</span>b</p>", "b"), ("<p><span style=display:none>1</span>b</p>", "b"),
        ("<p><span style=display:contents>1</span>b</p>", "1"), ("<p style=display:inline-block>b</p>", "b"), ("<p style=display:table-cell>b</p>", "b"),
        ("<p><span style=position:relative>1</span>b</p>", "1"), ("<p><span style=display:block>1</span>b</p>", "1"),
        ("<p style=white-space:pre>  b</p>", "b"),
    ] { assert_eq!(letters(RED, body), [wanted], "{body}"); }
    for body in [
        "<p><br>b</p>", "<p><span style=display:block></span>b</p>", "<p><img>b</p>", "<p><input>b</p>", "<p><svg></svg>b</p>", "<p><span style=display:inline-block>1</span>b</p>", "<p><span style=display:table>1</span>b</p>",
        "<p style=display:inline>b</p>", "<p style=display:flex>b</p>", "<p style=display:contents>b</p>", "<p style=display:grid>b</p>", "<p style=display:none>b</p>", "<p style='white-space:pre'>\n\nb</p>",
    ] { assert!(letters(RED, body).is_empty(), "{body}"); }
    // A letter belongs to all blocks that begin with it.
    let (_, output) = cascade("div::first-letter{color:red;font-size:20px}p::first-letter{font-size:2em}", "<div><p>ab</p><p>cd</p></div>");
    let letters = output.computed_properties.first_letters();
    assert_eq!(letters.iter().map(|letter| (letter.boxes.len(), letter.boxes.last().unwrap().font_size, letter.boxes.last().unwrap().color)).collect::<Vec<_>>(),
        [(2, 40., 0xff0000), (1, 32., Style::default().color)]);
}

#[test]
fn selectors_name_first_letters() {
    for selector in ["p::first-letter", "p:first-letter", "P::FIRST-LETTER", "::first-letter", "div > p:first-of-type::first-letter", ".a, p::first-letter"] {
        assert!(!letters(&format!("{selector}{{color:red}}"), "<div><p class=b>a</p></div>").is_empty(), "{selector}");
    }
    for selector in ["p::first-letter b", "p::first-letter.a", "p::first-letter:hover", "p::first-letter::before", ":is(p::first-letter)", ":not(::first-letter)", ":has(::first-letter)", "p::first-letter()", "p::first-letters"] {
        assert!(letters(&format!("{selector}{{color:red}}"), "<p>a</p>").is_empty(), "{selector}");
    }
    // The element itself stays as it is.
    let (doc, output) = cascade("p::first-letter{color:red;font-size:40px;float:left}", "<p>a</p>");
    let node = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "p")).unwrap();
    assert_eq!((output.styles[node].color, output.styles[node].font_size, output.styles[node].float), (Style::default().color, 16., FloatSide::None));
}

#[test]
fn rules_for_first_letters_cascade() {
    let color = |style: &str, body: &str| letter(style, body).color;
    for (style, wanted) in [
        ("p::first-letter{color:red}p::first-letter{color:lime}", 0x00ff00), ("p.a::first-letter{color:red}p::first-letter{color:lime}", 0xff0000),
        ("p::first-letter{color:red!important}p.a::first-letter{color:lime}", 0xff0000), ("@layer x{p.a::first-letter{color:red}}p::first-letter{color:lime}", 0x00ff00),
        ("@layer x{p::first-letter{color:red!important}}p::first-letter{color:lime!important}", 0xff0000), ("p{color:blue}p::first-letter{float:left}", 0x0000ff),
        ("p{color:blue}::first-letter{color:lime;color:nonsense}", 0x00ff00), ("p{--c:lime}p::first-letter{color:var(--c)}", 0x00ff00), ("p{--c:red}p::first-letter{--c:lime;color:var(--c)}", 0x00ff00),
        ("p{color:blue}p::first-letter{color:red;color:inherit}", 0x0000ff), ("p{color:blue}p::first-letter{color:red;all:initial}", Style::default().color), ("p{color:blue}p.a::first-letter{color:unset}p::first-letter{color:red}", 0x0000ff),
        ("p{color:blue}@layer x{p::first-letter{color:lime}}p::first-letter{color:revert-layer}", 0x00ff00), ("b{color:lime}p::first-letter{float:left}", 0x00ff00),
    ] { assert_eq!(color(style, "<p class=a><b>a</b></p>"), wanted, "{style}"); }
    assert!(letters("@media print{p::first-letter{color:red}}", "<p>a</p>").is_empty());
}

#[test]
fn a_first_letter_has_the_values_of_its_rules() {
    let style = letter("p{font-size:20px;line-height:30px;background:lime;margin:3px;text-indent:7px}p::first-letter{font:bold 3em/1.2 serif;margin:.5em 2px;padding:10%;border:1px solid;background:red;float:left;letter-spacing:1px;vertical-align:-2px;text-transform:uppercase;border-radius:3px;opacity:.5}", "<p>a</p>");
    assert_eq!((style.font_size, style.font_weight, style.background, style.float, style.display, style.opacity), (60., 700, Some(0xff0000), FloatSide::Left, Display::Block, 0.5));
    assert_eq!(Some(style.math.transform), TextTransform::read("uppercase"));
    assert_eq!(style.margin, [Length::Em(0.5), Length::Px(2.), Length::Em(0.5), Length::Px(2.)]);
    assert_eq!((style.padding[0].clone(), style.border_width[0].clone(), style.letter_spacing.clone(), style.border_radius[0].is_some()), (Length::Percent(10.), Length::Px(1.), Length::Px(1.), true));
    // What a letter does not take.
    let style = letter("p{white-space:pre}p::first-letter{position:absolute;display:none;width:10px;height:5px;transform:translate(3px);white-space:normal;text-align:right;direction:rtl;overflow:hidden;top:3px;z-index:3;cursor:help}", "<p>a</p>");
    assert_eq!((style.position, style.display, style.width.clone(), style.transform.is_none(), style.white_space), (Position::Static, Display::Inline, Length::Auto, true, WhiteSpace::Pre));
    // Inherited from the element around the letter, the rest is initial.
    let style = letter("b{font-size:30px;color:lime;background:red;padding:3px}p::first-letter{font-size:200%}", "<p><b>a</b></p>");
    assert_eq!((style.font_size, style.color, style.background, style.padding[0].clone()), (60., 0x00ff00, None, Length::Px(0.)));
}

/// The elements whose lines rules style, and the boxes of each.
fn lines(style: &str, body: &str) -> Vec<(String, Vec<Style>)> {
    let (doc, output) = cascade(style, body);
    output.computed_properties.first_lines().into_iter().flat_map(|found| &found.lines).map(|line| {
        (doc.attr(line.holder, "id").unwrap_or("").to_string(), line.boxes.iter().map(|style| Style::clone(style)).collect())
    }).collect()
}

#[test]
fn a_first_line_belongs_to_the_innermost_block() {
    let rule = "div::first-line{color:red}";
    for (body, wanted) in [
        ("<div id=a>b</div>", "a"), ("<div id=a><p id=b>c</p></div>", "b"), ("<div id=a> <!-- x --> <p id=b>c</p></div>", "b"), ("<div id=a>x<p id=b>c</p></div>", "a"), ("<div id=a><br>c</div>", "a"),
        ("<div id=a><img>c</div>", "a"), ("<div id=a><span style=display:inline-block>x</span></div>", "a"), ("<div id=a><span style=float:left>x</span><p id=b>c</p></div>", "b"),
        ("<div id=a><span><p id=b>c</p></span></div>", "b"), ("<div id=a style=display:inline-block>c</div>", "a"), ("<div id=a style=display:table-cell>c</div>", "a"), ("<div id=a><section style=display:contents><p id=b>c</p></section></div>", "b"),
        ("<div id=a style=white-space:pre> </div>", "a"),
    ] { assert_eq!(lines(rule, body).iter().map(|line| line.0.as_str()).collect::<Vec<_>>(), [wanted], "{body}"); }
    for body in ["<div></div>", "<div> </div>", "<div><p></p>c</div>", "<div style=display:flex>c</div>", "<div style=display:grid>c</div>", "<div style=display:inline>c</div>", "<div style=display:none>c</div>",
        "<div><p style=display:flex>c</p></div>", "<div><table><tr><td>c</table></div>", "<div><input style=display:block></div>"] { assert!(lines(rule, body).is_empty(), "{body}"); }
}

#[test]
fn a_first_line_has_the_values_of_the_cascade() {
    let own = |style: &str| { let mut found = lines(style, "<p class=c style='--y:7px'>abc</p>"); assert_eq!(found.len(), 1, "{style}"); found.remove(0).1.pop().unwrap() };
    assert_eq!(own("p::first-line{color:red}.c::first-line{color:blue}p:first-line{color:lime}").color, 0x0000ff);
    assert_eq!(own("p::first-line{color:red!important}.c::first-line{color:blue}").color, 0xff0000);
    assert_eq!(own("@layer a{.c::first-line{color:red}}p::first-line{color:blue}").color, 0x0000ff);
    assert_eq!(own("p{font-size:20px}p::first-line{font-size:150%;letter-spacing:.1em}").font_size, 30.);
    assert_eq!(own("p::first-line{letter-spacing:var(--y)}").letter_spacing, Length::Px(7.));
    // A line has no edges and no place of its own, and keeps its direction.
    for style in ["margin:9px;padding:9px;border:9px solid;float:left;position:absolute;display:block;width:9px;direction:rtl;writing-mode:vertical-rl;text-align:right;text-indent:9px;visibility:hidden", "all:initial", "all:unset", "all:inherit"] {
        let line = own(&format!("p{{margin:3px;padding:3px;border:3px solid;position:relative;width:99px}}p::first-line{{{style}}}"));
        assert!(line.margin.iter().chain(&line.padding).all(|edge| *edge == Length::Px(0.)) && !line.border_solid.contains(&true), "{style}");
        assert_eq!((line.display, line.position, line.float, line.width == Length::Auto, line.spacing_rtl, line.writing.mode.vertical(), line.visible), (Display::Inline, Position::Static, FloatSide::None, true, false, false, true), "{style}");
        assert_eq!((line.align, line.text_indent.length.clone()), (Align::Left, Length::Px(0.)), "{style}");
    }
}

#[test]
fn what_is_on_a_first_line_inherits_from_it() {
    let (doc, output) = cascade("div::first-line{color:red;font-size:30px;background:lime;text-decoration:underline}b{font-size:2em;--z:1}i{color:inherit;opacity:inherit}a{color:blue}em{float:left}",
        "<div>a<b>b<i>c</i></b><a>d</a><em>e</em><span style=display:inline-block>f<u>g</u></span><p>h</p>i</div>");
    let found = output.computed_properties.first_lines().unwrap();
    let style = |text: &str| {
        let node = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Text(own) if &**own == text)).unwrap();
        found.styles.get(&node).map(|style| (style.color, style.font_size, style.decoration.is_some(), style.opacity))
    };
    for (text, wanted) in [("a", Some((0xff0000, 30., false, 1.))), ("b", Some((0xff0000, 60., false, 1.))), ("c", Some((0xff0000, 60., false, 1.))), ("d", Some((0x0000ff, 30., false, 1.))),
        // A float is not on the line, and the block ends it.
        ("e", None), ("h", None), ("i", None)] { assert_eq!(style(text), wanted, "{text}"); }
    assert_eq!(style("f").map(|style| (style.0, style.1)), Some((0xff0000, 30.)));
    assert_eq!(output.styles.iter().filter(|style| style.color == 0xff0000).count(), 0);
}
