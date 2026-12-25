//! Local and page font selection and a bounded glyph cache. System font files are input
//! data; all parsing, measuring and rasterization belongs to our font module.
use crate::font::{Font, GlyphBitmap};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

#[path = "font_matching.rs"]
mod matching;
pub(crate) use matching::{Extent, Slant, SlantSynthesis, Slants, Synthesis, Wanted, USUAL_ANGLE};
use matching::Place;

const MAX_WEB_FACES: usize = 24;
const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHE_GLYPHS: usize = 1024;

#[derive(Debug, Default)]
struct GlyphCache {
    images: HashMap<(u16, u16), Result<Arc<GlyphBitmap>, String>>,
    bytes: usize,
}

#[derive(Debug)]
pub struct Face {
    pub font: Arc<Font>,
    pub family: String,
    /// The weight, width and slant of the pictures of this face.
    place: Place,
    aliases: Vec<String>,
    ranges: Vec<(u32, u32)>,
    web: bool,
    cache: Mutex<GlyphCache>,
    pub(crate) shaper: crate::font_shaping::Shaper,
    /// All places that the font can have, and the ones in use.
    extent: Extent,
    instances: Mutex<Vec<(Place, Option<Arc<Face>>)>>,
}

/// Places of one variable font that are kept. Text in further ones is drawn
/// too, and makes its glyphs again.
const MAX_INSTANCES: usize = 16;

impl Face {
    fn new(font: Arc<Font>, family: String, extent: Extent, place: Place) -> Self {
        Self {
            font, family, place, aliases: Vec::new(), ranges: Vec::new(), web: false,
            cache: Mutex::new(GlyphCache::default()), shaper: Default::default(), extent, instances: Mutex::new(Vec::new()),
        }
    }

    /// How far the painter has to slant upright pictures for this text, as the
    /// change of x for each step up.
    pub(crate) fn shear(&self, wanted: &Wanted) -> f32 { wanted.shear(self.place.slant) }

    /// Whether the painter has to make the pictures bold for this text.
    pub(crate) fn embolden(&self, wanted: &Wanted) -> bool { wanted.embolden(self.place.weight) }

    /// This face at the place that a text wants, or as near as it gets.
    fn placed(self: &Arc<Self>, wanted: &Wanted) -> Arc<Self> {
        let place = self.extent.nearest(wanted);
        if place == self.place { return self.clone(); }
        let Ok(mut instances) = self.instances.lock() else { return self.clone() };
        if let Some((_, face)) = instances.iter().find(|instance| instance.0 == place) { return face.as_ref().unwrap_or(self).clone(); }
        // Without the variation the text is the usual one, made bold by the
        // painter when it should be.
        let face = instance(&self.font, place).ok().map(|font| {
            let mut face = Self::new(font, self.family.clone(), self.extent, place);
            (face.aliases, face.ranges, face.web) = (self.aliases.clone(), self.ranges.clone(), self.web);
            Arc::new(face)
        });
        if instances.len() >= MAX_INSTANCES { instances.remove(0); }
        instances.push((place, face.clone()));
        face.unwrap_or_else(|| self.clone())
    }

    pub fn supports(&self, character: char) -> bool {
        let code = character as u32;
        (self.ranges.is_empty() || self.ranges.iter().any(|&(a, b)| (a..=b).contains(&code)))
            && self.font.glyph_index(character) != 0
    }

    /// Typographic height and depth of a font with mathematical data. Such
    /// fonts declare their tallest glyphs in the general line metrics.
    pub(crate) fn math_line(&self) -> Option<[f64; 2]> {
        self.font.math_data()?;
        Some([self.font.os2(68)?, -self.font.os2(70)?]).filter(|line| line[0] > 0.0 && line[1] >= 0.0)
    }

