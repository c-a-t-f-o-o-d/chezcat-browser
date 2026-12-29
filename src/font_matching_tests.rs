use super::*;

fn extent(widths: (u16, u16), slants: Slants, weights: (u16, u16)) -> Extent { Extent { weights, widths, slants } }

/// The place in the list of the face that the text gets.
fn best(wanted: Wanted, faces: &[Extent]) -> usize { (0..faces.len()).min_by_key(|&at| faces[at].rank(&wanted)).unwrap() }

/// Take away the best face again and again.
fn order(wanted: Wanted, faces: &[Extent]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..faces.len()).collect();
    let mut found = Vec::new();
    while !left.is_empty() {
        let at = best(wanted, &left.iter().map(|&at| faces[at]).collect::<Vec<_>>());
        found.push(left.remove(at));
    }
    found
}

#[test]
fn widths_up_to_the_usual_one_look_for_narrower_faces_first() {
    let faces: Vec<Extent> = [500, 750, 1000, 1250, 2000].iter().map(|&width| extent((width, width), Slants::Oblique(0, 0), (400, 400))).collect();
    let wanted = |width| Wanted { width, ..Wanted::new(400, false) };
    for (width, expected) in [(1000, [2, 1, 0, 3, 4]), (875, [1, 0, 2, 3, 4]), (400, [0, 1, 2, 3, 4]), (1125, [3, 4, 2, 1, 0]), (3000, [4, 3, 2, 1, 0]), (1250, [3, 4, 2, 1, 0])] {
        assert_eq!(order(wanted(width), &faces), expected, "{width}");
    }
    let ranges = [extent((500, 900), Slants::Oblique(0, 0), (400, 400)), extent((1100, 1500), Slants::Oblique(0, 0), (400, 400))];
    assert_eq!([1000, 1100, 1010, 850, 5000].map(|width| best(wanted(width), &ranges)), [0, 1, 1, 0, 1]);
    assert_eq!(ranges[1].nearest(&wanted(1000)).width, 1100);
}

#[test]
fn slants_are_looked_up_in_the_order_of_the_specification() {
    let slants = [Slants::Oblique(0, 0), Slants::Italic, Slants::Oblique(50, 80), Slants::Oblique(120, 120), Slants::Oblique(200, 300), Slants::Oblique(-150, -150), Slants::Oblique(-60, -50)];
    let faces = slants.map(|slants| extent((1000, 1000), slants, (400, 400)));
    for (slant, expected) in [
        (Slant::UPRIGHT, [0, 2, 3, 4, 1, 6, 5]),
        (Slant::Italic, [1, 3, 4, 2, 0, 6, 5]),
        (Slant::Oblique(140), [4, 3, 2, 1, 0, 6, 5]),
        (Slant::Oblique(120), [3, 4, 2, 1, 0, 6, 5]),
        (Slant::Oblique(100), [2, 3, 4, 1, 0, 6, 5]),
        (Slant::Oblique(40), [2, 3, 4, 1, 0, 6, 5]),
        (Slant::Oblique(-140), [5, 6, 0, 2, 3, 4, 1]),
        (Slant::Oblique(-55), [6, 5, 0, 2, 3, 4, 1]),
    ] {
        assert_eq!(order(Wanted { slant, ..Wanted::new(400, false) }, &faces), expected, "{slant:?}");
    }
}

#[test]
fn weights_prefer_the_side_that_they_are_on() {
    let faces: Vec<Extent> = [100, 300, 450, 500, 600, 900].iter().map(|&weight| Extent::new(weight, false)).collect();
    for (weight, expected) in [(400, [2, 3, 1, 0, 4, 5]), (470, [3, 2, 1, 0, 4, 5]), (500, [3, 2, 1, 0, 4, 5]), (350, [1, 0, 2, 3, 4, 5]), (550, [4, 5, 3, 2, 1, 0]), (900, [5, 4, 3, 2, 1, 0])] {
        assert_eq!(order(Wanted::new(weight, false), &faces), expected, "{weight}");
    }
    let ranges = [Extent { weights: (100, 300), ..Extent::new(400, false) }, Extent { weights: (510, 900), ..Extent::new(400, false) }];
    assert_eq!([400, 505, 700].map(|weight| best(Wanted::new(weight, false), &ranges)), [0, 1, 1]);
}

#[test]
fn width_comes_before_slant_and_slant_before_weight() {
    let upright = Slants::Oblique(0, 0);
    let faces = [extent((1000, 1000), upright, (900, 900)), extent((750, 750), Slants::Italic, (400, 400)), extent((1000, 1000), Slants::Italic, (100, 100)), extent((1000, 1000), upright, (400, 700))];
    let wanted = |width, italic, weight| Wanted { width, ..Wanted::new(weight, italic) };
    for (wanted, expected) in [(wanted(1000, false, 400), 3), (wanted(1000, true, 400), 2), (wanted(750, false, 900), 1), (wanted(1000, false, 800), 0), (wanted(600, false, 400), 1)] {
        assert_eq!(best(wanted, &faces), expected, "{wanted:?}");
    }
}

