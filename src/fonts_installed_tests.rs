//! The installed fonts and their generations, on a system with a catalog.
use super::*;

fn load(search: &Search, before: Option<&Installed>) -> Installed { Installed::load(search, before) }
fn listed() -> Search { Search::new(false) }
fn named() -> Search { Search { catalog: None } }

/// Whether two generations have the very same fonts in memory, by place.
fn shared(a: &Installed, b: &Installed) -> Vec<bool> {
    assert_eq!(a.faces.len(), b.faces.len());
    a.faces.iter().zip(&b.faces).map(|(a, b)| Arc::ptr_eq(&a.1.1, &b.1.1)).collect()
}

#[test]
fn the_catalog_gives_the_register_and_nothing_else() {
    let own = load(&listed(), None);
    let files: Vec<(usize, usize)> = matching::SYSTEM.iter().enumerate().flat_map(|(at, family)| (0..4).filter(|&style| !family.files[style].is_empty()).map(move |style| (at, style))).collect();
    assert_eq!(own.faces.iter().map(|face| face.0).collect::<Vec<_>>(), files);
    assert!(own.faces.iter().all(|face| matches!(face.1.0, Origin::Listed(_))));
    for ((family, style), (_, face)) in &own.faces {
        assert_eq!((face.family.as_str(), face.extent), (matching::SYSTEM[*family].name, Extent::new([400, 700][style % 2], *style >= 2)));
    }
    // The same fonts as by the names of the files.
    let files = load(&named(), None);
    assert!(files.faces.iter().all(|face| matches!(face.1.0, Origin::Named(..))) && files.faces.len() == own.faces.len());
    for (a, b) in own.faces.iter().zip(&files.faces) {
        let widths = |face: &Face| ['a', 'W', '1', '\u{e9}', '\u{416}'].map(|character| face.font.advance(face.font.glyph_index(character), 1000.0));
        assert_eq!((a.0, widths(&a.1.1)), (b.0, widths(&b.1.1)));
    }
    // The formulas have their font from a collection, both ways.
    let [a, b] = [&own, &files].map(|own| own.math().unwrap());
    assert!(a.font.math_data().is_some() && a.font.glyph_index('\u{2211}') != 0);
    assert_eq!(a.font.glyph_index('\u{2211}'), b.font.glyph_index('\u{2211}'));
    assert!(own.emoji().unwrap().supports('\u{1f600}') && !own.has('\u{1f600}') && own.has('A'));
}

#[test]
fn installed_families_outside_the_register_stay_unknown() {
    let search = listed();
    // Windows has these fonts, and the catalog knows them.
    for name in ["Cambria", "Segoe UI Symbol", "Segoe UI Emoji", "Cambria Math"] {
        assert!(search.catalog.as_ref().unwrap().find(name, 400, false).is_some(), "{name}");
    }
    let book = Book::system();
    for name in ["Cambria", "Segoe UI Symbol", "Segoe UI Emoji", "Cambria Math", "Arial Narrow", "Segoe UI Variable"] { assert!(book.local(name).is_none(), "{name}"); }
    // No description of a book tells where a font comes from.
    let text = format!("{:?}", load(&search, None).faces.iter().map(|face| &face.1.0).collect::<Vec<_>>());
    assert!(text.starts_with("[Listed(Key), Listed(Key)") && !text.to_lowercase().contains("fonts") && !text.contains(".ttf"));
}

#[test]
fn a_new_generation_shares_the_fonts_that_stayed() {
    let first = load(&listed(), None);
    first.math();
    let same = load(&Search::new(true), Some(&first));
    assert!(same.same(&first) && shared(&same, &first).iter().all(|shared| *shared));
    // A font that was read late is not read again.
    assert!(Arc::ptr_eq(&same.math().unwrap(), &first.math().unwrap()));

    // One font has come, and another one has a different file now.
    let mut before = load(&listed(), Some(&first));
    before.faces.remove(5);
    before.faces[2].1.0 = Origin::Named(1, None);
    let next = load(&listed(), Some(&before));
    assert!(!next.same(&before) && next.same(&first));
    let changed: Vec<usize> = shared(&next, &first).iter().enumerate().filter(|shared| !shared.1).map(|shared| shared.0).collect();
    assert_eq!(changed, [2, 5]);
    // The earlier generation keeps what it had.
    assert!(before.faces[2].1.1.supports('A') && Arc::ptr_eq(&before.faces[2].1.1, &first.faces[2].1.1));
}

