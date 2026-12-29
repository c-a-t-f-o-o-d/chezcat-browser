use super::*;
use crate::fonts::{Extent, Slants, Wanted};

fn face(text: &str) -> FontFace { font_faces(&format!("@font-face{{font-family:A;{text}}}")).remove(0) }

/// The addresses that are left. Names of installed fonts have an equals sign.
fn left(text: &str) -> Vec<String> {
    face(&format!("src:{text}")).sources.into_iter().filter_map(|source| match source {
        FontSource::Local(name) => Some(format!("={name}")),
        FontSource::Url { url } => Some(url),
        FontSource::Unusable(_) => None,
    }).collect()
}

#[test]
fn every_source_counts_for_itself() {
    for (text, expected) in [
        // Something that cannot be read stands before, between and behind.
        ("url(a.ttf), nonsense, url(b.ttf)", &["a.ttf", "b.ttf"][..]), ("url(), url(b.ttf)", &["b.ttf"]),
        ("url(a b.ttf), url(c.ttf)", &["c.ttf"]), ("url(a.ttf)), url(b.ttf)", &["b.ttf"]), ("url(a.ttf),, url(b.ttf),", &["a.ttf", "b.ttf"]), ("url(a.ttf) url(b.ttf), url(c.ttf)", &["c.ttf"]),
        ("url(a.ttf) format(), url(b.ttf)", &["b.ttf"]), ("url(a.ttf) format(woff woff2), url(b.ttf)", &["b.ttf"]), ("src(\"a.ttf\"), url(b.ttf)", &["b.ttf"]),
        ("url(a.ttf) tech(), url(b.ttf)", &["b.ttf"]), ("url(a.ttf) other(woff), url(b.ttf)", &["b.ttf"]), ("url(a.ttf) woff, url(b.ttf)", &["b.ttf"]),
        // Names of installed fonts.
        ("local(One Font), local(\"Two, Fonts\"), local('serif')", &["=One Font", "=Two, Fonts", "=serif"]),
        ("local(inherit), local(serif), local(Sans-Serif), local(), local(a, b), local(a) format(woff), local(1a), url(b.ttf)", &["b.ttf"]),
        // Commas and brackets inside of addresses and strings divide nothing.
        ("url('a,b.ttf'), url(\"c).ttf\"), URL(d\\,e.ttf)", &["a,b.ttf", "c).ttf", "d,e.ttf"]),
        ("url(data:font/ttf;base64,AAAA), url(b.ttf)", &["data:font/ttf;base64,AAAA", "b.ttf"]),
    ] {
        assert_eq!(left(text), expected, "{text}");
    }
    // The list has no limit of its own.
    let many: Vec<String> = (0..300).map(|index| format!("url({index}.ttf)")).collect();
    assert_eq!(left(&many.join(",")).len(), 300);
    assert_eq!(left(&format!("url({}), url(b.ttf)", "a".repeat(3000))), ["b.ttf"]);
}

#[test]
fn only_formats_and_technologies_that_can_be_read_are_left() {
    let reads = |hint: &str| match left(&format!("url(a.ttf) {hint}, url(b.ttf)")).len() { 2 => true, 1 => false, _ => unreachable!() };
    for hint in ["", "format(woff2)", "format( WOFF )", "format(truetype)", "format(opentype)", "format(collection)", "format(\"woff2\")", "format('Woff')", "format('truetype')",
        "format(\"opentype\")", "format('collection')", "format('woff2-variations')", "format('woff-variations')", "format('truetype-variations')", "format('opentype-variations')",
        "tech(variations)", "tech( Variations , variations )", "tech(features-opentype)", "tech(color-COLRv0)", "tech(color-colrv1)", "tech(color-SVG, color-sbix, color-CBDT)", "format(woff2) tech(variations)", "format('woff2')tech(variations)", "format(woff2) /* a */ tech(variations)"] {
        assert!(reads(hint), "{hint}");
    }
    for hint in ["format(svg)", "format(embedded-opentype)", "format('svg')", "format('embedded-opentype')", "format('zebra')", "format(zebra)", "format(woff2-variations)", "format('woff2 ')",
        "tech(palettes)", "tech(color-COLRv1, palettes)", "tech(features-graphite)", "tech(variations, incremental)", "tech(features-aat)", "tech(zebra)", "format(woff2) tech(palettes)",
        // Each at most once, and the format first.
        "tech(variations) format(woff2)", "format(woff2) format(woff2)", "tech(variations) tech(variations)", "format(woff2) tech(variations) x"] {
        assert!(!reads(hint), "{hint}");
    }
}

