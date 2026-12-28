//! What a page and its window tell each other about fonts. A font that is in
//! use has pictures of its glyphs, instances and more that change while text is
//! drawn. None of that crosses. The other side gets a sealed copy and opens it
//! into a font of its own.
use super::*;
use std::cell::RefCell;

/// Data of a font that another side can open. Nobody draws with it, so it never
/// changes.
#[derive(Debug)]
pub(super) struct Sealed<T>(Arc<T>);

impl<T> Clone for Sealed<T> { fn clone(&self) -> Self { Self(self.0.clone()) } }

impl<T> Sealed<T> {
    pub(super) fn is(&self, other: &Self) -> bool { Arc::ptr_eq(&self.0, &other.0) }
}

/// The font of a page face, and the face that this side draws with.
#[derive(Clone, Debug)]
pub(super) struct Drawn { sealed: Sealed<Face>, own: Arc<OnceLock<Arc<Face>>> }

impl Drawn {
    pub(super) fn of(face: Arc<Face>) -> Self { Self { sealed: face.seal(), own: Arc::new(face.into()) } }
    pub(super) fn face(&self) -> &Arc<Face> { self.own.get_or_init(|| self.sealed.open()) }
    /// The same font for the other side.
    pub(super) fn apart(&self) -> Self { Self { sealed: self.sealed.clone(), own: Arc::default() } }
    /// Draw with the face that this side has already, if it is the same font.
    pub(super) fn follow(&mut self, here: Option<&Self>) {
        if let Some(here) = here.filter(|here| here.sealed.is(&self.sealed)) { *self = here.clone(); }
    }
}

impl Sealed<Face> {
    /// A face for this side.
    pub(super) fn open(&self) -> Arc<Face> {
        let face = self.0.with(self.0.font.opened());
        let _ = face.sealed.set(self.clone());
        Arc::new(face)
    }
}

impl Face {
    /// The same face with this copy of its font, and without anything that
    /// drawing leaves behind.
    fn with(&self, font: Arc<Font>) -> Self { Self::new(font, self.family.clone(), self.extent, self.place).like(self) }

    /// What the other side gets of this face, always the same one.
    pub(super) fn seal(&self) -> Sealed<Face> { self.sealed.get_or_init(|| Sealed(Arc::new(self.with(self.font.sealed())))).clone() }

    /// Whether both stand for one font, on one side or on two.
    pub(super) fn is(self: &Arc<Self>, other: &Arc<Self>) -> bool {
        Arc::ptr_eq(self, other) || self.sealed.get().zip(other.sealed.get()).is_some_and(|(one, two)| one.is(two))
    }
}

impl Sealed<Installed> {
    /// Fonts that have just been found, and that no text has used.
    pub(super) fn of(found: Installed) -> Self { Self(Arc::new(found)) }

    pub(super) fn found(&self) -> &Installed { &self.0 }

    /// The installed fonts of this thread. They stay while a text uses them,
    /// and the last ones as long as the thread.
    pub(super) fn here(&self) -> Arc<Installed> {
        thread_local! { static OWN: RefCell<Vec<(Sealed<Installed>, Arc<Installed>)>> = const { RefCell::new(Vec::new()) }; }
        OWN.with_borrow_mut(|own| {
            if let Some((_, known)) = own.iter().find(|known| known.0.is(self)) { return known.clone(); }
            let opened = Arc::new(self.0.opened(self, own.last().map(|before| &*before.1)));
            own.retain(|known| Arc::strong_count(&known.1) > 1);
            own.push((self.clone(), opened.clone()));
            opened
        })
    }
}

impl Installed {
    /// These fonts for one thread. A font that it had before stays the same.
    fn opened(&self, sealed: &Sealed<Installed>, before: Option<&Installed>) -> Self {
        let faces = self.faces.iter().map(|(place, (origin, face))| {
            let face = Sealed(face.clone());
            let known = before.and_then(|before| before.faces.iter().find(|known| known.1.1.seal().is(&face))).map(|known| known.1.1.clone());
            (*place, (origin.clone(), known.unwrap_or_else(|| face.open())))
        }).collect();
        let late = |own: &Late, before: Option<&Late>| before.filter(|before| before.origin == own.origin).cloned()
            .unwrap_or_else(|| Late { origin: own.origin.clone(), ..Late::default() });
        Self {
            faces,
            math: late(&self.math, before.map(|before| &before.math)),
            emoji: late(&self.emoji, before.map(|before| &before.emoji)),
            on_use: self.on_use.opened(before.map(|before| &before.on_use)),
            sealed: OnceLock::from(sealed.clone()),
            ..Self::none()
        }
    }

    fn seal(&self) -> Sealed<Installed> {
        self.sealed.get_or_init(|| {
            let faces = self.faces.iter().map(|(place, (origin, face))| (*place, (origin.clone(), face.seal().0))).collect();
            let late = |own: &Late| Late { origin: own.origin.clone(), ..Late::default() };
            Sealed::of(Self { faces, math: late(&self.math), emoji: late(&self.emoji), on_use: self.on_use.opened(None), ..Self::none() })
        }).clone()
    }
}

/// A font by its family, its weight and slant, and its file.
pub(super) type Name = (&'static str, (u16, bool), &'static str);

/// An installed font that text has needed, for all threads. Nobody waits for
/// another one that reads: of two that read at once, one result stays.
struct Read { name: Name, origin: Origin, map: Option<Arc<crate::font::Map>>, face: Option<Sealed<Face>> }

static READ: Mutex<Vec<Read>> = Mutex::new(Vec::new());

