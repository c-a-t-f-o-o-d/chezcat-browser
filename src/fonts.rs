//! Local and page font selection and a bounded glyph cache. System font files are input
//! data; all parsing, measuring and rasterization belongs to our font module.
use crate::font::{Font, GlyphBitmap};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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
    pub weight: u16,
    pub italic: bool,
    aliases: Vec<String>,
    ranges: Vec<(u32, u32)>,
    web: bool,
    cache: Mutex<GlyphCache>,
    /// For a face with more than one weight: these, and the ones in use.
    range: Option<(u16, u16)>,
    instances: Mutex<Vec<(u16, Option<Arc<Face>>)>>,
}

/// Weights of one variable font that are kept. Text of further ones is drawn
/// too, and makes its glyphs again.
const MAX_INSTANCES: usize = 16;

impl Face {
    fn new(font: Arc<Font>, family: String, weight: u16, italic: bool) -> Self {
        Self {
            font, family, weight, italic, aliases: Vec::new(), ranges: Vec::new(), web: false,
            cache: Mutex::new(GlyphCache::default()), range: None, instances: Mutex::new(Vec::new()),
        }
    }

    fn weights(&self) -> (u16, u16) { self.range.unwrap_or((self.weight, self.weight)) }

    /// This face at the weight of a text, or as near as it gets.
    fn at_weight(self: &Arc<Self>, weight: u16) -> Arc<Self> {
        let Some((low, high)) = self.range else { return self.clone() };
        let weight = weight.clamp(low, high);
        if weight == self.weight { return self.clone(); }
        let Ok(mut instances) = self.instances.lock() else { return self.clone() };
        if let Some((_, face)) = instances.iter().find(|instance| instance.0 == weight) { return face.as_ref().unwrap_or(self).clone(); }
        // Without the variation the text is the usual one, made bold by the
        // painter when it should be.
        let face = instance(&self.font, weight, self.italic).ok().map(|font| {
            let mut face = Self::new(font, self.family.clone(), weight, self.italic);
            (face.aliases, face.ranges, face.web) = (self.aliases.clone(), self.ranges.clone(), self.web);
            Arc::new(face)
        });
        if instances.len() >= MAX_INSTANCES { instances.remove(0); }
        instances.push((weight, face.clone()));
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

/// A variable font with the values for text of this weight. Other fonts are as
/// they were.
/// https://www.w3.org/TR/css-fonts-4/#apply-font-matching-variations
fn instance(font: &Arc<Font>, weight: u16, italic: bool) -> Result<Arc<Font>, String> {
    if [b"wght", b"wdth", b"ital"].iter().all(|tag| font.axis(tag).is_none()) { return Ok(font.clone()); }
    font.instance(&[(*b"wght", weight.into()), (*b"wdth", 100.0), (*b"ital", f64::from(u8::from(italic)))]).map(Arc::new)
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
    weights: (u16, u16),
    italic: bool,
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
        for name in families {
            work(self.0.len().saturating_mul(2))?;
            let named = self.0.iter().filter(|face| face.family.eq_ignore_ascii_case(name));
            let rank = |face: &PageFace| (face.italic != italic, range_rank(weight, face.weights));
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
                family: face.family, weights: (face.weight, face.heaviest), italic: face.italic,
                ranges: face.ranges, loaded,
            });
        }
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// This book, if the page added a font to those of the system.
    pub(crate) fn of_page(&self) -> Option<Arc<Self>> {
        self.faces.iter().any(|face| face.web).then(|| Arc::new(self.clone()))
    }

    pub(crate) fn same_faces(&self, other: &Self) -> bool {
        self.faces.len() == other.faces.len()
            && self.faces.iter().zip(&other.faces).all(|(a, b)| Arc::ptr_eq(a, b))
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
        self.add_face(family, (weight, weight), italic, font, ranges)
    }

