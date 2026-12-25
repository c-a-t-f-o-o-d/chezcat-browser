//! Exported documents in image mode. Expected pixels follow from the authored
//! geometry and the SVG 2 rules for documents without scripts or fetching.
use super::*;

const RED: u32 = 0xffff0000;

fn decode_source(source: &str) -> ImageResult<Bitmap> {
    super::decode(source.as_bytes(), &|| Ok(()))
}
fn source_image(source: &str) -> Bitmap {
    assert!(looks_like(source.as_bytes()), "{source}");
    decode_source(source).unwrap_or_else(|error| panic!("{error}: {source}"))
}
fn wrap(body: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'>{body}</svg>")
}
fn image(body: &str) -> Bitmap {
    source_image(&wrap(body))
}
fn error(source: &str) -> String {
    decode_source(source).expect_err(source)
}
/// Red pixel columns of one row.
fn row(image: &Bitmap, y: usize) -> Vec<usize> {
    (0..image.width).filter(|&x| image.pixels[y * image.width + x] == RED).collect()
}
fn span(from: usize, to: usize) -> Vec<usize> {
    (from..to).collect()
}
const LEFT: &str = "<rect width='10' height='10' fill='red'/>";
const RIGHT: &str = "<rect x='10' width='10' height='10' fill='red'/>";

#[test]
fn svg_document_types_and_internal_entities_expand() {
    let public = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
"#;
    assert_eq!(row(&source_image(&format!("{public}{}", wrap(LEFT))), 5), span(0, 10));
    let subset = r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.0//EN" "http://www.w3.org/TR/2001/REC-SVG-20010904/DTD/svg10.dtd" [
  <!ENTITY ns_svg "http://www.w3.org/2000/svg"> <!-- a > in a comment -->
  <!ENTITY color 'r&#101;d'> <!ENTITY color "blue"> <!ENTITY paint "fill:&color;">
  <!ENTITY % late "]>"> <!ELEMENT svg ANY> <!ATTLIST svg note CDATA "a > b">
  <?tool with ]> inside?>
]>
<svg xmlns="&ns_svg;" width="20" height="10"><rect width="10" height="10" style="&paint;"/></svg>"#;
    assert_eq!(row(&source_image(subset), 5), span(0, 10));
}

#[test]
fn svg_document_entities_stay_bounded_and_local() {
    let with = |subset: &str, body: &str| error(&format!("<!DOCTYPE svg [{subset}]>{}", wrap(body)));
    let mut laughs = String::from("<!ENTITY e0 'haha'>");
    for level in 1..12 {
        laughs.push_str(&format!("<!ENTITY e{level} '{}'>", format!("&e{};", level - 1).repeat(10)));
    }
    assert!(with(&laughs, "<title>&e11;</title>").contains("expansion"));
    assert!(with("<!ENTITY a '&b;'><!ENTITY b '&a;'>", "<title>&a;</title>").contains("cycle"));
    assert!(with("<!ENTITY a SYSTEM 'https://unrequested.invalid/a'>", "<title>&a;</title>").contains("never fetched"));
    assert!(with("<!ENTITY a '&#60;rect/>'>", "&a;").contains("markup"));
    assert!(with("", "<title>&missing;</title>").contains("character references"));
    // An unused external entity has no effect and is never requested.
    assert_eq!(row(&source_image(&format!("<!DOCTYPE svg [<!ENTITY a SYSTEM 'https://unrequested.invalid/a'>]>{}", wrap(LEFT))), 5), span(0, 10));
    for broken in ["<!DOCTYPE svg", "<!DOCTYPE svg [<!ENTITY a 'b'>", "<!DOCTYPE svg [<!ENTITY a 'b>]><svg/>", "<!DOCTYPE svg><!DOCTYPE svg><svg/>", "<svg><!DOCTYPE svg></svg>"] {
        assert!(!error(broken).is_empty());
    }
}

#[test]
fn svg_document_processing_instructions_and_encodings() {
    let styled = format!("<?xml version='1.0' encoding='iso-8859-1'?><?xml-stylesheet href='https://unrequested.invalid/x.css'?>{}<?end?>", wrap(&format!("<?inner a>b?>{LEFT}")));
    assert_eq!(row(&source_image(&styled), 5), span(0, 10));
    assert!(error("<?xml version='1.0' encoding='utf-16'?><svg/>").contains("UTF-8"));
    assert!(error("<?xml version='1.0' encoding='iso-8859-1'?><svg><title>\u{e9}</title></svg>").contains("UTF-8"));
    assert!(error("<svg><?xml version='1.0'?></svg>").contains("processing"));
}