fn read(name: Name, origin: &Origin, work: impl FnOnce(&mut Read)) {
    let mut fonts = READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let at = fonts.iter().position(|font| font.name == name && font.origin == *origin).unwrap_or_else(|| {
        fonts.push(Read { name, origin: origin.clone(), map: None, face: None });
        fonts.len() - 1
    });
    work(&mut fonts[at]);
}

/// The font for this thread. `load` reads it if nobody has.
pub(super) fn face_once(name: Name, origin: Option<&Origin>, load: impl FnOnce() -> Option<Face>) -> Option<Arc<Face>> {
    let origin = origin?;
    let mut known = None;
    read(name, origin, |font| known = font.face.clone());
    if known.is_none() {
        let loaded = Sealed(Arc::new(load()?));
        read(name, origin, |font| known = Some(font.face.get_or_insert(loaded).clone()));
    }
    known.map(|face| face.open())
}

/// The same for the characters of a font.
pub(super) fn map_once(name: Name, origin: Option<&Origin>, load: impl FnOnce() -> Option<crate::font::Map>) -> Option<Arc<crate::font::Map>> {
    let origin = origin?;
    let mut known = None;
    read(name, origin, |font| known = font.map.clone());
    if known.is_none() {
        let loaded = Arc::new(load()?);
        read(name, origin, |font| known = Some(font.map.get_or_insert(loaded).clone()));
    }
    known
}

/// Forget the fonts that are no longer installed. Text that has one keeps it.
pub(super) fn forget(found: &Installed) {
    let late = [&found.math, &found.emoji].into_iter().map(|font| &font.origin);
    let origins: Vec<&Origin> = late.chain(found.on_use.0.iter().map(|font| &font.origin)).flatten().collect();
    READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|font| origins.contains(&&font.origin));
}

/// The fonts of a page or of the browser on the way to the other side.
#[derive(Clone, Debug)]
pub(crate) struct SentBook {
    installed: Option<Sealed<Installed>>,
    page_fonts: PageFonts,
    /// Fonts for the page that are not in its plan yet.
    others: Vec<Sealed<Face>>,
}

impl Book {
    /// What the other side of the page gets.
    pub(crate) fn sent(&self) -> SentBook {
        let planned: std::collections::HashSet<*const Face> = self.page_fonts.0.faces.iter().filter_map(|face| face.font.as_ref()).map(|font| Arc::as_ptr(&font.sealed.0)).collect();
        let others = self.faces.iter().filter(|face| face.web).map(|face| face.seal()).filter(|face| !planned.contains(&Arc::as_ptr(&face.0))).collect();
        SentBook { installed: self.system.as_ref().map(|own| own.seal()), page_fonts: self.page_fonts.apart(), others }
    }
}

impl SentBook {
    /// The book for this side, which has these faces already.
    pub(crate) fn open(&self, here: Option<&PageFonts>) -> Book {
        // Whoever has sent this can open it too.
        let mut page_fonts = self.page_fonts.apart();
        if let Some(here) = here { page_fonts.link(here); }
        let system = self.installed.as_ref().map(Sealed::here);
        let mut book = Book { faces: system.iter().flat_map(|own| &own.faces).map(|face| face.1.1.clone()).collect(), system, page_fonts };
        book.gather();
        book.faces.extend(self.others.iter().map(Sealed::open));
        book
    }
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::{across, wire, write_number, read_number, Broken, Input, Pick, Wire};

    /// A sealed value never changes, so it crosses by number.
    impl<T: Sample> Wire for Sealed<T> {
        fn write(&self, out: &mut crate::wire::Output) { write_number(&self.0, out); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> { read_number(input).map(Self) }
        fn any(pick: &mut Pick) -> Self { T::samples()[pick.below(2)].clone() }
    }

    pub(super) trait Sample: Send + Sync + Sized + 'static { fn samples() -> &'static [Sealed<Self>; 2]; }

    impl Sample for Face {
        fn samples() -> &'static [Sealed<Self>; 2] {
            static SAMPLES: OnceLock<[Sealed<Face>; 2]> = OnceLock::new();
            SAMPLES.get_or_init(|| std::array::from_fn(|_| Face::of_page("A".into(), Extent::new(400, false),
                Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap()), Vec::new(), FontSettings::default()).seal()))
        }
    }

    impl Sample for Installed {
        fn samples() -> &'static [Sealed<Self>; 2] {
            static SAMPLES: OnceLock<[Sealed<Installed>; 2]> = OnceLock::new();
            SAMPLES.get_or_init(|| std::array::from_fn(|_| Sealed::of(Installed::none())))
        }
    }

    wire!(struct SentBook { installed, page_fonts, others });

    impl Wire for Drawn {
        fn write(&self, out: &mut crate::wire::Output) { self.sealed.write(out); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Ok(Self { sealed: Wire::read(input)?, own: Arc::default() }) }
        fn any(pick: &mut Pick) -> Self { Self { sealed: Wire::any(pick), own: Arc::default() } }
    }

    /// A page load hands its fonts over in a book.
    impl Wire for Book {
        fn write(&self, out: &mut crate::wire::Output) { self.sent().write(out); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Ok(SentBook::read(input)?.open(None)) }
        fn any(pick: &mut Pick) -> Self { SentBook::any(pick).open(None) }
    }

    #[allow(dead_code)]
    pub(super) fn crossed(book: &Book, here: Option<&PageFonts>) -> Book { across(book.sent()).open(here) }
}

#[cfg(test)]
#[path = "fonts_sides_tests.rs"]
mod tests;
