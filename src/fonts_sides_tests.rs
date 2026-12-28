//! Books of fonts on their way between a page and its window.
use super::*;
use crate::font::tests::{fixture_font, fixture_font_with, variable_fixture};
use crate::wire::Wire;
use std::collections::HashSet;

impl Face {
    /// Every place that this face changes while text is drawn with it.
    fn test_caches(&self, found: &mut HashSet<usize>) {
        found.insert(std::ptr::from_ref(self) as usize);
        found.extend(self.font.test_caches());
        let instances = self.instances.lock().unwrap();
        for face in instances.iter().filter_map(|instance| instance.1.as_ref()).chain(self.uncolored.get()) { face.test_caches(found); }
    }
}

impl PageFonts {
    fn test_caches(&self, found: &mut HashSet<usize>) {
        found.insert(Arc::as_ptr(&self.0.unseen) as usize);
        for face in &self.0.faces {
            found.extend([Arc::as_ptr(&face.progress) as usize, Arc::as_ptr(&face.since) as usize, Arc::as_ptr(&face.asked) as usize]);
            if let Some(font) = &face.font { font.face().unwrap().test_caches(found); }
        }
        for family in &self.0.families { found.extend([Arc::as_ptr(&family.reach) as usize, Arc::as_ptr(&family.lowest) as usize]); }
    }
}

impl Book {
    /// Every place that a text changes when it uses this book.
    pub(crate) fn test_caches(&self) -> HashSet<usize> {
        let mut found = HashSet::new();
        self.page_fonts.test_caches(&mut found);
        self.faces.iter().for_each(|face| face.test_caches(&mut found));
        if let Some(own) = &self.system {
            found.insert(Arc::as_ptr(own) as usize);
            let late = [&own.math, &own.emoji].into_iter().map(|font| &font.face).chain(own.on_use.0.iter().map(|font| &font.face));
            late.filter_map(|face| face.get()?.as_ref()).for_each(|face| face.test_caches(&mut found));
        }
        found
    }

    /// Which objects stand for the faces.
    pub(crate) fn test_faces(&self) -> Vec<usize> { self.faces.iter().map(|face| Arc::as_ptr(face) as usize).collect() }

    /// Where the data of the fonts is, by family.
    pub(crate) fn test_files(&self) -> Vec<(String, usize)> { self.faces.iter().map(|face| (face.family.clone(), face.font.file())).collect() }
}

fn plan(faces: &str) -> Vec<FaceRule> {
    crate::css::font_faces(faces).into_iter()
        .map(|face| FaceRule { owner: 1, inline: true, layer: usize::MAX, face: Arc::new(face), base: None }).collect()
}

/// A window with a font of every kind that drawing leaves something behind in.
fn window() -> Book {
    let fonts = [
        ("Fitted", crate::font::fitted_bars()),
        ("Documents", fixture_font_with(&[], crate::font::one_document())),
        ("Pictures", crate::font::pictures_only(true)),
        ("Axis", variable_fixture()),
        ("Plain", fixture_font()),
    ];
    let mut book = Book::system();
    let rules: String = fonts.iter().map(|font| format!("@font-face{{font-family:{};font-weight:100 900;src:url({})}}", font.0, font.0)).collect();
    assert!(book.replan(plan(&rules)));
    for (family, data) in fonts {
        book.want(&[family.to_owned()], &Wanted::new(400, false), "A");
        let orders = book.page_fonts.take_wanted();
        assert_eq!(orders.len(), 1, "{family}");
        book.settle(&orders[0], Arc::new(Font::parse(&data).unwrap())).unwrap();
    }
    book
}

type Drawing = Vec<(usize, i32, Vec<u8>, Option<(usize, i32, Vec<u32>)>, [f32; 2])>;

/// Draw with every font of the page, at two sizes and weights.
fn draw(book: &Book) -> Drawing {
    let mut drawn = Drawing::new();
    for family in ["Fitted", "Documents", "Pictures", "Axis", "Plain", "Arial"] {
        for (weight, size) in [(400, 16.0), (700, 31.0)] {
            let face = book.find(&[family.to_owned()], &Wanted::new(weight, false), None).unwrap();
            assert_eq!(face.family, family);
            for glyph in 1..5 {
                let image = face.glyph(glyph, size).unwrap();
                let color = face.color_glyph(glyph, size, 0x123456).map(|image| (image.width, image.top, image.pixels.clone()));
                let metrics = face.metrics(size);
                drawn.push((image.width, image.top, image.coverage.clone(), color, [metrics.ascent, face.font.advance(glyph, size)]));
            }
        }
    }
    drawn
}