#[test]
fn svg_document_namespaces_select_svg_elements() {
    let editor = format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:sodipodi='urn:s' xmlns:rdf='urn:r' width='20' height='10'><sodipodi:namedview pagecolor='#fff'><sodipodi:rect width='20' height='10'/><rect width='20' height='10' fill='red'/></sodipodi:namedview><metadata><rdf:RDF about=''>text &amp; more</rdf:RDF></metadata>{LEFT}</svg>");
    assert_eq!(row(&source_image(&editor), 5), span(0, 10));
    let prefixed = "<s:svg xmlns:s='http://www.w3.org/2000/svg' xmlns:l='http://www.w3.org/1999/xlink' width='20' height='10'><s:defs><s:rect id='r' width='10' height='10' fill='red'/></s:defs><s:use l:href='#r' x='10'/><rect width='5' height='10' fill='red'/></s:svg>";
    assert_eq!(row(&source_image(prefixed), 5), span(10, 20));
    // A default namespace only covers its own subtree.
    let scoped = image(&format!("<g xmlns='urn:other'><rect width='20' height='10' fill='red'/><g xmlns='http://www.w3.org/2000/svg'>{LEFT}</g></g>{RIGHT}"));
    assert_eq!(row(&scoped, 5), span(10, 20));
    assert!(error("<svg xmlns='urn:other'/>").contains("namespace"));
    assert!(error("<x:svg xmlns:x='urn:other'/>").contains("namespace"));
    assert!(error("<svg xmlns:p='urn:p'><p:a></p:b></svg>").contains("Mismatched"));
}

#[test]
fn svg_document_scripts_animation_and_unknown_elements_do_not_render() {
    let body = format!("<script href='https://unrequested.invalid/x.js'>throw 1 &lt; 2</script><script><![CDATA[for(;;){{}}]]></script><view id='v'/><font><glyph d='M0 0'/></font><unknown><rect width='20' height='10' fill='red'/></unknown><g onclick='x()' onload='y()'>{LEFT}</g>");
    assert_eq!(row(&image(&body), 5), span(0, 10));
    // Animated elements keep their base values.
    let animated = "<rect width='10' height='10' fill='red'><animate attributeName='x' from='0' to='10' dur='1s' fill='freeze'/><animateTransform attributeName='transform' type='rotate' values='0;360' dur='2s'/><set attributeName='fill' to='blue'/></rect>";
    assert_eq!(row(&image(animated), 5), span(0, 10));
    let clipped = format!("<clipPath id='c'><rect width='10' height='10'/><animate attributeName='x'/><title>t</title></clipPath><g clip-path='url(#c)'>{LEFT}{RIGHT}</g>");
    assert_eq!(row(&image(&clipped), 5), span(0, 10));
}

#[test]
fn svg_document_external_images_and_uses_are_not_requested() {
    let body = format!("<image href='https://unrequested.invalid/a.png' width='20' height='10'/><image width='4' height='4'/><use href='https://unrequested.invalid/a.svg#b'/><use href='other.svg#b'/>{LEFT}");
    assert_eq!(row(&image(&body), 5), span(0, 10));
}

