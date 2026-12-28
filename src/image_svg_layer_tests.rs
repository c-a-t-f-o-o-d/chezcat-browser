//! Cascade layers and the keywords of custom properties in SVG files.
use super::*;

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;
const LIME: u32 = 0xff00ff00;

fn decode(body: &str) -> ImageResult<Bitmap> {
    super::super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>{body}</svg>").as_bytes(), &|| Ok(()))
}
fn image(body: &str) -> Bitmap { decode(body).unwrap_or_else(|error| panic!("{error}: {body}")) }
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 { image.pixels[y * image.width + x] }

#[test]
fn layers_order_the_rules() {
    let fill = |sheet: &str| {
        let sheet = sheet.replace("RED", "#a{fill:red}").replace("BLUE", "#a{fill:blue}");
        pixel(&image(&format!("<style><![CDATA[{sheet}]]></style><rect id='a' class='k' width='40' height='20'/>")), 5, 5)
    };
    for (sheet, wanted) in [
        ("@layer base{BLUE}rect{fill:red}", RED), ("rect{fill:red}@layer base{BLUE}", RED), ("@layer a{RED}@layer b{rect{fill:blue}}", BLUE),
        ("@layer default,theme;@layer theme{RED}@layer default{BLUE}", RED), ("@layer a{@layer b{BLUE}rect{fill:red}}", RED),
        ("@layer a.b,c;@layer c{RED}@layer a{@layer b{BLUE}}", RED), ("@layer{RED}@layer{BLUE}", BLUE), (r"@layer \61,b;@layer b{RED}@layer a{BLUE}", RED),
        // Important declarations of the first layer win.
        ("@layer a{rect{fill:red!important}}@layer b{#a{fill:blue!important}}#a{fill:blue!important}", RED),
        ("@layer a{rect{fill:red!important;stroke:none}}#a{fill:blue}", RED), ("@layer a{#a{fill:blue}}rect{fill:red!important}", RED),
        // Conditions and rules with a mistake.
        ("@media print{@layer b;}@layer a,b;@layer b{RED}@layer a{BLUE}", RED), ("@media screen{@layer b;}@layer a,b;@layer a{RED}@layer b{BLUE}", RED),
        ("RED@layer inherit{#a{fill:blue!important}}", RED), ("RED@layer a,b{#a{fill:blue!important}}", RED), ("RED@layer 1;", RED),
    ] { assert_eq!(fill(sheet), wanted, "{sheet}"); }
    // The style attribute stays above the layers, and important rules above it.
    let own = |style: &str, sheet: &str| pixel(&image(&format!("<style>{sheet}</style><rect id='a' style='{style}' width='40' height='20'/>")), 5, 5);
    assert_eq!(own("fill:red", "@layer a{#a{fill:blue}}#a{fill:blue}"), RED);
    assert_eq!(own("fill:blue", "@layer a{#a{fill:red!important}}"), RED);
    assert_eq!(own("fill:red!important", "@layer a{#a{fill:blue!important}}"), RED);
    let deep = format!("{}#a{{fill:red}}{}", "@layer a{".repeat(20), "}".repeat(20));
    assert!(decode(&format!("<style>{deep}</style><rect id='a' width='40' height='20'/>")).is_err());
}

#[test]
fn variables_follow_keywords_from_var() {
    for (own, wanted) in [("--c:var(--none,inherit)", RED), ("--c:var(--none, Unset )", RED), ("--c:var(--none,initial)", LIME), ("--c:blue", BLUE)] {
        let image = image(&format!("<g style='--c:red'><rect style='{own};fill:var(--c,lime)' width='40' height='20'/></g>"));
        assert_eq!(pixel(&image, 5, 5), wanted, "{own}");
    }
}

#[test]
fn words_have_no_case_and_units_no_space() {
    let shape = "<path id='a' d='M0 0h40v20h-40zm10 5h20v10h-20z'";
    for (own, wanted) in [("fill-rule='EvenOdd'", 0), ("style='fill-rule:EVENODD'", 0), ("fill-rule='evenodd'", 0), ("fill-rule='odd'", RED)] {
        assert_eq!(pixel(&image(&format!("{shape} fill='RED' {own}/>")), 20, 10), wanted, "{own}");
    }
    let line = |width: &str| pixel(&image(&format!("<path d='M0 10h40' stroke='red' stroke-width='{width}'/>")), 5, 3);
    assert_eq!([line("16"), line("16px"), line("16PX"), line("16 px"), line(" 16px ")], [RED, RED, RED, 0, RED]);
}
