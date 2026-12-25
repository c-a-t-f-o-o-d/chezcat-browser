use super::*;

/// The value that counts for each face of several style sheets.
fn shown(sheets: &[&str]) -> Vec<Display> {
    let (mut faces, mut displays) = (Vec::new(), Vec::new());
    for (owner, source) in sheets.iter().enumerate() {
        faces.extend(font_faces(source).into_iter().map(|face| (owner, face)));
        read(source, StylesheetLimits::default(), None, &mut displays);
    }
    apply(&mut faces, &displays);
    faces.iter().map(|(_, face)| face.shown()).collect()
}

const ONE: &str = "@font-face{font-family:One;src:url(a.ttf)}";

#[test]
fn a_family_gives_its_faces_a_value() {
    use Display::*;
    for (rule, expected) in [
        ("@font-feature-values One{font-display:swap}", Swap),
        ("@FONT-FEATURE-VALUES 'one' { font-display : Optional ; }", Optional),
        ("@font-feature-values\"One\"{font-display:block}", Block),
        ("@font-feature-values/**/Two , One/**/{/*;*/font-display:/**/fallback}", Fallback),
        ("@font-feature-values One{font-display:swap;font-display:later}", Swap),
        ("@font-feature-values One{font-display:swap}@font-feature-values One{font-display:block}", Block),
        ("@font-feature-values One{font-display:swap}@font-feature-values One{@styleset{nice:1}}", Swap),
        // Blocks of names stand beside the value and have their own words.
        ("@font-feature-values One{@styleset{nice:1;font-display:block}font-display:swap}", Swap),
        ("@font-feature-values One{font-display:swap;@swash{a:1;font-display:block}@annotation{b:2}}", Swap),
        ("@layer base{@font-feature-values One{font-display:swap}}", Swap),
        ("@font-feature-values Two{font-display:swap}", Auto),
        ("@font-feature-values One{font-display:later}", Auto),
        ("@font-feature-values One{font-display:swap!important}", Auto),
        ("@font-feature-values{font-display:swap}", Auto),
        ("@font-feature-values One Two{font-display:swap}", Auto),
        ("@font-feature-values One,,Two{font-display:swap}", Auto),
        ("@media not all{@font-feature-values One{font-display:swap}}", Auto),
        ("@font-feature-value One{font-display:swap}", Auto),
    ] {
        assert_eq!(shown(&[&format!("{rule}{ONE}")]), [expected], "{rule}");
        // The rule can come later, and in another sheet.
        assert_eq!(shown(&[ONE, rule]), [expected], "{rule}");
    }
}

#[test]
fn the_value_of_a_face_counts_before_that_of_its_family() {
    use Display::*;
    let faces = "@font-face{font-family:One;src:url(a.ttf);font-display:block}@font-face{font-family:One;src:url(b.ttf);font-display:auto}
        @font-face{font-family:One;src:url(c.ttf);font-display:later}@font-face{font-family:Two;src:url(d.ttf)}";
    assert_eq!(shown(&[faces, "@font-feature-values One{font-display:swap}"]), [Block, Auto, Swap, Auto]);
}

#[test]
fn pages_read_the_value_of_a_family() {
    let doc = crate::html::parse(&format!("<style>{ONE}</style><style>@font-feature-values One{{font-display:optional}}</style><p>A"));
    let faces = sheet_faces(&doc, &HashMap::new(), None);
    assert_eq!(faces.iter().map(|(_, face)| (face.display, face.shown())).collect::<Vec<_>>(), [(Display::Auto, Display::Optional)]);
}