#[test]
fn svg_document_switch_selects_the_first_supported_child() {
    let pick = |children: &str| row(&image(&format!("<switch>{children}</switch>")), 5);
    assert_eq!(pick(&format!("<title>t</title>{LEFT}{RIGHT}")), span(0, 10));
    assert_eq!(pick(&format!("<foreignObject width='20' height='10' requiredExtensions='urn:private'/>{RIGHT}")), span(10, 20));
    assert_eq!(pick(&format!("<foreignObject width='20' height='10'><p xmlns='http://www.w3.org/1999/xhtml' style='margin:0;width:7px;height:10px;background:red'/></foreignObject>{RIGHT}")), span(0, 7));
    let language = |value: &str| pick(&format!("<g systemLanguage='{value}'>{LEFT}</g>{RIGHT}"));
    assert_eq!([language("de"), language("de, en-GB"), language("EN"), language("")], [span(10, 20), span(0, 10), span(0, 10), span(10, 20)]);
    assert_eq!(pick("<g systemLanguage='fr'/>"), []);
    let (html, math) = ("http://www.w3.org/1999/xhtml", "http://www.w3.org/1998/Math/MathML");
    for (value, shown) in [(html.to_string(), true), (math.into(), true), (format!(" {math}\n{html} "), true), (format!("{html} urn:x"), false),
        (format!("{html},{math}"), false), (html.to_uppercase(), false), (" ".into(), false), (String::new(), false)] {
        assert_eq!(pick(&format!("<g requiredExtensions='{value}'>{LEFT}</g>{RIGHT}")), if shown { span(0, 10) } else { span(10, 20) }, "{value:?}");
    }
    // The conditions also apply outside a switch and to object boxes.
    let alone = image(&format!("<g requiredExtensions='urn:x'>{LEFT}</g><g systemLanguage='fr'>{LEFT}</g>{RIGHT}"));
    assert_eq!(row(&alone, 5), span(10, 20));
    let boxed = image("<linearGradient id='g'><stop offset='.5' stop-color='red'/><stop offset='.5' stop-color='blue'/></linearGradient><clipPath id='c' clipPathUnits='objectBoundingBox'><rect width='.5' height='1'/></clipPath><g clip-path='url(#c)'><switch><rect width='20' height='10' fill='red'/><rect width='4' height='10'/></switch></g>");
    assert_eq!(row(&boxed, 5), span(0, 10));
    assert_eq!(row(&image("<foreignObject width='20' height='10'/>"), 5), []);
}

#[test]
fn svg_document_paths_render_up_to_an_error() {
    let path = |d: &str| row(&image(&format!("<path d='{d}' fill='red'/>")), 5);
    assert_eq!(path("M0 0H10V10H0Z"), span(0, 10));
    for tail in [" X", " L 5", " L 5 oops", " C 1 1 2 2", " 7", " A 1 1 0 2 0 5 5", "Z", " M 3"] {
        assert_eq!(path(&format!("M0 0H10V10H0Z{tail}")), span(0, 10), "{tail}");
    }
    // The valid segments before the error stay.
    assert_eq!(path("M0 0H10V10H0 L nope 3 M10 0H20V10H10Z"), span(0, 10));
    for empty in ["", "none", "L10 10", "10 10", "M"] {
        assert_eq!(path(empty), [], "{empty}");
    }
    assert_eq!(row(&image("<polygon points='0,0 10,0 10,10 0,10 7' fill='red'/>"), 5), span(0, 10));
    assert_eq!(row(&image("<polygon points='0,0 10,0 10,10 0,10 x 20,0' fill='red'/>"), 5), span(0, 10));
    // Resource limits still refuse the image.
    assert!(error(&wrap("<path d='M0 0H100000000'/>")).contains("coordinate"));
}

#[test]
fn svg_document_invalid_attributes_use_their_defaults() {
    for transform in ["rotate(", "translate(5", "spin(4)", "translate(1 2 3)", "scale(x)", "none"] {
        assert_eq!(row(&image(&format!("<g transform='{transform}'>{LEFT}</g>")), 5), span(0, 10), "{transform}");
    }
    let fitted = |attrs: &str| row(&source_image(&format!("<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10' {attrs}><rect width='10' height='10' fill='red'/></svg>")), 5);
    assert_eq!(fitted("viewBox='0 0 bad'"), span(0, 10));
    assert_eq!(fitted("viewBox='0 0 10'"), span(0, 10));
    assert_eq!(fitted("viewBox='0 0 10 10'"), span(5, 15));
    assert_eq!(fitted("viewBox='0 0 10 10' preserveAspectRatio='sideways'"), span(5, 15));
    assert_eq!(fitted("viewBox='0 0 10 10' preserveAspectRatio='xMinYMin zoom'"), span(5, 15));
    let line = image("<line x1='bogus' y1='5' x2='10' y2='5' stroke='red' stroke-width='4'/>");
    assert_eq!(row(&line, 5), span(0, 10));
    let style = image("<rect width='10' height='10' style='broken; fill:red; opacity:.5 !later;'/>");
    assert_eq!(row(&style, 5), span(0, 10));
    assert!(error(&wrap("<line x1='2lh' x2='4' stroke='red'/>")).contains("unit"));
}