    /// Line metrics for text of the page.
    pub(crate) fn metrics(&self, size: f32) -> crate::font::Metrics {
        let metrics = self.font.metrics(size);
        match self.math_line().filter(|_| !self.web) {
            Some([ascent, descent]) => crate::font::Metrics { ascent: ascent as f32 * size, descent: descent as f32 * size, line_gap: 0.0 },
            None => metrics,
        }
    }

    pub fn glyph(&self, glyph: u16, size: f32) -> Result<Arc<GlyphBitmap>, String> {
        if !size.is_finite() || !(0.25..=512.0).contains(&size) {
            return Err("Font raster size is outside the supported range.".into());
        }
        let size_key = (size * 64.0).round().max(1.0) as u16;
        let key = (glyph, size_key);
        {
            let cache = self
                .cache
                .lock()
                .map_err(|_| "Font glyph cache is unavailable.")?;
            if let Some(image) = cache.images.get(&key) {
                return image.clone();
            }
        }
        // Cache failures as well: repeated malformed outlines must not consume
        // the font decoder's complete work budget again on every repaint.
        let image = self
            .font
            .rasterize(glyph, f32::from(size_key) / 64.0)
            .map(Arc::new);
        let bytes = match &image {
            Ok(image) => image.coverage.len(),
            Err(error) => error.len(),
        };
        if bytes <= MAX_CACHE_BYTES {
            let mut cache = self
                .cache
                .lock()
                .map_err(|_| "Font glyph cache is unavailable.")?;
            if let Some(previous) = cache.images.get(&key) {
                return previous.clone();
            }
            if cache.images.len() >= MAX_CACHE_GLYPHS
                || cache.bytes.saturating_add(bytes) > MAX_CACHE_BYTES
            {
                cache.images.clear();
                cache.bytes = 0;
            }
            cache.bytes += bytes;
            cache.images.insert(key, image.clone());
        }
        image
    }

    fn named(&self, family: &str) -> bool {
        self.family.eq_ignore_ascii_case(family)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(family))
    }
}

/// A variable font with the values of a place. Other fonts are as they were.
/// https://www.w3.org/TR/css-fonts-4/#apply-font-matching-variations
fn instance(font: &Arc<Font>, place: Place) -> Result<Arc<Font>, String> {
    if [b"wght", b"wdth", b"ital", b"slnt"].iter().all(|tag| font.axis(tag).is_none()) { return Ok(font.clone()); }
    // The axis for angles counts to the other side.
    let (italic, angle) = match place.slant {
        Slant::Italic => (1.0, None),
        Slant::Oblique(angle) => (0.0, Some((*b"slnt", -f64::from(angle) / 10.0))),
    };
    let values = [(*b"wght", place.weight.into()), (*b"wdth", f64::from(place.width) / 10.0), (*b"ital", italic)];
    font.instance(&values.into_iter().chain(angle).collect::<Vec<_>>()).map(Arc::new)
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    faces: Vec<Arc<Face>>,
    /// Whether this book may use the named system mathematical font.
    system: bool,
    pub(crate) page_fonts: PageFonts,
}

/// The document's bounded @font-face plan, including unused and failed faces.
/// No font bytes, source URLs or system font list are exposed to script.
#[derive(Clone, Debug, Default)]
pub(crate) struct PageFonts(Arc<Vec<PageFace>>);

#[derive(Clone, Debug)]
struct PageFace {
    family: String,
    extent: Extent,
    ranges: Vec<(u32, u32)>,
    loaded: bool,
}