/// The page of this window, on its own thread, and what it has drawn first.
fn page_of(window: &Book) -> (Book, Drawing) {
    let sent = window.sent();
    std::thread::spawn(move || {
        let page = sent.open(None);
        let unused = |face: &Arc<Face>| face.cache.lock().unwrap().bytes == 0 && face.instances.lock().unwrap().is_empty();
        assert!(page.faces.iter().all(unused));
        let drawn = draw(&page);
        (page, drawn)
    }).join().unwrap()
}

#[test]
fn a_window_and_its_page_leave_nothing_in_the_same_place() {
    let window = window();
    let drawn = draw(&window);
    let before = window.test_caches();
    // The page gets the fonts after the window has drawn with them.
    let (page, same) = page_of(&window);
    assert!(same == drawn && before.is_disjoint(&page.test_caches()));
    // And nothing has come together while both were drawing.
    assert!(draw(&window) == drawn);
    assert!(window.test_caches().is_disjoint(&page.test_caches()));
    // Each font is in memory once.
    assert_eq!(window.test_files(), page.test_files());
    assert!(window.same_faces(&page) && page.same_faces(&window));
}

#[test]
fn nobody_draws_with_what_crosses() {
    let window = window();
    let sent = window.sent();
    let page = sent.open(None);
    let mut own = window.test_caches();
    own.extend(page.test_caches());
    draw(&window);
    draw(&page);
    // A face of the page crosses as its font and what its rule says.
    for face in sent.page_fonts.0.faces.iter().map(|face| &face.font.as_ref().unwrap().sealed) {
        assert!(face.test_caches().iter().all(|cache| !own.contains(cache)));
    }
    let faces: Vec<&Arc<Face>> = sent.installed.iter().flat_map(|own| &own.0.faces).map(|face| &face.1.1).collect();
    assert!(sent.page_fonts.0.faces.len() == 5 && !faces.is_empty());
    for face in faces {
        let mut found = HashSet::new();
        face.test_caches(&mut found);
        assert!(found.is_disjoint(&own), "{}", face.family);
        assert!(face.cache.lock().unwrap().bytes == 0 && face.instances.lock().unwrap().is_empty() && face.uncolored.get().is_none(), "{}", face.family);
    }
}

#[test]
fn both_sides_keep_their_faces_from_message_to_message() {
    let mut window = window();
    let same = |a: &Book, b: &Book| a.faces.len() == b.faces.len() && a.faces.iter().zip(&b.faces).all(|(a, b)| Arc::ptr_eq(a, b));
    let mut page = window.sent().open(None);
    draw(&page);
    let (first, mine) = (page.clone(), window.clone());
    for _ in 0..3 {
        page = window.sent().open(Some(&page.page_fonts));
        assert!(same(&page, &first) && Arc::ptr_eq(page.system.as_ref().unwrap(), first.system.as_ref().unwrap()));
        // The families know which faces have a character, and need not look again.
        let reach = |book: &Book| book.page_fonts.0.families.iter().map(|family| Arc::as_ptr(&family.reach) as usize).collect::<Vec<_>>();
        assert_eq!(reach(&page), reach(&first));
        // The answer of the page changes no face of the window.
        let mut answer = page.page_fonts.apart();
        answer.link(&window.page_fonts);
        assert!(!window.adopt(&answer) && same(&window, &mine));
    }
    // A script of the page gives one face other descriptors.
    let state = page.page_fonts.states().nth(4).unwrap();
    let changed = crate::css::FontFace { family: "Other".into(), ..(*state.face).clone() };
    page.page_fonts.describe(state.id, changed);
    let mut answer = page.page_fonts.apart();
    answer.link(&window.page_fonts);
    assert!(window.adopt(&answer));
    let faces = |book: &Book| book.page_fonts.0.faces.iter().map(|face| face.font.as_ref().unwrap().face().unwrap().clone()).collect::<Vec<_>>();
    let (theirs, ours, before) = (faces(&page), faces(&window), faces(&mine));
    assert!(theirs.iter().zip(&ours).all(|(theirs, ours)| !Arc::ptr_eq(theirs, ours) && theirs.is(ours)));
    // The other faces of the window are the ones that it had.
    assert_eq!(ours.iter().filter(|face| before.iter().any(|known| Arc::ptr_eq(known, face))).count(), 4);
}

