//! Style sheets, custom properties and CSS transforms inside SVG images.
//! Expected pixels follow from the authored rules and geometry.
use super::*;

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;
const LIME: u32 = 0xff00ff00;

fn decode(body: &str) -> ImageResult<Bitmap> {
    super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>{body}</svg>").as_bytes(), &|| Ok(()))
}
fn image(body: &str) -> Bitmap {
    decode(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
/// Which of the four 10-pixel columns a selector turns red.
fn selected(selector: &str) -> [bool; 4] {
    let img = image(&format!(
        "<style>rect{{fill:blue}} {selector}{{fill:red}}</style><g id='one' class='row first' data-kind='Alpha beta'><rect id='a' class='tile big' width='10' height='20'/><title>t</title><rect x='10' width='10' height='20' data-n='x-1'/></g><g class='row'><g><rect class='tile' x='20' width='10' height='20'/></g><rect x='30' width='10' height='20' data-n='x'/></g>"
    ));
    [5, 15, 25, 35].map(|x| match pixel(&img, x, 10) {
        RED => true,
        BLUE => false,
        other => panic!("{selector}: {other:08x}"),
    })
}
const NONE: [bool; 4] = [false; 4];

#[test]
fn svg_stylesheet_selectors_follow_structure() {
    for (selector, expected) in [
        ("g rect", [true; 4]),
        (".row > rect", [true, true, false, true]),
        ("g>g>rect.tile", [false, false, true, false]),
        (".row g .tile", [false, false, true, false]),
        ("g.row.first rect", [true, true, false, false]),
        ("rect + rect", NONE),
        ("title + rect", [false, true, false, false]),
        ("rect ~ rect", [false, true, false, false]),
        ("g + rect", [false, false, false, true]),
        ("#one ~ .row rect", [false, false, true, true]),
        ("*|rect.tile, #a", [true, false, true, false]),
        ("g > *", [true; 4]),
        // The type selector of the base rule is more specific.
        ("*", NONE),
        ("RECT", NONE),
        ("Rect.big", NONE),
        ("#\\61", [true, false, false, false]),
        (".row/**/ > /* x */ #a", [true, false, false, false]),
    ] {
        assert_eq!(selected(selector), expected, "{selector}");
    }
}

#[test]
fn svg_stylesheet_selectors_match_attributes_and_pseudo_classes() {
    for (selector, expected) in [
        ("[data-n]", [false, true, false, true]),
        ("rect[data-n='x']", [false, false, false, true]),
        ("[data-n|=x]", [false, true, false, true]),
        ("[data-n^=x-]", [false, true, false, false]),
        ("[data-n$='1']", [false, true, false, false]),
        ("[data-kind~=beta] rect", [true, true, false, false]),
        ("[data-kind*=\"pha b\"] rect", [true, true, false, false]),
        ("[data-kind^=alpha i] rect", [true, true, false, false]),
        ("[data-kind^=alpha] rect", NONE),
        ("[data-n^='']", NONE),
        (":root > g > rect", [true, true, false, true]),
        ("rect:first-child", [true, false, true, false]),
        ("rect:last-child", [false, true, true, true]),
        ("rect:only-child", [false, false, true, false]),
        ("rect:nth-child(3)", [false, true, false, false]),
        ("rect:nth-child( 2n + 1 )", [true, true, true, false]),
        ("rect:nth-of-type(even)", [false, true, false, false]),
        ("rect:nth-last-of-type(-n+1)", [false, true, true, true]),
        ("rect:not(.tile)", [false, true, false, true]),
        ("rect:not(.big, [data-n])", [false, false, true, false]),
        ("rect:is(#a, :unknown, [data-n=x])", [true, false, false, true]),
        ("g:where(.first) rect", [true, true, false, false]),
        ("rect:empty", [true; 4]),
        ("rect:hover, g:focus rect, rect:active", NONE),
        ("rect:not(:user-valid, :user-invalid, :autofill, :-webkit-autofill)", [true; 4]),
        ("rect::before, .tile:after", NONE),
    ] {
        assert_eq!(selected(selector), expected, "{selector}");
    }
}

#[test]
fn svg_stylesheet_specificity_orders_the_cascade() {
    let fill = |css: &str, attrs: &str| pixel(&image(&format!("<style>{css}</style><g><rect id='a' class='b' width='10' height='10' {attrs}/></g>")), 5, 5);
    assert_eq!(fill("g > .b{fill:red} .b{fill:blue}", ""), RED);
    assert_eq!(fill(".b{fill:blue} .b{fill:red}", ""), RED);
    assert_eq!(fill("#a{fill:red} g rect.b[id]:first-child{fill:blue}", ""), RED);
    assert_eq!(fill(":where(#a){fill:blue} rect{fill:red}", ""), RED);
    assert_eq!(fill(":is(#a, x){fill:red} .b{fill:blue}", ""), RED);
    assert_eq!(fill("rect{fill:red}", "fill='blue'"), RED);
    assert_eq!(fill("rect{fill:red !important}", "style='fill:blue'"), RED);
    assert_eq!(fill("rect{fill:blue}", "style='fill:red'"), RED);
}

#[test]
fn svg_stylesheet_recovers_from_invalid_rules() {
    let red = |css: &str| {
        let img = image(&format!("<style>{css}</style><rect class='a' width='10' height='10' fill='blue'/>"));
        assert_eq!(pixel(&img, 5, 5), RED, "{css}");
    };
    for css in [
        ".a{fill:red} .a, :unknown{fill:blue}",
        ".a{fill:red} .a >{fill:blue} > .a{fill:blue} .a..b{fill:blue} .1{fill:blue}",
        "junk; .a{fill:blue} .a{fill:red}",
        ".a{fill:red; fill:nonsense; broken; :x; }",
        ".a{fill:red",
        "/* { */ .a{/*;*/fill:red/*}*/}",
        "&lt;!-- .a{fill:red} --&gt;",
        ".a{background:url('a;b}c'); fill:red}",
        "@import url('https://unrequested.invalid/a.css'); .a{fill:red}",
        "@charset 'utf-8'; @namespace svg url(http://www.w3.org/2000/svg); .a{fill:red}",
        "@font-face{font-family:x;src:url(https://unrequested.invalid/x.woff)} .a{fill:red}",
        "@keyframes spin{from{fill:blue} to{fill:blue}} .a{fill:red; animation:spin 1s infinite}",
        "@unknown (x) { .a{fill:blue} } .a{fill:red}",
    ] {
        red(css);
    }
    for css in [
        "@supports (fill:red){.a{fill:red}}",
        "@supports not (fill:nonsense){.a{fill:red}}",
        "@supports (fill:red) and (not (unknown:1)) and (--x:y){.a{fill:red}}",
        "@supports selector(g > .a) or (unknown:1){@media all{.a{fill:red}}}",
        "@supports (color-interpolation:linearRGB) and ((unknown:1) or (width:3px)){.a{fill:red}}",
        ".a{fill:red} @supports (fill:red) and (unknown:1){.a{fill:blue}}",
        ".a{fill:red} @supports selector(:has(a)) or font-tech(x){.a{fill:blue}}",
        ".a{fill:red} @supports (fill:red) and (fill:red) or (fill:red){.a{fill:blue}}",
        ".a{fill:red} @supports fill:red{.a{fill:blue}} @supports (fill){.a{fill:blue}} @supports {.a{fill:blue}}",
    ] {
        red(css);
    }
    // Selectors that are not implemented drop their rule only.
    red(".a{fill:red} g:has(.a) .a, .a:lang(en){fill:blue} svg|rect.a{fill:blue}");
    for css in [".a{fill:red; &amp; .b{fill:blue}}", "@container x{.a{fill:red}}"] {
        assert!(decode(&format!("<style>{css}</style>")).unwrap_err().contains("not implemented"), "{css}");
    }
}

#[test]
fn svg_stylesheet_media_uses_the_image_viewport() {
    let fill = |css: &str| pixel(&image(&format!("<style>.a{{fill:blue}} {css}</style><rect class='a' width='10' height='10'/>")), 5, 5);
    for query in ["screen", "all", "(min-width: 40px)", "(max-height: 20px) and (orientation: landscape)", "print, screen", "(prefers-color-scheme: light)", "not print"] {
        assert_eq!(fill(&format!("@media {query}{{.a{{fill:red}}}}")), RED, "{query}");
    }
    for query in ["print", "(min-width: 41px)", "(prefers-color-scheme: dark)", "(hover: hover)", "(unknown-feature)"] {
        assert_eq!(fill(&format!("@media {query}{{.a{{fill:red}}}}")), BLUE, "{query}");
    }
    assert_eq!(fill("@media screen{@media (min-width:1px){.a{fill:red}} .b{fill:lime}}"), RED);
    let relative = super::decode(b"<svg width='1em' viewBox='0 0 2 1'><style>@media (width: 16px) and (height: 8px){rect{fill:red}}</style><rect width='2' height='1'/></svg>", &|| Ok(())).unwrap();
    assert_eq!((relative.width, relative.height, relative.pixels[0]), (16, 8, RED));
    let sheet = |attrs: &str| pixel(&image(&format!("<style {attrs}>rect{{fill:red}}</style><rect width='10' height='10' fill='blue'/>")), 5, 5);
    for (media, color) in [("(min-width: 40px)", RED), ("screen and (max-width: 39px)", BLUE), ("(min-width: 41px), (orientation: landscape)", RED), ("not (hover)", RED)] {
        assert_eq!(sheet(&format!("media='{media}'")), color, "{media}");
    }
    assert_eq!([sheet(""), sheet("type='text/css' media='screen'"), sheet("type=''"), sheet("media='print'"), sheet("type='text/x-less'")], [RED, RED, RED, BLUE, BLUE]);
}

#[test]
fn svg_stylesheet_custom_properties_inherit_and_fall_back() {
    let fill = |css: &str, attrs: &str| pixel(&image(&format!("<style>{css}</style><g class='g'><rect class='a' width='10' height='10' {attrs}/></g>")), 5, 5);
    assert_eq!(fill(":root{--main:red} .a{fill:var(--main)}", ""), RED);
    assert_eq!(fill(":root{--main:blue} .g{--main:red} .a{fill:var( --main )}", ""), RED);
    assert_eq!(fill(":root{--Main:red;--main:blue} .a{fill:var(--Main)}", ""), RED);
    assert_eq!(fill(".g{--a:var(--b);--b:red} .a{fill:var(--a)}", ""), RED);
    assert_eq!(fill(".a{fill:var(--none, red)}", ""), RED);
    assert_eq!(fill(".a{fill:var(--none, var(--other, rgb(255, 0, 0)))}", ""), RED);
    assert_eq!(fill(":root{--c:red}", "fill='var(--c)'"), RED);
    assert_eq!(fill(":root{--r:255} .a{fill:rgb(var(--r), 0, 0)}", ""), RED);
    // Invalid at computed time inherits and ignores lower declarations.
    assert_eq!(fill(".g{fill:red} .a{fill:blue} .a{fill:var(--none)}", ""), RED);
    assert_eq!(fill(".g{fill:red;--a:var(--b);--b:var(--a)} .a{fill:var(--a)}", ""), RED);
    assert_eq!(fill(".g{--a:red} .a{--a:initial;fill:var(--a,lime)}", ""), LIME);
    let mut bomb = String::from(".g{--v0:red;");
    for level in 1..40 {
        bomb.push_str(&format!("--v{level}:var(--v{0})var(--v{0});", level - 1));
    }
    assert_eq!(fill(&format!("{bomb}fill:red}} .a{{fill:var(--v39)}}"), ""), RED);
    let deep = format!("{}red{}", "var(--n,".repeat(5000), ")".repeat(5000));
    assert_eq!(fill(&format!(".g{{fill:red}} .a{{fill:{deep}}}"), ""), RED);
}

/// The red box of one 4 by 4 square at the origin with the given style.
fn placed(style: &str) -> Option<(usize, usize, usize, usize)> {
    let img = image(&format!("<rect width='4' height='4' fill='red' {style}/>"));
    let points: Vec<_> = (0..20).flat_map(|y| (0..40).map(move |x| (x, y))).filter(|&(x, y)| pixel(&img, x, y) == RED).collect();
    let x = |f: fn(usize, usize) -> usize| points.iter().map(|p| p.0).reduce(f);
    let y = |f: fn(usize, usize) -> usize| points.iter().map(|p| p.1).reduce(f);
    Some((x(usize::min)?, y(usize::min)?, x(usize::max)? + 1, y(usize::max)? + 1))
}

#[test]
fn svg_stylesheet_css_transforms_place_elements() {
    for (css, expected) in [
        ("transform:translate(10px, 6px)", (10, 6, 14, 10)),
        ("transform:translate(10px)", (10, 0, 14, 4)),
        ("transform:translateX(.5em) translateY(3px)", (8, 3, 12, 7)),
        // Percentages use the viewport unless the box is the shape.
        ("transform:translate(50%, 50%)", (20, 10, 24, 14)),
        ("transform:translate(100%, 200%);transform-box:fill-box", (4, 8, 8, 12)),
        ("transform:scale(2, 3)", (0, 0, 8, 12)),
        ("transform:scale(200%)", (0, 0, 8, 8)),
        ("transform:matrix(2,0,0,2,6,2)", (6, 2, 14, 10)),
        ("transform:rotate(90deg);transform-origin:10px 9px", (15, 0, 19, 3)),
        ("transform:translate3d(8px,2px,0) scale3d(2,2,1) translateZ(4px)", (8, 2, 16, 10)),
        ("transform:none", (0, 0, 4, 4)),
        ("transform:translate(8px) oops(3)", (0, 0, 4, 4)),
        ("transform:translate(8)", (0, 0, 4, 4)),
        ("transform:rotate(180deg);transform-origin:center", (36, 16, 40, 20)),
        ("transform:scale(2);transform-origin:center;transform-box:fill-box", (0, 0, 6, 6)),
        // The stroke is transparent and counts all the same.
        ("stroke:transparent;stroke-width:8;transform:translate(100%, 0);transform-box:stroke-box", (12, 0, 16, 4)),
        ("stroke:transparent;stroke-width:8;transform:translate(100%, 0);transform-box:border-box", (12, 0, 16, 4)),
        ("transform:translate(100%, 0);transform-box:stroke-box", (4, 0, 8, 4)),
    ] {
        assert_eq!(placed(&format!("style='{css}'")), Some(expected), "{css}");
    }
}

#[test]
fn svg_stylesheet_transform_origin_and_priority() {
    assert_eq!(placed("transform='translate(8 2)' style='transform:translate(2px,8px)'"), Some((2, 8, 6, 12)));
    assert_eq!(placed("transform='rotate(180)' transform-origin='5 6'"), Some((6, 8, 10, 12)));
    for origin in ["bottom left", "right 5px"] {
        assert_eq!(placed(&format!("transform='rotate(180)' transform-origin='{origin}'")), None, "{origin}");
    }
    assert_eq!(placed("transform='rotate(180)' style='transform-origin:50% 50%'"), Some((36, 16, 40, 20)));
    for css in ["rotateX(20deg)", "perspective(4px)", "matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1)"] {
        assert!(decode(&format!("<rect style='transform:{css}'/>")).unwrap_err().contains("not implemented"), "{css}");
    }
    // Object boxes, clips and references use the same placement.
    let clip = image("<style>.m{transform:translate(20px,0)}</style><clipPath id='c'><rect class='m' width='10' height='20'/></clipPath><rect width='40' height='20' fill='red' clip-path='url(#c)'/>");
    assert_eq!((pixel(&clip, 19, 5), pixel(&clip, 20, 5), pixel(&clip, 29, 5), pixel(&clip, 30, 5)), (0, RED, RED, 0));
    let boxed = image("<style>.m{transform:translate(20px,0)}</style><mask id='k' maskUnits='objectBoundingBox' x='0' y='0' width='1' height='1'><rect width='40' height='20' fill='white'/></mask><g mask='url(#k)'><rect width='10' height='20' fill='red'/><rect class='m' width='10' height='20' fill='red'/></g>");
    assert_eq!((pixel(&boxed, 29, 5), pixel(&boxed, 30, 5)), (RED, 0));
    // A cyclic box reference terminates.
    let cycle = image("<style>g{transform:rotate(0deg);transform-box:fill-box;transform-origin:center}</style><g id='a'><use href='#b'/></g><g id='b'><use href='#a'/></g><rect width='40' height='20' fill='red'/>");
    assert_eq!(pixel(&cycle, 5, 5), RED);
}

#[test]
fn svg_stylesheet_many_rules_stay_within_the_work_budget() {
    let rules: String = (0..1500).map(|n| format!(".c{n}{{fill:#{:06x}}}", n * 7)).collect();
    let shapes: String = (0..1500).map(|n| format!("<rect class='c{n}' x='{}' y='{}' width='1' height='1'/>", n % 40, n / 40 % 20)).collect();
    let img = image(&format!("<style>{rules}</style>{shapes}"));
    assert_eq!(pixel(&img, 5, 0), 0xff000000 | 805 * 7);
}

#[test]
fn svg_stylesheets_lose_no_more_than_the_part_with_a_mistake() {
    for (sheet, expected) in [
        ("rect{fill:blue;mask:url(a'b);fill:red}", RED),
        ("text{mask:url(a'b)}rect{fill:red}", RED),
        ("text{mask:url(//x/*.png)}rect{fill:red}", RED),
        ("text{mask:url(a{b)}rect{fill:red}", RED),
        ("&lt;!-- rect{fill:red} --&gt;", RED),
        ("rect{fill:red} } rect{fill:blue}", RED),
        ("rect{fill:red} a; rect{fill:blue}", RED),
        ("rect{fill:red} rect{width:[);fill:blue;]}", RED),
        ("@\\6d edia screen{rect{fill:red}}", RED),
        ("@import url(a;b); rect{fill:red}", RED),
        ("@media screen{text{fill:blue} } rect{fill:red}", RED),
        ("@media screen{a; rect{fill:red}", RED),
        ("rect{f\\69ll:r\\65 d}", RED),
        ("rect{fill:red!\\69mportant;fill:blue}", RED),
        ("rect{fill:red;fill:blue)}", RED),
        ("rect{fill:red;fill:blue !}", RED),
        ("rect{fill:red;content:'a\nb';stroke:none", RED),
        ("rect{fill:rgb(255 0 0", RED),
        ("rect{fill:red} rect{fill:rgb(0 0 255;}", RED),
    ] {
        let img = image(&format!("<style>{sheet}</style><rect width='40' height='20'/>"));
        assert_eq!(pixel(&img, 20, 10), expected, "{sheet}");
    }
    for (style, expected) in [("fill:red;mask:url(a'b);x:y", RED), ("fill:red;fill:blue;}fill:red", BLUE), ("fill:red;x{fill:blue}", RED), ("fill:url(a b);fill:red", RED)] {
        assert_eq!(pixel(&image(&format!("<rect width='40' height='20' style=\"{style}\"/>")), 20, 10), expected, "{style}");
    }
}