impl PageFonts {
    pub(crate) fn check(
        &self, families: &[String], weight: u16, italic: bool, text: &str,
        mut work: impl FnMut(usize) -> Result<(), String>,
    ) -> Result<bool, String> {
        // A missing family has no page face to wait for. Only the chosen
        // style/weight group and its unicode-range overlap matter, not glyphs.
        if text.is_empty() {
            return Ok(true);
        }
        let wanted = Wanted::new(weight, italic);
        for name in families {
            work(self.0.len().saturating_mul(2))?;
            let named = self.0.iter().filter(|face| face.family.eq_ignore_ascii_case(name));
            let rank = |face: &PageFace| face.extent.rank(&wanted);
            let Some(best) = named.clone().map(rank).min() else { continue };
            for face in named.filter(|face| !face.loaded && rank(face) == best) {
                if face.ranges.is_empty() {
                    return Ok(false);
                }
                for ch in text.chars() {
                    work(face.ranges.len())?;
                    if face.ranges.iter().any(|&(a, b)| (a..=b).contains(&(ch as u32))) {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}

impl Book {
    /// Empty books keep deterministic bitmap fallback available to engine tests.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Parse the small named set once per process; never enumerate it into JS.
    pub fn system() -> Self {
        static SYSTEM: OnceLock<Book> = OnceLock::new();
        SYSTEM.get_or_init(load_system).clone()
    }

    pub fn extend(&mut self, other: &Book) {
        let remaining = 96usize.saturating_sub(self.faces.len());
        self.faces
            .extend(other.faces.iter().take(remaining).cloned());
        self.system |= other.system;
        self.page_fonts = other.page_fonts.clone();
    }

    pub(crate) fn record_page_face(&mut self, face: crate::css::FontFace, loaded: bool) {
        if face.error.is_none() {
            Arc::make_mut(&mut self.page_fonts.0).push(PageFace {
                extent: face.extent(), family: face.family,
                ranges: face.ranges, loaded,
            });
        }
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// This book, if the page added a font to those of the system or hides one.
    pub(crate) fn of_page(&self) -> Option<Arc<Self>> {
        (!self.page_fonts.0.is_empty() || self.faces.iter().any(|face| face.web)).then(|| Arc::new(self.clone()))
    }

    pub(crate) fn same_faces(&self, other: &Self) -> bool {
        self.faces.len() == other.faces.len()
            && self.faces.iter().zip(&other.faces).all(|(a, b)| Arc::ptr_eq(a, b))
            // Families without a font in use still hide the installed ones.
            && self.page_fonts.0.iter().map(|face| &face.family).eq(other.page_fonts.0.iter().map(|face| &face.family))
    }

    #[cfg(test)]
    pub fn add(
        &mut self,
        family: String,
        weight: u16,
        italic: bool,
        font: Arc<Font>,
    ) -> Result<(), String> {
        self.add_with_ranges(family, weight, italic, font, Vec::new())
    }

    #[cfg(test)]
    pub fn add_with_ranges(
        &mut self,
        family: String,
        weight: u16,
        italic: bool,
        font: Arc<Font>,
        ranges: Vec<(u32, u32)>,
    ) -> Result<(), String> {
        self.add_face(family, Extent::new(weight, italic), font, ranges)
    }

    /// Add a font of the page with all of its weights, widths and slants.
    pub(crate) fn add_face(&mut self, family: String, extent: Extent, font: Arc<Font>, ranges: Vec<(u32, u32)>) -> Result<(), String> {
        if self.faces.iter().filter(|face| face.web).count() >= MAX_WEB_FACES {
            return Err("Page font-face limit reached (24).".into());
        }
        if family.is_empty()
            || family.len() > 256
            || !extent.valid()
            || ranges.len() > 128
            || ranges.iter().any(|&(a, b)| a > b || b > 0x10ffff)
        {
            return Err("Invalid or oversized font-face descriptor.".into());
        }
        // The usual place is the one that is most likely to be needed.
        let place = extent.nearest(&Wanted::new(400, false));
        let mut face = Face::new(instance(&font, place).unwrap_or(font), family, extent, place);
        (face.ranges, face.web) = (ranges, true);
        self.faces.push(Arc::new(face));
        Ok(())
    }

    #[cfg(test)]
    pub fn select(&self, families: &[String], weight: u16, italic: bool) -> Option<Arc<Face>> {
        self.find(families, &Wanted::new(weight, italic), None)
    }

    #[cfg(test)]
    pub fn resolve(&self, families: &[String], weight: u16, italic: bool, character: char) -> Option<Arc<Face>> {
        self.find(families, &Wanted::new(weight, italic), Some(character))
    }

    pub(crate) fn local(&self, name: &str, wanted: &Wanted) -> Option<Arc<Face>> { self.best(name, wanted, None, true) }

    /// The face for a text, or for one character of it.
    pub(crate) fn find(&self, families: &[String], wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        // Only the math font has most mathematical letters and symbols.
        self.first_of(families.iter().map(String::as_str).chain(["serif", "sans-serif", "monospace", "math"]), wanted, character)
    }

    /// Mathematical text uses the "math" family before the text families. A
    /// page font under one of these names wins over the system font.
    pub(crate) fn select_math(&self, families: &[String], wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        self.first_of(families.iter().map(String::as_str).chain(["math", "serif", "sans-serif", "monospace"]), wanted, character)
    }

    fn first_of<'n>(&self, families: impl Iterator<Item = &'n str>, wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        for family in families {
            if let Some(face) = self.best(family, wanted, character, false) {
                return Some(face);
            }
            if ["math", "Cambria Math"].iter().any(|name| name.eq_ignore_ascii_case(family)) {
                if let Some(face) = self.math().filter(|face| character.is_none_or(|ch| face.supports(ch))) {
                    return Some(face);
                }
            }
        }
        None
    }

    /// The system font with mathematical layout data, read on first use.
    pub(crate) fn math(&self) -> Option<Arc<Face>> {
        static MATH: OnceLock<Option<Arc<Face>>> = OnceLock::new();
        if !self.system { return None; }
        MATH.get_or_init(load_math).clone()
    }

    fn best(
        &self,
        family: &str,
        wanted: &Wanted,
        character: Option<char>,
        local_only: bool,
    ) -> Option<Arc<Face>> {
        // A family of the page hides the installed one with its name, also when
        // none of its fonts could be loaded.
        let has_web = !local_only && (self.faces.iter().any(|face| face.web && face.named(family))
            || self.page_fonts.0.iter().any(|face| face.family.eq_ignore_ascii_case(family)));
        self.faces
            .iter()
            .enumerate()
            .filter(|(_, face)| {
                face.named(family)
                    && (!local_only || !face.web)
                    && (!has_web || face.web)
                    && character.is_none_or(|ch| face.supports(ch))
            })
            .min_by_key(|(index, face)| {
                (face.extent.rank(wanted), std::cmp::Reverse(*index))
            })
            .map(|(_, face)| face.placed(wanted))
    }
}

fn load_math() -> Option<Arc<Face>> {
    #[cfg(windows)]
    let (path, family) = (std::env::var_os("WINDIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join(r"Fonts\cambria.ttc"), "Cambria Math");
    #[cfg(not(windows))]
    let (path, family) = (PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuMathTeXGyre.ttf"), "DejaVu Math TeX Gyre");
    let bytes = crate::navigation::read_limited(&path, 16 * 1024 * 1024).ok()?;
    let font = Font::parse_math(&bytes).ok()?;
    let extent = Extent::new(400, false);
    let mut face = Face::new(Arc::new(font), family.into(), extent, extent.nearest(&Wanted::new(400, false)));
    face.aliases.push("math".into());
    Some(Arc::new(face))
}

fn load_system() -> Book {
    let mut book = Book::empty();
    book.system = true;
    #[cfg(windows)]
    let directory = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts");
    // Named, conventional data locations for headless QA. No directory scan.
    #[cfg(not(windows))]
    let directory = PathBuf::from("/usr/share/fonts/truetype/dejavu");
    for family in matching::SYSTEM {
        for (index, file) in family.files.iter().enumerate().filter(|(_, file)| !file.is_empty()) {
            // A file that is missing or damaged leaves the other ones in use.
            let Ok(bytes) = crate::navigation::read_limited(&directory.join(file), 16 * 1024 * 1024) else { continue };
            let Ok(font) = Font::parse(&bytes) else { continue };
            let (weight, italic) = (if index % 2 == 1 { 700 } else { 400 }, index >= 2);
            let extent = Extent::new(weight, italic);
            let mut face = Face::new(Arc::new(font), family.name.into(), extent, extent.nearest(&Wanted::new(weight, italic)));
            face.aliases = family.aliases.iter().map(|alias| (*alias).to_owned()).collect();
            book.faces.push(Arc::new(face));
        }
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_selection_obeys_family_order_weight_and_ranges() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let mut book = Book::empty();
        book.add("One".into(), 400, false, font.clone()).unwrap();
        book.add("One".into(), 700, false, font.clone()).unwrap();
        book.add("Two".into(), 400, true, font.clone()).unwrap();
        assert_eq!(
            book.select(&["missing".into(), "one".into()], 600, false)
                .unwrap()
                .place.weight,
            700
        );
        assert_eq!(
            book.select(&["Two".into(), "One".into()], 400, false)
                .unwrap()
                .family,
            "Two"
        );
        book.add_with_ranges("One".into(), 400, false, font, vec![(86, 86)])
            .unwrap();
        let only_v = book.select(&["One".into()], 400, false).unwrap();
        assert!(only_v.supports('V'));
        assert!(!only_v.supports('A'));
        assert!(book
            .resolve(&["One".into()], 400, false, 'A')
            .unwrap()
            .supports('A'));
    }

    #[test]
    fn a_face_with_a_range_has_an_instance_for_each_weight() {
        let font = Arc::new(Font::parse(&crate::font::tests::variable_fixture()).unwrap());
        let mut book = Book::empty();
        let weights = |low, high| Extent { weights: (low, high), ..Extent::new(400, false) };
        book.add_face("One".into(), weights(200, 800), font.clone(), vec![(65, 90)]).unwrap();
        let find = |weight| book.select(&["One".into()], weight, false).unwrap();
        let advance = |weight| (find(weight).font.advance(2, 100.0) * 10.0).round() / 10.0;
        assert_eq!([400, 650, 800].map(advance), [68.0, 73.0, 76.0]);
        // Weights outside of the range are those of its ends.
        assert_eq!([100, 200, 900, 800].map(|weight| find(weight).place.weight), [200, 200, 800, 800]);
        assert!(Arc::ptr_eq(&find(650), &find(650)) && Arc::ptr_eq(&find(900), &find(800)) && Arc::ptr_eq(&find(400), &book.faces[0]));
        assert!(find(650).supports('A') && !find(650).supports('a') && find(650).web);
        // The number of instances has a limit, and text of any weight is drawn.
        assert_eq!((200..=800).map(|weight| find(weight).place.weight).filter(|weight| (200..=800).contains(weight)).count(), 601);
        assert_eq!(book.faces[0].instances.lock().unwrap().len(), MAX_INSTANCES);
        // One weight of a variable font is used too.
        book.add("Heavy".into(), 900, false, font.clone()).unwrap();
        assert_eq!(book.select(&["Heavy".into()], 400, false).unwrap().font.advance(2, 100.0), 78.0);
        for (low, high) in [(0, 400), (400, 1001), (500, 400)] { assert!(book.add_face("Bad".into(), weights(low, high), font.clone(), Vec::new()).is_err()); }
        // Damaged variations leave the usual weight, which is made bold.
        let damaged = Arc::new(Font::parse(&crate::font::tests::damaged_variable_fixture()).unwrap());
        book.add_face("Bad".into(), weights(100, 900), damaged, Vec::new()).unwrap();
        let bad = book.select(&["Bad".into()], 900, false).unwrap();
        assert_eq!((bad.place.weight, bad.font.advance(2, 100.0)), (400, 68.0));
        assert_eq!(bad.instances.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_variable_face_gets_the_width_and_the_angle_of_the_text() {
        let font = Arc::new(Font::parse(&crate::font::tests::wide_and_slanted_fixture()).unwrap());
        let mut book = Book::empty();
        let extent = Extent { widths: (750, 1250), slants: Slants::Oblique(0, 200), ..Extent::new(400, false) };
        book.add_face("One".into(), extent, font, Vec::new()).unwrap();
        let find = |width, slant| book.find(&["One".into()], &Wanted { width, slant, ..Wanted::new(400, false) }, None).unwrap();
        let advance = |width| find(width, Slant::UPRIGHT).font.advance(2, 100.0).round();
        assert_eq!([500, 750, 875, 1000, 1125, 1250, 2000].map(advance), [58.0, 58.0, 63.0, 68.0, 78.0, 88.0, 88.0]);
        let left = |slant| (find(1000, slant).font.contours(2).unwrap()[0][0].0 * 1000.0).round();
        // An italic text gets the angle that is the nearest one to italics.
        assert_eq!([Slant::UPRIGHT, Slant::Oblique(100), Slant::Oblique(200), Slant::Oblique(450), Slant::Oblique(-100), Slant::Italic].map(left), [30.0, 70.0, 110.0, 110.0, 30.0, 74.0]);
        let slanted = Wanted { slant: Slant::Oblique(100), ..Wanted::new(400, false) };
        assert_eq!(find(1000, slanted.slant).shear(&slanted), 0.0);
        // The face stays upright to the other side, where the painter slants it.
        let other = Wanted { slant: Slant::Oblique(-450), ..slanted };
        assert!((find(1000, other.slant).shear(&other) + 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_family_of_the_page_hides_the_installed_one() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let mut book = Book::empty();
        let extent = Extent::new(400, false);
        for name in ["Installed", "Other"] { book.faces.push(Arc::new(Face::new(font.clone(), name.into(), extent, extent.nearest(&extent.usual())))); }
        let family = |book: &Book| book.select(&["installed".into(), "other".into()], 400, false).unwrap().family.clone();
        assert_eq!(family(&book), "Installed");
        let before = book.clone();
        assert!(before.of_page().is_none() && before.same_faces(&book));
        for face in crate::css::font_faces("@font-face{font-family:Installed;src:url(missing.ttf)}@font-face{font-family:Other}") { book.record_page_face(face, false); }
        // Drawings of the page have to know that too.
        assert!(!before.same_faces(&book));
        assert_eq!(family(&book.of_page().unwrap()), "Other");
        assert_eq!(family(&book), "Other");
        // A font of the page can still name an installed face as its source.
        let local = book.local("Installed", &extent.usual()).unwrap();
        book.add_face("Installed".into(), extent, local.font.clone(), Vec::new()).unwrap();
        assert_eq!(family(&book), "Installed");
    }

    #[test]
    fn glyph_cache_reuses_pixels_and_rejects_invalid_sizes() {
        let mut book = Book::empty();
        book.add(
            "Original".into(),
            400,
            false,
            Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap()),
        )
        .unwrap();
        let face = book.select(&["Original".into()], 400, false).unwrap();
        let glyph = face.font.glyph_index('A');
        let first = face.glyph(glyph, 20.0).unwrap();
        assert!(Arc::ptr_eq(&first, &face.glyph(glyph, 20.0).unwrap()));
        assert!(!Arc::ptr_eq(&first, &face.glyph(glyph, 21.0).unwrap()));
        assert!(face.glyph(glyph, f32::INFINITY).is_err());
        let failed = face.glyph(u16::MAX, 20.0).unwrap_err();
        assert_eq!(face.glyph(u16::MAX, 20.0).unwrap_err(), failed);
        assert!(face
            .cache
            .lock()
            .unwrap()
            .images
            .get(&(u16::MAX, 1280))
            .unwrap()
            .is_err());
    }
}