#[test]
fn faces_that_share_a_font_still_share_it_on_the_other_side() {
    let mut window = Book::empty();
    let font = Arc::new(Font::parse(&fixture_font()).unwrap());
    for family in ["One", "Two"] { window.add(family.into(), 400, false, font.clone()).unwrap(); }
    let page = window.sent().open(None);
    assert_eq!(page.len(), 2);
    assert!(Arc::ptr_eq(&page.faces[0].font, &page.faces[1].font) && !Arc::ptr_eq(&page.faces[0].font, &font));
    // The same font again, while the page has it.
    assert!(Arc::ptr_eq(&window.sent().open(None).faces[0].font, &page.faces[0].font));
}

#[test]
fn each_thread_has_its_own_installed_fonts() {
    let use_all = || {
        let book = Book::system();
        let read = |character| book.find(&["Arial".to_owned()], &Wanted::new(400, false), Some(character)).map(|face| (face.family.clone(), face.font.file()));
        let files = [read('A'), read('\u{1f600}'), read('\u{4e2d}'), read('\u{ac00}'), book.math().map(|face| (face.family.clone(), face.font.file()))];
        assert!(Arc::ptr_eq(book.system.as_ref().unwrap(), Book::system().system.as_ref().unwrap()));
        // The book goes along, so that no address is used twice.
        (book.test_caches(), files, book)
    };
    let own = use_all();
    let others: Vec<_> = [(); 3].map(|()| std::thread::spawn(use_all)).into_iter().map(|thread| thread.join().unwrap()).collect();
    for (at, other) in others.iter().enumerate() {
        assert!(own.0.is_disjoint(&other.0), "{at}");
        assert!(others[..at].iter().all(|before| before.0.is_disjoint(&other.0)), "{at}");
        // Fonts that text needed late are in memory once, too.
        assert_eq!(own.1, other.1, "{at}");
    }
}

#[test]
fn a_thread_lets_go_of_fonts_that_nothing_uses() {
    let generation = Sealed::of(Installed::load(&Search::new(false), None));
    let next = Sealed::of(Installed::load(&Search { catalog: None }, None));
    let first = Arc::downgrade(&generation.here());
    // The last ones stay for the next text, and those in use as long as they are.
    let used = generation.here();
    assert!(first.upgrade().is_some_and(|first| Arc::ptr_eq(&first, &used)));
    let second = next.here();
    assert!(Arc::ptr_eq(&generation.here(), &used));
    drop((used, second));
    Sealed::of(Installed::none()).here();
    assert!(first.upgrade().is_none());
}

/// Text falls back when a message brings a font that cannot be read.
#[test]
fn a_damaged_font_is_like_none() {
    let window = window();
    let mut bytes = crate::wire::Output::new();
    window.sent().write(&mut bytes);
    let file = variable_fixture();
    let at = bytes.windows(file.len()).position(|part| part == file).unwrap();
    // The number of its tables.
    bytes[at + 4..at + 6].fill(0xff);
    let page = SentBook::read(&mut crate::wire::Input::new(&bytes)).unwrap().open(None);
    assert_eq!(page.len() + 1, window.len());
    let family = |name: &str| page.find(&[name.to_owned(), "Arial".to_owned()], &Wanted::new(400, false), Some('A')).unwrap().family.clone();
    assert_eq!([family("Axis"), family("Plain")], ["Arial", "Plain"]);
}

#[test]
fn a_book_of_fonts_survives_as_bytes() {
    let mut pick = crate::wire::Pick::default();
    for _ in 0..20 { crate::wire::check(&SentBook::any(&mut pick), SentBook::write, SentBook::read); }
    let window = window();
    let side = crate::loader::numbered::Side::new();
    let page = super::bytes::crossed(side, &window, None);
    let (mut own, mut other) = (HashSet::new(), HashSet::new());
    window.page_fonts.test_caches(&mut own);
    page.page_fonts.test_caches(&mut other);
    assert!(own.is_disjoint(&other) && draw(&page) == draw(&window));
    // Each side gets the fonts back that it had, and nothing looks changed.
    assert!(super::bytes::crossed(side, &window, Some(&page.page_fonts)).faces.iter().zip(&page.faces).all(|(one, two)| Arc::ptr_eq(one, two)));
    let home = super::bytes::crossed(side, &page, Some(&window.page_fonts));
    assert!(home.same_faces(&window) && window.same_faces(&home) && home.test_faces() == window.test_faces());
}