#[test]
fn a_list_without_a_source_leaves_the_one_before() {
    let old = face("src:url(a.ttf);src:url(b.eot) format('embedded-opentype'), nonsense;");
    assert_eq!(old.sources, [FontSource::Url { url: "a.ttf".into() }]);
    assert!(old.error.is_none());
    // The usual form for browsers that know only the first one.
    let usual = face("src:url(a.eot);src:url('a.eot?#iefix') format('embedded-opentype'), url(a.woff) format('woff'), url('a.svg#a') format('svg')");
    assert_eq!(usual.sources, [FontSource::Unusable("src format(embedded-opentype) is not implemented".into()), FontSource::Url { url: "a.woff".into() },
        FontSource::Unusable("src format(svg) is not implemented".into())]);
    let none = face("src:url(b.eot) format('embedded-opentype'), nonsense");
    assert_eq!(none.error.as_deref(), Some("Font-face requires a family and a supported src list; src format(embedded-opentype) is not implemented; src has a malformed entry: nonsense"));
}

#[test]
fn a_descriptor_that_is_not_valid_leaves_the_others_alone() {
    let all = "src:url(a.ttf);font-weight:600;font-style:italic;font-width:75%;unicode-range:U+41-5A;font-display:swap;ascent-override:80%";
    let expected = face(all);
    assert_eq!((expected.extent(), &expected.ranges[..]), (Extent { weights: (600, 600), widths: (750, 750), slants: Slants::Italic }, &[(0x41, 0x5a)][..]));
    for more in ["font-weight:bolder", "font-weight:0", "font-weight:100 200 300", "font-weight:inherit", "font-style:oblique 100deg", "font-style:nonsense", "font-width:-1%", "font-stretch:wide",
        "unicode-range:U+110000", "unicode-range:U+5A-41", "unicode-range:U+41, nonsense", "unicode-range:", "unicode-range:U+4?1", "unicode-range:U+1234567", "unicode-range:U+41,",
        "font-display:nonsense", "ascent-override:-1%", "font-family:a, b", "font-family:", "font-family:1a", "src:nonsense", "src:", "nonsense:1", "font-weight:700!important"] {
        assert_eq!(face(&format!("{all};{more}")), expected, "{more}");
    }
    for (text, expected) in [("U+26", (0x26, 0x26)), ("u+0-7F", (0, 0x7f)), ("U+4??", (0x400, 0x4ff)), ("U+??", (0, 0xff)), ("U+10????", (0x100000, 0x10ffff)), ("U+0-10FFFF", (0, 0x10ffff))] {
        assert_eq!(face(&format!("src:url(a.ttf);unicode-range:{text}")).ranges, [expected], "{text}");
    }
    let many: Vec<String> = (0..1000).map(|index| format!("U+{:X}", 0x4e00 + 2 * index)).collect();
    assert_eq!(face(&format!("src:url(a.ttf);unicode-range:{}", many.join(", "))).ranges.len(), 1000);
    // A face needs a family and a source.
    assert!(font_faces("@font-face{src:url(a.ttf)}@font-face{font-family:A}@font-face{font-family:a,b;src:url(a.ttf)}").iter().all(|face| face.error.is_some()));
}

/// The number that a relative weight becomes decides about the face, whichever
/// weights the family has.
/// https://www.w3.org/TR/css-fonts-4/#relative-weights
#[test]
fn a_relative_weight_chooses_a_face_by_its_number() {
    let family = [100, 300, 500, 600, 900];
    let chosen = |wanted: Wanted| family[(0..family.len()).min_by_key(|&at| Extent::new(family[at], false).rank(&wanted)).unwrap()];
    for (parent, relative, weight, expected) in [
        // 400 looks at 500 first, 700 upwards, and 100 is there.
        (300, "bolder", 400, 500), (400, "bolder", 700, 900), (600, "bolder", 900, 900), (950, "bolder", 950, 900),
        (500, "lighter", 100, 100), (600, "lighter", 400, 500), (800, "lighter", 700, 900), (50, "lighter", 50, 100),
    ] {
        let doc = crate::html::parse(&format!("<div style='font-weight:{parent}'><p id=a style='font-weight:{relative}'>A<i id=b>B</i></p></div>"));
        let styles = compute(&doc, &HashMap::new());
        for id in ["a", "b"] {
            let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
            assert_eq!(styles[node].font_weight, weight, "{parent} {relative} {id}");
            let wanted = Wanted { slant: Wanted::new(400, false).slant, ..styles[node].wanted_font() };
            assert_eq!(chosen(wanted), expected, "{parent} {relative} {id}");
        }
    }
}

#[test]
fn unicode_ranges_bound_each_endpoint_and_keep_surrogates_inside_the_descriptor() {
    let read = |value: &str| face(&format!("src:url(local.ttf);unicode-range:U+31;unicode-range:{value}")).ranges;
    for invalid in ["U+0000041", "U+0??????", "U+00004??", "U+41-000005A", "U+E000-DFFF"] {
        assert_eq!(read(invalid), [(0x31, 0x31)], "{invalid}");
    }
    assert_eq!(read("U+D7FF-E000, U+00D8??"), [(0xd7ff, 0xe000), (0xd800, 0xd8ff)]);
    assert_eq!(read("U+0-10FFFF"), [(0, 0x10ffff)]);
}