    /// Add a font of the page with its lowest and highest weight.
    pub(crate) fn add_face(&mut self, family: String, weights: (u16, u16), italic: bool, font: Arc<Font>, ranges: Vec<(u32, u32)>) -> Result<(), String> {
        if self.faces.iter().filter(|face| face.web).count() >= MAX_WEB_FACES {
            return Err("Page font-face limit reached (24).".into());
        }
        if family.is_empty()
            || family.len() > 256
            || weights.0 < 1 || weights.0 > weights.1 || weights.1 > 1000
            || ranges.len() > 128
            || ranges.iter().any(|&(a, b)| a > b || b > 0x10ffff)
        {
            return Err("Invalid or oversized font-face descriptor.".into());
        }
        // The usual weight is the one that is most likely to be needed.
        let weight = 400.clamp(weights.0, weights.1);
        let mut face = Face::new(instance(&font, weight, italic).unwrap_or(font), family, weight, italic);
        (face.ranges, face.web, face.range) = (ranges, true, (weights.0 < weights.1).then_some(weights));
        self.faces.push(Arc::new(face));
        Ok(())
    }

    pub fn select(&self, families: &[String], weight: u16, italic: bool) -> Option<Arc<Face>> {
        self.select_for(families, weight, italic, None)
    }

    pub fn resolve(
        &self,
        families: &[String],
        weight: u16,
        italic: bool,
        character: char,
    ) -> Option<Arc<Face>> {
        self.select_for(families, weight, italic, Some(character))
    }

    pub fn local(&self, name: &str, weight: u16, italic: bool) -> Option<Arc<Face>> {
        self.best(name, weight, italic, None, true)
    }

    /// Mathematical text uses the "math" family before the text families. A
    /// page font under one of these names wins over the system font.
    pub(crate) fn select_math(
        &self, families: &[String], weight: u16, italic: bool, character: Option<char>,
    ) -> Option<Arc<Face>> {
        self.first_of(families.iter().map(String::as_str).chain(["math", "serif", "sans-serif", "monospace"]), weight, italic, character)
    }

    fn first_of<'n>(&self, families: impl Iterator<Item = &'n str>, weight: u16, italic: bool, character: Option<char>) -> Option<Arc<Face>> {
        for family in families {
            if let Some(face) = self.best(family, weight, italic, character, false) {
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

    fn select_for(
        &self,
        families: &[String],
        weight: u16,
        italic: bool,
        character: Option<char>,
    ) -> Option<Arc<Face>> {
        // Only the math font has most mathematical letters and symbols.
        self.first_of(families.iter().map(String::as_str).chain(["serif", "sans-serif", "monospace", "math"]), weight, italic, character)
    }

    fn best(
        &self,
        family: &str,
        weight: u16,
        italic: bool,
        character: Option<char>,
        local_only: bool,
    ) -> Option<Arc<Face>> {
        let has_web = !local_only && self.faces.iter().any(|face| face.web && face.named(family));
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
                (
                    face.italic != italic,
                    range_rank(weight, face.weights()),
                    std::cmp::Reverse(*index),
                )
            })
            .map(|(_, face)| face.at_weight(weight))
    }
}

// CSS searches 400..500 first upward to 500, then downward, then above 500.
/// The rank of the weight in the range that is nearest by the rules.
fn range_rank(requested: u16, (low, high): (u16, u16)) -> (u8, u16) {
    if (low..=high).contains(&requested) { return (0, 0); }
    weight_rank(requested, low).min(weight_rank(requested, high))
}

fn weight_rank(requested: u16, found: u16) -> (u8, u16) {
    if (400..=500).contains(&requested) {
        if (requested..=500).contains(&found) {
            (0, found - requested)
        } else if found < requested {
            (1, requested - found)
        } else {
            (2, found - requested)
        }
    } else if requested < 400 {
        if found <= requested {
            (0, requested - found)
        } else {
            (1, found - requested)
        }
    } else if found >= requested {
        (0, found - requested)
    } else {
        (1, requested - found)
    }
}