#[test]
fn a_generation_is_replaced_as_a_whole_and_only_by_other_fonts() {
    let generation = Generation::default();
    let first = newest(&generation);
    assert!(Arc::ptr_eq(&first, &newest(&generation)));
    assert!(!renew(&generation, &Search::new(true)) && Arc::ptr_eq(&first, &newest(&generation)));
    // Without the catalog the fonts have other origins.
    assert!(renew(&generation, &named()));
    let second = newest(&generation);
    assert!(!Arc::ptr_eq(&first, &second) && shared(&first, &second).iter().all(|shared| !shared));
    assert!(first.faces.iter().all(|face| face.1.1.supports('A')));
}

#[test]
fn a_font_that_cannot_be_read_now_leaves_the_known_one() {
    let search = listed();
    let known = (Origin::Named(1, None), "known");
    let font = |search: &Search, family: &str, file: &str, known: Option<&(Origin, &'static str)>, reads: bool| {
        search.font(family, (400, false), file, known, |_, _| reads.then_some("read")).map(|font| font.1)
    };
    assert_eq!(font(&search, "Arial", "arial.ttf", Some(&known), true), Some("read"));
    assert_eq!([Some(&known), None].map(|known| font(&search, "Arial", "arial.ttf", known, false)), [Some("known"), None]);
    // A file that Windows lists and that has gone, and one that has never been.
    assert_eq!(font(&search, "Arial", "no-such-file.ttf", Some(&known), false), Some("known"));
    assert_eq!(font(&search, "No such family", "no-such-file.ttf", Some(&known), true), None);
    // The name of the file helps where the catalog does not.
    assert_eq!([font(&search, "No such family", "arial.ttf", None, true), font(&named(), "Arial", "arial.ttf", None, true)], [Some("read"); 2]);
}

#[test]
fn a_book_follows_the_system_unless_it_has_more() {
    let same = |a: &Book, b: &Book| a.same_faces(b) && Arc::ptr_eq(a.system.as_ref().unwrap(), b.system.as_ref().unwrap());
    let mut book = Book::earlier_system();
    let before = book.clone();
    assert!(!same(&book, &Book::system()));
    book.follow_system();
    assert!(same(&book, &Book::system()) && !same(&before, &book));
    // Text that is on a page keeps its fonts.
    assert!(before.select(&["Arial".into()], 400, false).unwrap().supports('A') && before.math().is_some());
    let mut more = before.clone();
    more.add("Own".into(), 400, false, before.faces[0].font.clone()).unwrap();
    let count = more.len();
    more.follow_system();
    assert_eq!(more.len(), count);
    let mut empty = Book::empty();
    empty.follow_system();
    assert_eq!(empty.len(), 0);
}

#[test]
fn many_notices_of_changes_look_again_without_a_new_set() {
    let before = system();
    for _ in 0..50 { follow_changes(); }
    std::thread::sleep(std::time::Duration::from_millis(50));
    follow_changes();
    assert!(Arc::ptr_eq(&before, &system()));
}

#[test]
fn every_changed_bit_and_every_length_is_other_contents() {
    use std::collections::HashSet;
    // Bytes without a pattern, the same in every run.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut data: Vec<u8> = (0..257).map(|_| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state as u8 }).collect();
    let mut seen = HashSet::from([contents(&data)]);
    assert!(!seen.insert(contents(&data.clone())));
    for at in 0..data.len() * 8 {
        data[at / 8] ^= 1 << (at % 8);
        assert!(seen.insert(contents(&data)), "bit {at}");
        data[at / 8] ^= 1 << (at % 8);
    }
    let zeros: HashSet<u64> = (0..300).map(|count| contents(&vec![0; count])).collect();
    assert_eq!(zeros.len(), 300);
}