#[test]
fn a_face_with_ranges_gives_its_nearest_place() {
    let face = extent((750, 1000), Slants::Oblique(-50, 100), (300, 700));
    let wanted = Wanted { weight: 900, width: 500, slant: Slant::Oblique(200), ..Wanted::new(900, false) };
    assert_eq!(face.nearest(&wanted), Place { weight: 700, width: 750, slant: Slant::Oblique(100) });
    let slant = |slants, slant| Extent { slants, ..face }.nearest(&Wanted { slant, ..wanted }).slant;
    assert_eq!(slant(Slants::Oblique(0, 200), Slant::Italic), Slant::Oblique(110));
    assert_eq!(slant(Slants::Oblique(150, 200), Slant::Italic), Slant::Oblique(150));
    assert_eq!(slant(Slants::Oblique(0, 80), Slant::Italic), Slant::Oblique(80));
    assert_eq!(slant(Slants::Oblique(-80, -20), Slant::Italic), Slant::Oblique(-20));
    assert_eq!(slant(Slants::Italic, Slant::Oblique(50)), Slant::Italic);
    assert!(face.valid());
    for wrong in [Extent { weights: (0, 400), ..face }, Extent { weights: (500, 400), ..face }, Extent { weights: (400, 1001), ..face }, Extent { widths: (900, 800), ..face },
        Extent { slants: Slants::Oblique(10, 0), ..face }, Extent { slants: Slants::Oblique(-901, 0), ..face }, Extent { slants: Slants::Oblique(0, 901), ..face }] {
        assert!(!wrong.valid(), "{wrong:?}");
    }
}

#[test]
fn missing_faces_are_made_only_when_the_style_allows_it() {
    let wanted = |slant, style| Wanted { slant, synthesis: Synthesis { weight: true, style }, ..Wanted::new(400, false) };
    let (auto, none, oblique) = (SlantSynthesis::Auto, SlantSynthesis::None, SlantSynthesis::ObliqueOnly);
    for (slant, style, face, expected) in [
        (Slant::Italic, auto, Slant::UPRIGHT, 0.2), (Slant::Italic, none, Slant::UPRIGHT, 0.0), (Slant::Italic, oblique, Slant::UPRIGHT, 0.0),
        (Slant::Oblique(450), oblique, Slant::UPRIGHT, 1.0), (Slant::Oblique(-450), auto, Slant::UPRIGHT, -1.0), (Slant::Oblique(900), auto, Slant::UPRIGHT, 1.0),
        (Slant::Oblique(140), none, Slant::UPRIGHT, 0.0), (Slant::UPRIGHT, auto, Slant::UPRIGHT, 0.0),
        // A face with a slant of its own is not slanted again.
        (Slant::Italic, auto, Slant::Italic, 0.0), (Slant::Oblique(300), auto, Slant::Oblique(100), 0.0), (Slant::Oblique(300), auto, Slant::Italic, 0.0),
    ] {
        assert!((wanted(slant, style).shear(face) - expected).abs() < 1e-6, "{slant:?} {style:?} {face:?}");
    }
    let mut bold = Wanted::new(700, false);
    assert!(bold.embolden(400) && bold.embolden(599) && !bold.embolden(600) && !Wanted::new(599, false).embolden(400));
    bold.synthesis.weight = false;
    assert!(!bold.embolden(400));
}

/// The register is the only list of system fonts, and no font is in the source.
#[test]
fn every_system_font_is_in_the_register_once() {
    let mut names = Vec::new();
    let mut files = Vec::new();
    for family in SYSTEM {
        names.extend(family.aliases.iter().chain([&family.name]).map(|name| name.to_ascii_lowercase()));
        assert!(!family.files[0].is_empty(), "{}", family.name);
        for file in family.files.iter().filter(|file| !file.is_empty()) {
            assert!(!file.contains(['/', '\\', ':']) && !file.starts_with('.') && file.ends_with(".ttf"), "{file}");
            files.push(file.to_ascii_lowercase());
        }
    }
    for list in [&mut names, &mut files] {
        let count = list.len();
        list.sort();
        list.dedup();
        assert_eq!(list.len(), count);
    }
    // Every kind that must have a font has one. That for formulas is found apart.
    for kind in [Generic::Serif, Generic::SansSerif, Generic::Monospace, Generic::SystemUi, Generic::Cursive, Generic::Fantasy] { assert!(generic(kind).is_some(), "{kind:?}"); }
    for kind in [Generic::Math, Generic::UiRounded, Generic::Fangsong, Generic::Kai, Generic::KhmerMul, Generic::Nastaliq] { assert!(generic(kind).is_none(), "{kind:?}"); }
}