fn system_face(
    book: &mut Book,
    directory: &Path,
    filename: &str,
    family: &str,
    aliases: &[&str],
    weight: u16,
    italic: bool,
) {
    let path = directory.join(filename);
    let Ok(bytes) = crate::navigation::read_limited(&path, 16 * 1024 * 1024) else {
        return;
    };
    let Ok(font) = Font::parse(&bytes) else {
        return;
    };
    let mut face = Face::new(Arc::new(font), family.into(), weight, italic);
    face.aliases = aliases.iter().map(|alias| (*alias).to_owned()).collect();
    book.faces.push(Arc::new(face));
}

fn load_math() -> Option<Arc<Face>> {
    #[cfg(windows)]
    let (path, family) = (std::env::var_os("WINDIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join(r"Fonts\cambria.ttc"), "Cambria Math");
    #[cfg(not(windows))]
    let (path, family) = (PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuMathTeXGyre.ttf"), "DejaVu Math TeX Gyre");
    let bytes = crate::navigation::read_limited(&path, 16 * 1024 * 1024).ok()?;
    let font = Font::parse_math(&bytes).ok()?;
    let mut face = Face::new(Arc::new(font), family.into(), 400, false);
    face.aliases.push("math".into());
    Some(Arc::new(face))
}

fn load_system() -> Book {
    let mut book = Book::empty();
    book.system = true;
    #[cfg(windows)]
    {
        let directory = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        for (family, aliases, files) in [
            (
                "Arial",
                vec!["sans-serif", "ui-sans-serif", "Helvetica"],
                ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
            ),
            (
                "Times New Roman",
                vec!["serif", "ui-serif", "Times"],
                ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
            ),
            (
                "Courier New",
                vec!["monospace", "ui-monospace", "Courier"],
                ["cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"],
            ),
            (
                "Segoe UI",
                vec!["system-ui", "-apple-system", "BlinkMacSystemFont"],
                [
                    "segoeui.ttf",
                    "segoeuib.ttf",
                    "segoeuii.ttf",
                    "segoeuiz.ttf",
                ],
            ),
            (
                "Verdana",
                vec![],
                [
                    "verdana.ttf",
                    "verdanab.ttf",
                    "verdanai.ttf",
                    "verdanaz.ttf",
                ],
            ),
            (
                "Georgia",
                vec![],
                [
                    "georgia.ttf",
                    "georgiab.ttf",
                    "georgiai.ttf",
                    "georgiaz.ttf",
                ],
            ),
            ("Tahoma", vec![], ["tahoma.ttf", "tahomabd.ttf", "", ""]),
            (
                "Consolas",
                vec![],
                [
                    "consola.ttf",
                    "consolab.ttf",
                    "consolai.ttf",
                    "consolaz.ttf",
                ],
            ),
            (
                "Trebuchet MS",
                vec![],
                ["trebuc.ttf", "trebucbd.ttf", "trebucit.ttf", "trebucbi.ttf"],
            ),
            (
                "Comic Sans MS",
                vec!["cursive"],
                ["comic.ttf", "comicbd.ttf", "comici.ttf", "comicz.ttf"],
            ),
        ] {
            for (i, file) in files
                .iter()
                .enumerate()
                .filter(|(_, file)| !file.is_empty())
            {
                system_face(
                    &mut book,
                    &directory,
                    file,
                    family,
                    &aliases,
                    if i % 2 == 1 { 700 } else { 400 },
                    i >= 2,
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        // Named, conventional data locations for headless QA. No directory scan.
        let directory = PathBuf::from("/usr/share/fonts/truetype/dejavu");
        for (family, aliases, files) in [
            (
                "DejaVu Sans",
                vec!["sans-serif", "ui-sans-serif", "system-ui"],
                [
                    "DejaVuSans.ttf",
                    "DejaVuSans-Bold.ttf",
                    "DejaVuSans-Oblique.ttf",
                    "DejaVuSans-BoldOblique.ttf",
                ],
            ),
            (
                "DejaVu Serif",
                vec!["serif", "ui-serif"],
                [
                    "DejaVuSerif.ttf",
                    "DejaVuSerif-Bold.ttf",
                    "DejaVuSerif-Italic.ttf",
                    "DejaVuSerif-BoldItalic.ttf",
                ],
            ),
            (
                "DejaVu Sans Mono",
                vec!["monospace", "ui-monospace"],
                [
                    "DejaVuSansMono.ttf",
                    "DejaVuSansMono-Bold.ttf",
                    "DejaVuSansMono-Oblique.ttf",
                    "DejaVuSansMono-BoldOblique.ttf",
                ],
            ),
        ] {
            for (i, file) in files.iter().enumerate() {
                system_face(
                    &mut book,
                    &directory,
                    file,
                    family,
                    &aliases,
                    if i % 2 == 1 { 700 } else { 400 },
                    i >= 2,
                );
            }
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
                .weight,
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
        assert_eq!(weight_rank(400, 500).0, 0);
        assert_eq!(weight_rank(400, 300).0, 1);
        assert_eq!(weight_rank(400, 600).0, 2);
    }

    #[test]
    fn a_face_with_a_range_has_an_instance_for_each_weight() {
        let font = Arc::new(Font::parse(&crate::font::tests::variable_fixture()).unwrap());
        let mut book = Book::empty();
        book.add_face("One".into(), (200, 800), false, font.clone(), vec![(65, 90)]).unwrap();
        let find = |weight| book.select(&["One".into()], weight, false).unwrap();
        let advance = |weight| (find(weight).font.advance(2, 100.0) * 10.0).round() / 10.0;
        assert_eq!([400, 650, 800].map(advance), [68.0, 73.0, 76.0]);
        // Weights outside of the range are those of its ends.
        assert_eq!([100, 200, 900, 800].map(|weight| find(weight).weight), [200, 200, 800, 800]);
        assert!(Arc::ptr_eq(&find(650), &find(650)) && Arc::ptr_eq(&find(900), &find(800)) && Arc::ptr_eq(&find(400), &book.faces[0]));
        assert!(find(650).supports('A') && !find(650).supports('a') && find(650).web);
        // The number of instances has a limit, and text of any weight is drawn.
        assert_eq!((200..=800).map(|weight| find(weight).weight).filter(|weight| (200..=800).contains(weight)).count(), 601);
        assert_eq!(book.faces[0].instances.lock().unwrap().len(), MAX_INSTANCES);
        // One weight of a variable font is used too.
        book.add("Heavy".into(), 900, false, font.clone()).unwrap();
        assert_eq!(book.select(&["Heavy".into()], 400, false).unwrap().font.advance(2, 100.0), 78.0);
        for weights in [(0, 400), (400, 1001), (500, 400)] { assert!(book.add_face("Bad".into(), weights, false, font.clone(), Vec::new()).is_err()); }
        // Damaged variations leave the usual weight, which is made bold.
        let damaged = Arc::new(Font::parse(&crate::font::tests::damaged_variable_fixture()).unwrap());
        book.add_face("Bad".into(), (100, 900), false, damaged, Vec::new()).unwrap();
        let bad = book.select(&["Bad".into()], 900, false).unwrap();
        assert_eq!((bad.weight, bad.font.advance(2, 100.0)), (400, 68.0));
        assert_eq!(bad.instances.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_nearest_range_is_the_one_that_has_the_weight() {
        assert_eq!(range_rank(450, (300, 600)), (0, 0));
        // For a weight of 400 lighter faces come before bold ones, and up to
        // 500 before both.
        let order = |weight, ranges: [(u16, u16); 3]| (0..3).min_by_key(|at| range_rank(weight, ranges[*at])).unwrap();
        assert_eq!(order(400, [(100, 300), (450, 500), (600, 900)]), 1);
        assert_eq!(order(400, [(100, 300), (510, 550), (600, 900)]), 0);
        assert_eq!(order(700, [(100, 600), (750, 800), (900, 900)]), 1);
        assert_eq!(order(300, [(350, 900), (100, 200), (50, 60)]), 1);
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
