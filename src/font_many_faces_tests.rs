//! Pages whose fonts come in hundreds of files, one for a part of the
//! characters each.
use super::*;

fn font() -> Arc<Font> { Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap()) }
fn rules(sheet: &str) -> Vec<FaceRule> {
    super::rules(&crate::css::faces_of([(1, sheet)].into_iter(), Default::default(), None), &HashMap::new(), &crate::navigation::Location::home())
}
fn url(face: &crate::css::FontFace) -> String {
    match &face.sources[0] { crate::css::FontSource::Url { url, .. } => url.clone(), source => panic!("{source:?}") }
}

#[test]
fn ranges_in_order_find_the_same_characters() {
    let mut random = 7u32;
    let mut next = |most: u32| { random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345); (random >> 8) % most };
    for _ in 0..200 {
        let ranges: Vec<(u32, u32)> = (0..next(9)).map(|_| { let start = next(300); (start, start + next(40)) }).collect();
        let sorted = merged(&ranges);
        assert!(sorted.windows(2).all(|pair| pair[0].1 + 1 < pair[1].0), "{sorted:?}");
        for code in 0..360 {
            let character = char::from_u32(code).unwrap();
            assert_eq!(within(&sorted, character), ranges.iter().any(|&(a, b)| (a..=b).contains(&code)), "{code} {ranges:?}");
        }
    }
    assert_eq!(merged(&[(5, 0x10ffff), (0, 4)]), [(0, 0x10ffff)]);
    assert!(within(&[(0x10ffff, 0x10ffff)], char::MAX) && !within(&[], 'a'));
    // Numbers behind the last character take no room, and are not all characters.
    let far = merged(&[(0x20_0000, 0x30_0000), (0x41, 0x41), (0x10_fff0, u32::MAX)]);
    assert_eq!(far, [(0x41, 0x41), (0x10_fff0, 0x11_0000)]);
    assert!(Reach::new([(0, far.as_slice())].into_iter()).blocks.len() < 8);
    assert_eq!(merged(&[(0x20_0000, 0x30_0000)]), [(0x11_0000, 0x11_0000)]);
}

#[test]
fn the_faces_of_a_family_are_found_by_character() {
    let mut random = 11u32;
    let mut next = |most: u32| { random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345); (random >> 8) % most };
    let faces: Vec<Vec<(u32, u32)>> = (0..60).map(|_| merged(&(0..next(6)).map(|_| {
        let start = next(0x11000);
        let most = [1, 8, 200, 5000, 0x110000][next(5) as usize];
        (start, (start + next(most)).min(0x10ffff))
    }).collect::<Vec<_>>())).collect();
    let reach = Reach::new(faces.iter().enumerate().map(|(index, ranges)| (index, ranges.as_slice())));
    assert!(reach.blocks.keys().all(|key| reach.sizes.contains(&key.0)));
    for code in (0..0x11200).chain([0x1f600, 0x10fffe, 0x10ffff]) {
        let Some(character) = char::from_u32(code) else { continue };
        let mut found: Vec<usize> = reach.near(character).filter(|&index| faces[index].is_empty() || within(&faces[index], character)).collect();
        found.sort_unstable();
        found.dedup();
        let expected: Vec<usize> = (0..faces.len()).filter(|&index| faces[index].is_empty() || faces[index].iter().any(|range| (range.0..=range.1).contains(&code))).collect();
        assert_eq!(found, expected, "{code:x}");
    }
    // Faces with a few letters each are not in the way of the others.
    let faces: Vec<[(u32, u32); 1]> = (0..1000).map(|index| [(0x4e00 + index, 0x4e00 + index)]).collect();
    let reach = Reach::new(faces.iter().enumerate().map(|(index, ranges)| (index, ranges.as_slice())));
    assert_eq!(reach.near('\u{4e05}').collect::<Vec<_>>(), [5]);
}

#[test]
fn a_page_uses_more_than_a_thousand_faces_of_its_sheet() {
    // The letters come last, after the former limits of 64, 128 and 1024.
    let mut sheet: String = (0..1500).map(|at| format!("@font-face{{font-family:F;src:url(f{at});unicode-range:U+{:x}-{:x}}}", 0x4e00 + 8 * at, 0x4e07 + 8 * at)).collect();
    sheet.push_str("@font-face{font-family:F;src:url(first);unicode-range:U+41}@font-face{font-family:F;src:url(last);unicode-range:U+56,U+41}@font-face{font-family:F;font-weight:700;src:url(bold);unicode-range:U+41-5A}");
    let mut book = Book::empty();
    assert!(book.replan(rules(&sheet)));
    assert_eq!(book.page_fonts.states().count(), 1503);
    let families = ["F".to_owned()];
    let asked = |book: &Book, weight, text: &str| { book.want(&families, &Wanted::new(weight, false), text); book.page_fonts.take_wanted() };
    let names = |orders: &[Order]| orders.iter().map(|order| url(&order.face)).collect::<Vec<_>>();
    let orders = asked(&book, 400, "AV");
    assert_eq!(names(&orders), ["last"]);
    let last = font();
    book.settle(&orders[0], last.clone()).unwrap();
    assert!(Arc::ptr_eq(&book.resolve(&families, 400, false, 'A').unwrap().font, &last) && book.resolve(&families, 400, false, 'B').is_none());
    let orders = asked(&book, 700, "A");
    assert_eq!(names(&orders), ["bold"]);
    let bold = font();
    book.settle(&orders[0], bold.clone()).unwrap();
    assert!(Arc::ptr_eq(&book.resolve(&families, 700, false, 'A').unwrap().font, &bold) && Arc::ptr_eq(&book.resolve(&families, 400, false, 'V').unwrap().font, &last));
    assert_eq!(names(&asked(&book, 400, "\u{4e00}\u{4e07}\u{4e08}\u{7ce0}")), ["f0", "f1", "f1500"][..2]);
    assert_eq!(names(&asked(&book, 400, "\u{7cdf}")), ["f1499"]);
}

#[test]
fn unpacked_fonts_of_a_page_have_a_limit() {
    let mut book = Book::empty();
    let face = crate::css::font_faces("@font-face{font-family:F;src:url(a)}").remove(0);
    let shared = font();
    for _ in 0..30 { book.add_page_font(&face, &shared).unwrap(); }
    // Faces that share a font take its room once.
    assert_eq!(book.unpacked_bytes(), shared.size());
    book.add_page_font(&face, &font()).unwrap();
    assert_eq!(book.unpacked_bytes(), 2 * shared.size());
    for _ in 31..MAX_WEB_FACES { book.add_page_font(&face, &shared).unwrap(); }
    assert!(book.add_page_font(&face, &shared).unwrap_err().contains("1024"));
}

#[test]
fn kept_pictures_give_their_room_back() {
    let face = Face::of_page("F".into(), Extent::new(400, false), font(), Vec::new(), FontSettings::default());
    for size in 1..=200 { face.glyph(2, size as f32).unwrap(); }
    let kept = |face: &Face| { let cache = face.cache.lock().unwrap(); (cache.bytes, cache.images.values().map(|image| image.as_ref().map_or(0, |image| image.coverage.len())).sum::<usize>()) };
    let (counted, real) = kept(&face);
    assert!(counted == real && counted > OWN_CACHE_BYTES, "{counted} {real}");
    face.cache.lock().unwrap().clear();
    assert_eq!(kept(&face), (0, 0));
    assert_eq!(face.glyph(2, 20.0).unwrap().coverage, face.glyph(2, 20.0).unwrap().coverage);
}
