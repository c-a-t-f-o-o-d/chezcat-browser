//! Local and page font selection and a bounded glyph cache. System font files are input
//! data; all parsing, measuring and rasterization belongs to our font module.
use crate::css::font_families::{Asked, Generic};
use crate::css::{FontFamily, FontSettings};
use crate::font::{same_name, ColorBitmap, Font, GlyphBitmap};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

#[path = "font_matching.rs"]
mod matching;
#[cfg(windows)]
#[path = "font_catalog.rs"]
mod catalog;
#[path = "fonts_eastern.rs"]
mod eastern;
#[path = "fonts_local_names.rs"]
mod local_names;
#[path = "fonts_on_use.rs"]
mod on_use;
#[path = "fonts_sides.rs"]
mod sides;
pub(crate) use sides::SentBook;
use sides::{Drawn, Sealed, SealedFace};
pub(crate) use matching::{Extent, Slant, SlantSynthesis, Slants, Synthesis, Wanted, USUAL_ANGLE};
use matching::{Place, Rank};

/// So many faces of a page can have a font at the same time.
const MAX_WEB_FACES: usize = 1024;
/// What the fonts of a page can take when they are unpacked, all together.
pub(crate) const MAX_DECODED_BYTES: usize = 384 * 1024 * 1024;
pub(crate) const DECODED_FULL: &str = "The unpacked fonts of the page exceed 384 MiB.";
/// What all faces together keep of their pictures, and what each one can keep
/// in any case.
const MAX_POOL_BYTES: usize = 96 * 1024 * 1024;
const OWN_CACHE_BYTES: usize = 64 * 1024;
static POOL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHE_GLYPHS: usize = 1024;

#[derive(Debug, Default)]
struct GlyphCache {
    images: HashMap<(u16, u16), Result<Arc<GlyphBitmap>, String>>,
    /// Pictures with colors, by glyph and size, and by the color of the text
    /// where it is in them. Glyphs without colors are here too.
    colors: HashMap<(u16, u16, Option<u32>), Option<Arc<ColorBitmap>>>,
    bytes: usize,
}

impl Drop for GlyphCache {
    fn drop(&mut self) { self.clear(); }
}

impl GlyphCache {
    /// Whether a picture can be kept. The older ones give their room to it.
    fn make_room(&mut self, bytes: usize) -> bool {
        let full = |cache: &Self| cache.bytes.saturating_add(bytes) > OWN_CACHE_BYTES && POOL.load(Ordering::Relaxed).saturating_add(bytes) > MAX_POOL_BYTES;
        if self.images.len() + self.colors.len() >= MAX_CACHE_GLYPHS || self.bytes.saturating_add(bytes) > MAX_CACHE_BYTES || full(self) { self.clear(); }
        if full(self) { return false; }
        POOL.fetch_add(bytes, Ordering::Relaxed);
        self.bytes += bytes;
        true
    }

    fn clear(&mut self) {
        self.images.clear();
        self.colors.clear();
        POOL.fetch_sub(std::mem::take(&mut self.bytes), Ordering::Relaxed);
    }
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
    instances: Mutex<Vec<(Key, Option<Arc<Face>>)>>,
    /// The same without colors, for signs that a text wants in their text form.
    uncolored: OnceLock<Arc<Face>>,
    /// What the rule of the page says about features and axes.
    settings: FontSettings,
    /// What the other side gets of it, or what it has been opened from.
    sealed: OnceLock<SealedFace>,
}

/// A place, and the axes that a text sets itself, with the bits of a number.
type Key = (Place, Vec<([u8; 4], u64)>);

/// Places of one variable font that are kept. Text in further ones is drawn
/// too, and makes its glyphs again.
const MAX_INSTANCES: usize = 16;

impl Face {
    fn new(font: Arc<Font>, family: String, extent: Extent, place: Place) -> Self {
        Self {
            font, family, place, aliases: Vec::new(), ranges: Vec::new(), web: false,
            cache: Mutex::new(GlyphCache::default()), shaper: Default::default(), extent, instances: Mutex::new(Vec::new()), uncolored: OnceLock::new(), settings: FontSettings::default(), sealed: OnceLock::new(),
        }
    }

    /// Take over what belongs to all instances of a face.
    fn like(mut self, other: &Self) -> Self {
        (self.aliases, self.ranges, self.web) = (other.aliases.clone(), other.ranges.clone(), other.web);
        self.set(other.settings.clone())
    }

    fn set(mut self, settings: FontSettings) -> Self {
        self.shaper = crate::font_shaping::Shaper::with(settings.features.clone(), settings.language);
        self.settings = settings;
        self
    }

    fn of_page(family: String, extent: Extent, font: Arc<Font>, ranges: Vec<(u32, u32)>, settings: FontSettings) -> Self {
        let settings = settings.for_font(&font);
        // The usual place is the one that is most likely to be needed.
        let place = extent.nearest(&Wanted::new(400, false));
        let mut face = Self::new(instance(&font, place, &settings.variations).unwrap_or(font), family, extent, place).set(settings);
        (face.ranges, face.web) = (merged(&ranges), true);
        face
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
        self.instance((place, Vec::new()))
    }

    /// This face with the axes that a text sets itself. Those that the font
    /// does not have do nothing.
    /// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-variation-settings-def
    pub(crate) fn varied(self: &Arc<Self>, settings: Option<&Arc<FontSettings>>) -> Arc<Self> {
        let axes: Vec<_> = settings.iter().flat_map(|settings| settings.variations.iter()).filter_map(|(tag, value)| {
            let [low, _, high] = self.font.axis(tag)?;
            Some((*tag, value.clamp(low, high).to_bits()))
        }).collect();
        if axes.is_empty() { self.clone() } else { self.instance((self.place, axes)) }
    }

    /// The face for a character with this one behind it. A sign that U+FE0E
    /// follows has its text form, the outline in the color of the text.
    /// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-variant-emoji-prop
    pub(crate) fn before(self: &Arc<Self>, character: char, next: Option<char>) -> Arc<Self> {
        if next != Some('\u{fe0e}') || !crate::text_graphemes::picture(character) { return self.clone(); }
        let Some(font) = self.font.uncolored(character) else { return self.clone() };
        self.uncolored.get_or_init(|| Arc::new(Self::new(Arc::new(font), self.family.clone(), self.extent, self.place).like(self))).clone()
    }

    fn instance(self: &Arc<Self>, key: Key) -> Arc<Self> {
        let Ok(mut instances) = self.instances.lock() else { return self.clone() };
        if let Some((_, face)) = instances.iter().find(|instance| instance.0 == key) { return face.as_ref().unwrap_or(self).clone(); }
        // The rule of the page counts before the text.
        let axes: Vec<_> = self.settings.variations.iter().copied().chain(key.1.iter().map(|axis| (axis.0, f64::from_bits(axis.1)))).collect();
        // Without the variation the text is the usual one, made bold by the
        // painter when it should be.
        let face = instance(&self.font, key.0, &axes).ok().map(|font| Arc::new(Self::new(font, self.family.clone(), self.extent, key.0).like(self)));
        if instances.len() >= MAX_INSTANCES { instances.remove(0); }
        instances.push((key, face.clone()));
        face.unwrap_or_else(|| self.clone())
    }

    pub fn supports(&self, character: char) -> bool {
        (self.ranges.is_empty() || within(&self.ranges, character)) && self.font.glyph_index(character) != 0
    }

    /// Typographic height and depth of a font with mathematical data. Such
    /// fonts declare their tallest glyphs in the general line metrics.
    pub(crate) fn math_line(&self) -> Option<[f64; 2]> {
        self.font.math_data()?;
        let [ascent, descent] = Some([self.font.os2(68)?, -self.font.os2(70)?]).filter(|line| line[0] > 0.0 && line[1] >= 0.0)?;
        Some([self.font.own_line(0).unwrap_or(ascent), self.font.own_line(1).unwrap_or(descent)])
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
            if cache.make_room(bytes) { cache.images.insert(key, image.clone()); }
        }
        image
    }

    /// The picture of a glyph with its own colors, next to text of this color.
    pub(crate) fn color_glyph(&self, glyph: u16, size: f32, text: u32) -> Option<Arc<ColorBitmap>> {
        if !self.font.has_colors() || !(0.25..=512.0).contains(&size) { return None; }
        let key = (size * 64.0).round().max(1.0) as u16;
        if let Ok(cache) = self.cache.lock() {
            for text in [None, Some(text)] { if let Some(image) = cache.colors.get(&(glyph, key, text)) { return image.clone(); } }
        }
        let image = self.font.color_glyph(glyph, f32::from(key) / 64.0, text).map(Arc::new);
        let bytes = image.as_ref().map_or(0, |image| 4 * image.pixels.len());
        if let Some(mut cache) = self.cache.lock().ok().filter(|_| bytes <= MAX_CACHE_BYTES) {
            if cache.make_room(bytes) { cache.colors.insert((glyph, key, image.as_ref().filter(|image| image.foreground).map(|_| text)), image.clone()); }
        }
        image
    }

    fn named(&self, family: &str) -> bool {
        same_name(&self.family, family)
            || self
                .aliases
                .iter()
                .any(|alias| same_name(alias, family))
    }
}

/// A variable font with the values of a place, and with those of the page,
/// which count more. Other fonts are as they were.
/// https://www.w3.org/TR/css-fonts-4/#apply-font-matching-variations
fn instance(font: &Arc<Font>, place: Place, axes: &[([u8; 4], f64)]) -> Result<Arc<Font>, String> {
    if [b"wght", b"wdth", b"ital", b"slnt"].into_iter().chain(axes.iter().map(|axis| &axis.0)).all(|tag| font.axis(tag).is_none()) { return Ok(font.clone()); }
    // The axis for angles counts to the other side.
    let (italic, angle) = match place.slant {
        Slant::Italic => (1.0, None),
        Slant::Oblique(angle) => (0.0, Some((*b"slnt", -f64::from(angle) / 10.0))),
    };
    let values = [(*b"wght", place.weight.into()), (*b"wdth", f64::from(place.width) / 10.0), (*b"ital", italic)];
    font.instance(&values.into_iter().chain(angle).chain(axes.iter().copied()).collect::<Vec<_>>()).map(Arc::new)
}

/// Measures that a page gives to a font instead of those in its file.
/// https://www.w3.org/TR/css-fonts-4/#font-metrics-override-desc
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Measures {
    /// The size of the glyphs and of everything that belongs to them, in percent.
    pub(crate) size: f64,
    /// Ascent, descent and line gap in percent of the font size.
    pub(crate) lines: [Option<f64>; 3],
}

impl Default for Measures {
    fn default() -> Self { Self { size: 100.0, lines: [None; 3] } }
}

impl Measures {
    fn apply(&self, font: &Arc<Font>) -> Arc<Font> {
        // Glyphs are too large to paint long before this.
        font.measured((self.size / 100.0).min(10_000.0), self.lines.map(|line| line.map(|line| line / 100.0)))
    }
}

#[cfg(test)]
#[path = "font_measures_tests.rs"]
mod measures_tests;

#[derive(Clone, Debug, Default)]
pub struct Book {
    faces: Vec<Arc<Face>>,
    /// The installed fonts that this book can use, with the mathematical font
    /// and the emoji font for characters that no other one has.
    system: Option<Arc<Installed>>,
    pub(crate) page_fonts: PageFonts,
}

/// How long text waits for its font, and how long it can change after that.
/// https://www.w3.org/TR/css-fonts-4/#font-display-desc
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Display { #[default] Auto, Block, Swap, Fallback, Optional }

impl Display {
    pub(crate) fn named(value: &str) -> Option<Self> {
        [("auto", Self::Auto), ("block", Self::Block), ("swap", Self::Swap), ("fallback", Self::Fallback), ("optional", Self::Optional)]
            .into_iter().find(|(name, _)| value.eq_ignore_ascii_case(name)).map(|known| known.1)
    }

    /// Whether a page that nobody sees yet can wait for the font.
    pub(crate) fn waits(self) -> bool { matches!(self, Self::Auto | Self::Block) }

    /// The time in which text without its font keeps its place unseen.
    pub(crate) fn block(self) -> std::time::Duration {
        std::time::Duration::from_millis(match self { Self::Auto | Self::Block => 3000, Self::Swap => 0, Self::Fallback | Self::Optional => 100 })
    }

    /// The time after the request in which an arrival still changes the text.
    pub(crate) fn patience(self) -> Option<std::time::Duration> {
        match self {
            Self::Fallback => Some(std::time::Duration::from_millis(3100)),
            Self::Optional => Some(std::time::Duration::from_millis(100)),
            _ => None,
        }
    }
}

/// What has happened to a face of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Progress {
    /// Nothing needed it so far.
    Unused,
    /// Text needs it, and nobody has asked for it yet.
    Wanted,
    Loading,
    Loaded,
    Failed,
    /// It came after the time in which text can change.
    Late,
}

impl Progress {
    fn of(value: &AtomicU8) -> Self {
        let value = value.load(Ordering::Relaxed);
        [Self::Unused, Self::Wanted, Self::Loading, Self::Loaded, Self::Failed].into_iter()
            .find(|known| *known as u8 == value).unwrap_or(Self::Late)
    }
}

/// Text that is not painted before its font is there or the time is over.
/// https://www.w3.org/TR/css-fonts-4/#font-block-period
#[derive(Clone, Debug)]
pub(crate) struct Wait { progress: Arc<AtomicU8>, end: Instant }

impl Wait {
    /// Whether both wait for the same face.
    pub(crate) fn same(&self, other: &Self) -> bool { Arc::ptr_eq(&self.progress, &other.progress) }

    pub(crate) fn hides(&self) -> bool {
        matches!(Progress::of(&self.progress), Progress::Wanted | Progress::Loading) && Instant::now() < self.end
    }
}

/// The document's bounded @font-face plan, including unused and failed faces.
/// No font bytes, source URLs or system font list are exposed to script. The
/// copies of a page share what happens to the faces, and so do those of its
/// window. What crosses between them is set apart, and linked when it arrives.
#[derive(Clone, Debug, Default)]
pub(crate) struct PageFonts(Arc<Plan>);

#[derive(Clone, Debug, Default)]
struct Plan {
    /// Later plans of a page have higher numbers.
    version: u64,
    faces: Vec<PageFace>,
    families: Vec<Family>,
    /// What the fonts took that came before the page was shown.
    bytes: usize,
    /// What a picture has left out, for the one who paints it.
    unseen: Arc<Mutex<Vec<Wait>>>,
}

/// The faces with one name, and the lowest character of those without an answer.
#[derive(Clone, Debug)]
struct Family { name: String, faces: Vec<usize>, reach: Arc<OnceLock<Reach>>, lowest: Arc<AtomicU32> }

/// Which faces of a family can have a character, so that a text need not look
/// at each of a thousand. A range is in the few blocks of its own size.
#[derive(Debug, Default)]
struct Reach { everywhere: Vec<usize>, blocks: HashMap<(u8, u32), Vec<usize>>, sizes: Vec<u8> }

impl Reach {
    fn new<'r>(faces: impl Iterator<Item = (usize, &'r [(u32, u32)])>) -> Self {
        let mut reach = Self::default();
        for (index, ranges) in faces {
            if ranges.is_empty() { reach.everywhere.push(index); }
            for &(start, end) in ranges {
                let size = (0..=16).step_by(4).find(|size| (end - start) >> size < 4).unwrap_or(16);
                if !reach.sizes.contains(&size) { reach.sizes.push(size); }
                for block in start >> size..=end >> size {
                    let faces = reach.blocks.entry((size, block)).or_default();
                    if faces.last() != Some(&index) { faces.push(index); }
                }
            }
        }
        reach
    }

    /// The faces can have other characters of the block instead.
    fn near(&self, character: char) -> impl Iterator<Item = usize> + Clone + '_ {
        self.everywhere.iter().chain(self.sizes.iter().filter_map(move |&size| self.blocks.get(&(size, character as u32 >> size))).flatten()).copied()
    }
}

/// Ranges of characters in order, without those that touch. Other numbers than
/// those of characters can come from another process.
fn merged(ranges: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut sorted: Vec<(u32, u32)> = ranges.iter().filter(|range| range.0 <= range.1).map(|range| (range.0.min(0x11_0000), range.1.min(0x11_0000))).collect();
    sorted.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(sorted.len());
    for (start, end) in sorted {
        match out.last_mut() {
            Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

/// Whether one of these ranges, which are in order, has the character.
fn within(ranges: &[(u32, u32)], character: char) -> bool {
    let code = character as u32;
    ranges.get(ranges.partition_point(|range| range.1 < code)).is_some_and(|range| range.0 <= code)
}

#[derive(Clone, Debug)]
struct PageFace {
    /// No other face has this number, also not in another page.
    id: u64,
    standing: Standing,
    rule: FaceRule,
    /// The descriptors in use. A script can change those of the rule.
    face: Arc<crate::css::FontFace>,
    /// The number of the last such change, or 0 for the descriptors of the rule.
    changed: u64,
    extent: Extent,
    /// The characters of `unicode-range` in order.
    ranges: Arc<Vec<(u32, u32)>>,
    progress: Arc<AtomicU8>,
    /// When text needed it first.
    since: Arc<OnceLock<Instant>>,
    /// What has been loaded for it.
    font: Option<Drawn>,
    /// It was there before the page.
    first: bool,
    /// A script asked for it, and takes it whenever it comes.
    asked: Arc<AtomicBool>,
    /// The file, if the script has given its bytes.
    bytes: Option<Arc<Vec<u8>>>,
    /// Whether a script still has the object of this face.
    held: std::sync::Weak<()>,
}

/// A face that comes into the plan with others.
pub(crate) struct Planned(PageFace);

/// Where a face comes from, and whether text can use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A rule of a style sheet stands for it.
    Sheet,
    /// A script has added it to the fonts of the page.
    Added,
    /// Only a script knows it.
    Loose,
}

/// What a script can learn about a face of the page.
#[derive(Clone, Debug)]
pub(crate) struct FaceState { pub(crate) id: u64, pub(crate) standing: Standing, pub(crate) progress: Progress, pub(crate) face: Arc<crate::css::FontFace> }

/// So many faces of scripts are kept for one page.
const MAX_SCRIPT_FACES: usize = 512;
/// So much font data of scripts waits to be read.
const MAX_SCRIPT_BYTES: usize = 16 * 1024 * 1024;

/// A face as a style sheet of the page writes it.
#[derive(Clone, Debug)]
pub(crate) struct FaceRule {
    /// The element of the sheet, and whether the sheet is its text.
    pub(crate) owner: usize,
    pub(crate) inline: bool,
    /// The place of its cascade layer. Of equal faces the one in the last
    /// layer wins, and those outside of layers are after all others.
    pub(crate) layer: usize,
    pub(crate) face: Arc<crate::css::FontFace>,
    /// What the addresses of its sources are relative to.
    pub(crate) base: Option<crate::navigation::Location>,
}

/// The rules that a page has for its fonts. Only sheets from elsewhere have an
/// address of their own.
pub(crate) fn rules(faces: &crate::css::SheetFaces, bases: &HashMap<usize, crate::navigation::Location>, page: &crate::navigation::Location) -> Vec<FaceRule> {
    faces.iter().map(|(owner, layer, face)| {
        let base = bases.get(owner);
        FaceRule { owner: *owner, inline: base.is_none(), layer: *layer, face: face.clone(), base: Some(base.unwrap_or(page).clone()) }
    }).collect()
}

impl FaceRule {
    /// Whether this is still the same face. A sheet in the page keeps the base
    /// that it had when it was read, whatever the page is called later.
    fn continues(&self, before: &Self) -> bool {
        self.inline == before.inline && if self.inline { self.owner == before.owner } else { self.base == before.base }
            && (Arc::ptr_eq(&self.face, &before.face) || self.face == before.face)
    }
}

impl PageFace {
    fn new(rule: FaceRule, progress: Progress) -> Self {
        Self {
            id: next_number(), standing: Standing::Sheet, face: rule.face.clone(), changed: 0, extent: rule.face.extent(), ranges: Arc::new(merged(&rule.face.ranges)), rule,
            progress: Arc::new(AtomicU8::new(progress as u8)), since: Default::default(), font: None, first: progress == Progress::Loaded,
            asked: Default::default(), bytes: None, held: Default::default(),
        }
    }

    /// Whether text can use it.
    fn member(&self) -> bool { self.standing != Standing::Loose }

    fn progress(&self) -> Progress { Progress::of(&self.progress) }
    /// What scripts can know. Their page does not have a new font at once.
    fn state(&self) -> FaceState {
        let progress = match self.progress() { Progress::Loaded if self.font.is_none() && !self.first => Progress::Loading, progress => progress };
        FaceState { id: self.id, standing: self.standing, progress, face: self.face.clone() }
    }

    /// Whether its font can still come.
    fn open(&self) -> bool { matches!(self.progress(), Progress::Unused | Progress::Wanted | Progress::Loading) }
    fn covers(&self, character: char) -> bool {
        self.ranges.is_empty() || within(&self.ranges, character)
    }
}

/// A face whose font the page needs.
#[derive(Clone, Debug)]
pub(crate) struct Order {
    pub(crate) id: u64, pub(crate) since: Instant, pub(crate) face: Arc<crate::css::FontFace>, pub(crate) base: Option<crate::navigation::Location>,
    /// The file, if a script has given it. Then nothing is fetched.
    pub(crate) bytes: Option<Arc<Vec<u8>>>,
}

fn next_number() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    crate::loader::numbered::next(&LAST)
}

impl Plan {
    fn new(mut faces: Vec<PageFace>, before: &Self) -> Self {
        for face in faces.iter_mut().filter(|face| !face.open()) { face.bytes = None; }
        Self::of(next_number(), faces, before.bytes)
    }

    fn of(version: u64, faces: Vec<PageFace>, bytes: usize) -> Self {
        let mut plan = Self { version, faces, families: Vec::new(), bytes, unseen: Default::default() };
        for (index, face) in plan.faces.iter().enumerate().filter(|(_, face)| face.member()) {
            let name = &face.face.family;
            match plan.families.iter_mut().find(|family| same_name(&family.name, name)) {
                Some(family) => family.faces.push(index),
                None => plan.families.push(Family { name: name.clone(), faces: vec![index], reach: Default::default(), lowest: Arc::new(AtomicU32::new(u32::MAX)) }),
            }
        }
        for family in &plan.families { plan.measure(family); }
        plan
    }

    /// Of equal faces the one with the highest place wins.
    fn place(&self, index: usize) -> (usize, usize) { (self.faces[index].rule.layer, index) }

    /// The faces of a family that can have a character. Most plans that come
    /// from another process are never asked.
    fn near<'p>(&'p self, family: &'p Family, character: char) -> impl Iterator<Item = usize> + Clone + 'p {
        family.reach.get_or_init(|| Reach::new(family.faces.iter().map(|&at| (at, self.faces[at].ranges.as_slice())))).near(character)
    }

    fn measure(&self, family: &Family) {
        let lowest = family.faces.iter().map(|&at| &self.faces[at]).filter(|face| face.open())
            .map(|face| face.ranges.first().map_or(0, |range| range.0)).min();
        family.lowest.store(lowest.unwrap_or(u32::MAX), Ordering::Relaxed);
    }
}

impl PageFonts {
    fn family(&self, name: &str) -> Option<&Family> { self.0.families.iter().find(|family| same_name(&family.name, name)) }

    fn set(&self, index: usize, progress: Progress) {
        let Some(face) = self.0.faces.get(index) else { return };
        face.progress.store(progress as u8, Ordering::Relaxed);
        if let Some(family) = self.family(&face.face.family) { self.0.measure(family); }
    }

    /// A copy for the other side. It says what has happened until now.
    pub(crate) fn apart(&self) -> Self {
        let mut plan = (*self.0).clone();
        for face in &mut plan.faces {
            face.progress = Arc::new(AtomicU8::new(face.progress() as u8));
            face.since = Arc::new((*face.since).clone());
            face.asked = Arc::new(AtomicBool::new(face.asked.load(Ordering::Relaxed)));
            face.held = Default::default();
            face.font = face.font.as_ref().map(Drawn::apart);
        }
        for family in &mut plan.families {
            family.lowest = Arc::new(AtomicU32::new(family.lowest.load(Ordering::Relaxed)));
            family.reach = Default::default();
        }
        plan.unseen = Default::default();
        Self(Arc::new(plan))
    }

    /// Tell this side what a copy from the other side knows, and let the copy
    /// share the faces of this side. A face only goes forward, so an older
    /// message changes nothing.
    pub(crate) fn link(&mut self, here: &Self) {
        let known: HashMap<u64, usize> = here.0.faces.iter().enumerate().map(|(index, face)| (face.id, index)).collect();
        let foreign = |face: &PageFace| known.get(&face.id).copied().filter(|&index| !Arc::ptr_eq(&face.progress, &here.0.faces[index].progress));
        if !self.0.faces.iter().any(|face| foreign(face).is_some()) { return; }
        let plan = Arc::make_mut(&mut self.0);
        for face in &mut plan.faces {
            let Some(index) = foreign(face) else { continue };
            let mine = &here.0.faces[index];
            if let Some(since) = face.since.get() { mine.since.get_or_init(|| *since); }
            if face.asked.load(Ordering::Relaxed) { mine.asked.store(true, Ordering::Relaxed); }
            if mine.open() && face.progress() as u8 > mine.progress() as u8 { here.set(index, face.progress()); }
            (face.progress, face.since, face.asked, face.held) = (mine.progress.clone(), mine.since.clone(), mine.asked.clone(), mine.held.clone());
            if let Some(font) = &mut face.font { font.follow(mine.font.as_ref()); }
        }
        // The same plan has the same families, and this side can know their reach.
        if plan.version == here.0.version {
            for (family, mine) in plan.families.iter_mut().zip(&here.0.families) { family.reach = mine.reach.clone(); }
        }
        for family in &plan.families { plan.measure(family); }
    }

    fn replace(&mut self, faces: Vec<PageFace>) { *self = Self(Arc::new(Plan::new(faces, &self.0))); }

    /// Follow the style sheets of the page to the faces that they have now.
    /// Faces that stay keep their fonts and requests. True if one has come,
    /// gone or moved.
    pub(crate) fn follow(&mut self, rules: Vec<FaceRule>) -> bool {
        let rules: Vec<FaceRule> = rules.into_iter().filter(|rule| rule.face.error.is_none()).collect();
        let before = &self.0;
        let sheets = before.faces.iter().take_while(|face| face.standing == Standing::Sheet).count();
        if rules.len() == sheets && rules.iter().zip(&before.faces).all(|(rule, face)| rule.layer == face.rule.layer && rule.continues(&face.rule)) {
            // The next comparison finds the same objects.
            if rules.iter().zip(&before.faces).any(|(rule, face)| !Arc::ptr_eq(&rule.face, &face.rule.face)) {
                for (rule, face) in rules.into_iter().zip(&mut Arc::make_mut(&mut self.0).faces) {
                    if face.changed == 0 { face.face = rule.face.clone(); }
                    face.rule.face = rule.face;
                }
            }
            return false;
        }
        let mut old: Vec<Option<&PageFace>> = before.faces[..sheets].iter().map(Some).collect();
        let mut faces: Vec<PageFace> = rules.into_iter().map(|rule| {
            match old.iter_mut().find(|face| face.is_some_and(|face| rule.continues(&face.rule))).and_then(Option::take) {
                Some(face) => PageFace { rule: FaceRule { layer: rule.layer, ..face.rule.clone() }, ..face.clone() },
                None => PageFace::new(rule, Progress::Unused),
            }
        }).collect();
        // A script can still have the face of a rule that has gone.
        let left = old.into_iter().flatten().map(|face| PageFace { standing: Standing::Loose, ..face.clone() });
        faces.extend(before.faces[sheets..].iter().cloned().chain(left).filter(|face| face.standing == Standing::Added || face.held.strong_count() > 0));
        self.replace(faces);
        true
    }

    /// The faces that remain without those of objects that are gone.
    fn needed(&self) -> impl Iterator<Item = &PageFace> { self.0.faces.iter().filter(|face| face.standing != Standing::Loose || face.held.strong_count() > 0) }

    /// Whether a script can make another face with so many bytes.
    pub(crate) fn room(&self, bytes: usize) -> Result<(), String> {
        if self.needed().filter(|face| face.standing != Standing::Sheet).count() >= MAX_SCRIPT_FACES {
            return Err(format!("The page has {MAX_SCRIPT_FACES} font faces of its scripts."));
        }
        let waiting: usize = self.needed().filter(|face| face.open()).filter_map(|face| face.bytes.as_ref()).map(|bytes| bytes.len()).sum();
        if waiting.saturating_add(bytes) > MAX_SCRIPT_BYTES { return Err("The font data of the page exceeds 16 MiB.".into()); }
        Ok(())
    }

    /// A face that a script makes. Text cannot use it yet.
    pub(crate) fn make(&mut self, face: crate::css::FontFace, base: Option<crate::navigation::Location>, bytes: Option<Vec<u8>>, held: &Arc<()>) -> Result<u64, String> {
        self.room(bytes.as_ref().map_or(0, Vec::len))?;
        let mut faces: Vec<PageFace> = self.needed().cloned().collect();
        let rule = FaceRule { owner: usize::MAX, inline: true, layer: usize::MAX, face: Arc::new(face), base };
        let face = PageFace { standing: Standing::Loose, bytes: bytes.map(Arc::new), held: Arc::downgrade(held), ..PageFace::new(rule, Progress::Unused) };
        let id = face.id;
        faces.push(face);
        self.replace(faces);
        Ok(id)
    }

    /// The object of a script for a face that a style sheet has made.
    pub(crate) fn hold(&mut self, id: u64, held: &Arc<()>) {
        if let Some(index) = self.position(id) { Arc::make_mut(&mut self.0).faces[index].held = Arc::downgrade(held); }
    }

    /// Let text use a face of a script, or take it away again.
    pub(crate) fn admit(&mut self, id: u64, member: bool) {
        let Some(index) = self.position(id).filter(|&index| self.0.faces[index].standing != Standing::Sheet) else { return };
        let mut faces = self.0.faces.clone();
        let mut face = faces.remove(index);
        face.standing = if member { Standing::Added } else { Standing::Loose };
        faces.push(face);
        self.replace(faces);
    }

    /// Give a face other descriptors. It keeps its font.
    pub(crate) fn describe(&mut self, id: u64, face: crate::css::FontFace) {
        let Some(index) = self.position(id) else { return };
        let mut faces = self.0.faces.clone();
        let changed = &mut faces[index];
        (changed.extent, changed.ranges, changed.face, changed.changed) = (face.extent(), Arc::new(merged(&face.ranges)), Arc::new(face), next_number());
        if let Some(font) = changed.font.as_ref().and_then(Drawn::face) { changed.font = Some(Drawn::of(Arc::new(Face::of_page(changed.face.family.clone(), changed.extent, changed.face.measures.apply(&font.font), changed.face.ranges.clone(), changed.face.settings.clone())))); }
        self.replace(faces);
    }

    /// A script needs a face whatever the text shows.
    pub(crate) fn ask(&self, id: u64) {
        let Some(index) = self.position(id) else { return };
        self.0.faces[index].asked.store(true, Ordering::Relaxed);
        if self.0.faces[index].progress() == Progress::Unused { self.set(index, Progress::Wanted); }
    }

    /// Whether a script takes the font also after the time for its text.
    pub(crate) fn asked(&self, id: u64) -> bool { self.position(id).is_some_and(|index| self.0.faces[index].asked.load(Ordering::Relaxed)) }

    /// Whether somebody has to ask for fonts. The faces tell it themselves:
    /// the window can look at a plan that does not have the newest one yet.
    pub(crate) fn waiting(&self) -> bool { self.0.faces.iter().any(|face| face.progress() == Progress::Wanted) }

    /// All faces: those of the style sheets in their order, then the others.
    pub(crate) fn states(&self) -> impl Iterator<Item = FaceState> + '_ {
        self.0.faces.iter().map(PageFace::state)
    }

    /// The faces that text can use, with the last change of their descriptors.
    fn members(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.0.faces.iter().filter(|face| face.member()).map(|face| (face.id, face.changed))
    }

    fn position(&self, id: u64) -> Option<usize> { self.0.faces.iter().position(|face| face.id == id) }
    pub(crate) fn has(&self, id: u64) -> bool { self.position(id).is_some() }

    /// The faces that text needs and that nobody has asked for. The caller
    /// asks for them now.
    pub(crate) fn take_wanted(&self) -> Vec<Order> {
        (0..self.0.faces.len()).filter(|&index| self.0.faces[index].progress() == Progress::Wanted).map(|index| {
            self.set(index, Progress::Loading);
            let face = &self.0.faces[index];
            Order { id: face.id, since: *face.since.get_or_init(Instant::now), face: face.face.clone(), base: face.rule.base.clone(), bytes: face.bytes.clone() }
        }).collect()
    }

    pub(crate) fn source_bytes(&self) -> usize { self.0.bytes }

    /// Remember that a picture leaves out a character that waits.
    pub(crate) fn leave_out(&self, wait: &Wait) {
        if let Ok(mut unseen) = self.0.unseen.lock() {
            if !unseen.iter().any(|known| known.same(wait)) { unseen.push(wait.clone()); }
        }
    }

    /// What the last picture has left out.
    pub(crate) fn take_unseen(&self) -> Vec<Wait> { self.0.unseen.lock().map(|mut unseen| std::mem::take(&mut *unseen)).unwrap_or_default() }

    /// Requests that end without an answer are not made again. True if there
    /// was one.
    pub(crate) fn give_up(&self) -> bool {
        let mut any = false;
        for index in 0..self.0.faces.len() {
            if matches!(self.0.faces[index].progress(), Progress::Wanted | Progress::Loading) { self.set(index, Progress::Failed); any = true; }
        }
        any
    }

    pub(crate) fn failed(&self, id: u64) { if let Some(index) = self.position(id) { self.set(index, Progress::Failed); } }
    pub(crate) fn late(&self, id: u64) { if let Some(index) = self.position(id) { self.set(index, Progress::Late); } }

    pub(crate) fn check(
        &self, families: &[FontFamily], weight: u16, italic: bool, text: &str,
        work: impl FnMut(usize) -> Result<(), String>,
    ) -> Result<bool, String> {
        Ok(self.matching(families, weight, italic, text, work)?.iter().all(|face| matches!(face.progress, Progress::Loaded | Progress::Late)))
    }

    /// The faces that this text can need.
    /// https://drafts.csswg.org/css-font-loading/#find-the-matching-font-faces
    pub(crate) fn matching(
        &self, families: &[FontFamily], weight: u16, italic: bool, text: &str,
        mut work: impl FnMut(usize) -> Result<(), String>,
    ) -> Result<Vec<FaceState>, String> {
        // A missing family has no page face to wait for. Only the chosen
        // style/weight group and its unicode-range overlap matter, not glyphs.
        let mut found = Vec::new();
        if text.is_empty() {
            return Ok(found);
        }
        let wanted = Wanted::new(weight, italic);
        // No rule of a page has the name of a generic family.
        for name in families.iter().filter_map(FontFamily::named) {
            work(self.0.faces.len().saturating_mul(2))?;
            let named = self.0.faces.iter().filter(|face| face.member() && same_name(&face.face.family, name));
            let rank = |face: &PageFace| face.extent.rank(&wanted);
            let Some(best) = named.clone().map(rank).min() else { continue };
            for face in named.filter(|face| rank(face) == best) {
                let mut covers = face.face.ranges.is_empty();
                for ch in text.chars() {
                    if covers { break; }
                    work(face.face.ranges.len())?;
                    covers = face.covers(ch);
                }
                // A family can be named twice.
                if covers && !found.iter().any(|known: &FaceState| known.id == face.id) {
                    found.push(face.state());
                }
            }
        }
        Ok(found)
    }
}

/// The families that text falls back to, after its own ones.
const LAST: [Asked<'static>; 4] = [Asked::Generic(Generic::Serif), Asked::Generic(Generic::SansSerif), Asked::Generic(Generic::Monospace), Asked::Generic(Generic::Math)];

/// Whether a family is the installed font for formulas.
pub(crate) fn is_math(family: Asked<'_>) -> bool {
    match family { Asked::Named(name) => same_name(name, "Cambria Math"), Asked::Generic(generic) => generic == Generic::Math }
}

impl Book {
    /// Empty books keep deterministic bitmap fallback available to engine tests.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Parse the small named set once per process; never enumerate it into JS.
    pub fn system() -> Self {
        let system = system();
        Self { faces: system.faces.iter().map(|face| face.1.1.clone()).collect(), system: Some(system), page_fonts: PageFonts::default() }
    }

    /// The installed fonts as another generation of them.
    #[cfg(test)]
    pub(crate) fn earlier_system() -> Self { Self::with(Arc::new(Installed::load(&Search::new(false), None))) }

    #[cfg(test)]
    fn with(own: Arc<Installed>) -> Self {
        Self { faces: own.faces.iter().map(|face| face.1.1.clone()).collect(), system: Some(own), page_fonts: PageFonts::default() }
    }

    /// Take the newest installed fonts, if this book has nothing else.
    pub(crate) fn follow_system(&mut self) {
        let Some(own) = &self.system else { return };
        if self.page_fonts.0.faces.is_empty() && !Arc::ptr_eq(own, &system()) && self.faces.len() == own.faces.len() && self.faces.iter().zip(&own.faces).all(|(face, own)| Arc::ptr_eq(face, &own.1.1)) { *self = Self::system(); }
    }

    pub fn extend(&mut self, other: &Book) {
        let remaining = 96usize.saturating_sub(self.faces.len());
        self.faces
            .extend(other.faces.iter().take(remaining).cloned());
        if self.system.is_none() { self.system = other.system.clone(); }
        self.page_fonts = other.page_fonts.clone();
    }

    #[cfg(test)]
    pub(crate) fn record_page_face(&mut self, face: crate::css::FontFace, loaded: bool) {
        self.plan_face(FaceRule { owner: 0, inline: true, layer: usize::MAX, face: Arc::new(face), base: None }, if loaded { Progress::Loaded } else { Progress::Failed });
    }

    /// Add a face to the plan of the page. The font of a loaded one has just
    /// been added to this book.
    #[cfg(test)]
    pub(crate) fn plan_face(&mut self, rule: FaceRule, progress: Progress) {
        let face = self.planned(rule, progress);
        self.plan_faces(face);
    }

    /// A face for the plan. It takes the font that came last to this book.
    pub(crate) fn planned(&self, rule: FaceRule, progress: Progress) -> Option<Planned> {
        if rule.face.error.is_some() { return None; }
        let mut face = PageFace::new(rule, progress);
        if progress == Progress::Loaded { face.font = self.faces.last().filter(|last| last.web && last.family == face.face.family).cloned().map(Drawn::of); }
        Some(Planned(face))
    }

    pub(crate) fn plan_faces(&mut self, more: impl IntoIterator<Item = Planned>) {
        let mut faces = self.page_fonts.0.faces.clone();
        faces.extend(more.into_iter().map(|face| face.0));
        self.page_fonts = PageFonts(Arc::new(Plan::new(faces, &self.page_fonts.0)));
    }

    /// Follow the style sheets of the page to the faces that they have now.
    pub(crate) fn replan(&mut self, rules: Vec<FaceRule>) -> bool {
        let changed = self.page_fonts.follow(rules);
        if changed { self.gather(); }
        changed
    }

    /// Take over the faces that the page has now, with the fonts that this book
    /// has for them. True if text can use others than before.
    pub(crate) fn adopt(&mut self, plan: &PageFonts) -> bool {
        // An answer can overtake an older one.
        if plan.0.version < self.page_fonts.0.version { return false; }
        if Arc::ptr_eq(&plan.0, &self.page_fonts.0) { return false; }
        let mut next = (*plan.0).clone();
        let mine = &self.page_fonts.0;
        for face in next.faces.iter_mut().filter(|face| face.font.is_none() && face.progress() == Progress::Loaded) {
            face.font = mine.faces.iter().find(|known| known.id == face.id).and_then(|known| known.font.clone());
        }
        next.bytes = mine.bytes.max(next.bytes);
        let before = self.clone();
        self.page_fonts = PageFonts(Arc::new(next));
        self.gather();
        !self.same_faces(&before)
    }

    /// The fonts of the page stand in the order of its layers and faces,
    /// because later faces win over equal ones.
    fn gather(&mut self) {
        self.faces.retain(|face| !face.web);
        let mut faces: Vec<&PageFace> = self.page_fonts.0.faces.iter().filter(|face| face.member() && face.font.is_some()).collect();
        faces.sort_by_key(|face| face.rule.layer);
        self.faces.extend(faces.into_iter().filter_map(|face| face.font.as_ref()?.face().cloned()));
    }

    pub(crate) fn record_source_bytes(&mut self, bytes: usize) { Arc::make_mut(&mut self.page_fonts.0).bytes = bytes; }

    /// A font has arrived for a face of the plan.
    pub(crate) fn settle(&mut self, order: &Order, font: Arc<Font>) -> Result<(), String> {
        let Some(index) = self.page_fonts.position(order.id) else { return Err("The page has no such face any more.".into()) };
        // A script can have changed the descriptors since.
        let face = self.page_fonts.0.faces[index].face.clone();
        let result = self.page_face(face.family.clone(), face.extent(), face.measures.apply(&font), face.ranges.clone(), face.settings.clone()).map(|font| {
            Arc::make_mut(&mut self.page_fonts.0).faces[index].font = Some(Drawn::of(font));
            self.gather();
        });
        self.page_fonts.set(index, if result.is_ok() { Progress::Loaded } else { Progress::Failed });
        result
    }

    /// Notice which unused faces of the page this text needs, and give the
    /// characters that wait for theirs. Matching works as for loaded faces:
    /// https://www.w3.org/TR/css-fonts-4/#cluster-matching
    pub(crate) fn want(&self, families: &[FontFamily], wanted: &Wanted, text: &str) -> HashMap<char, Wait> {
        let plan = &self.page_fonts.0;
        let mut waits = HashMap::new();
        if plan.families.is_empty() { return waits; }
        let Some(lowest) = plan.families.iter().filter(|family| families.iter().filter_map(FontFamily::named).any(|name| same_name(name, &family.name)))
            .map(|family| family.lowest.load(Ordering::Relaxed)).min().filter(|lowest| *lowest != u32::MAX) else { return waits };
        let mut before = None;
        for character in text.chars().filter(|character| *character as u32 >= lowest) {
            if before.replace(character) == Some(character) || waits.contains_key(&character) { continue; }
            for asked in families {
                let (name, generic) = match asked.asked() { Asked::Named(name) => (name, false), Asked::Generic(kind) => (matching::generic(kind).unwrap_or_default(), true) };
                let Some(family) = self.page_fonts.family(name).filter(|_| !generic) else {
                    if self.faces.iter().any(|face| !(generic && face.web) && face.named(name) && face.supports(character)) || self.system.as_ref().is_some_and(|system| system.on_use.draws(name, character)) { break; }
                    continue;
                };
                let near = plan.near(family, character);
                let best = near.clone().map(|at| (&plan.faces[at], at))
                    .filter(|(face, _)| face.open() && face.covers(character))
                    .min_by_key(|(face, at)| (face.extent.rank(wanted), std::cmp::Reverse(plan.place(*at))));
                let here = near.map(|at| (&plan.faces[at], at))
                    .filter(|(face, _)| face.font.as_ref().and_then(Drawn::face).is_some_and(|font| font.supports(character)))
                    .map(|(face, at)| (face.extent.rank(wanted), std::cmp::Reverse(plan.place(at)))).min();
                let Some((face, at)) = best.filter(|(face, at)| here.is_none_or(|here| (face.extent.rank(wanted), std::cmp::Reverse(plan.place(*at))) < here)) else {
                    if here.is_some() { break; }
                    continue;
                };
                if face.progress() == Progress::Unused {
                    self.page_fonts.set(at, Progress::Wanted);
                }
                let (since, block) = (*face.since.get_or_init(Instant::now), face.face.shown().block());
                if !block.is_zero() { waits.insert(character, Wait { progress: face.progress.clone(), end: since + block }); }
                break;
            }
        }
        waits
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// This book, if the page added a font to those of the system or hides one.
    pub(crate) fn of_page(&self) -> Option<Arc<Self>> {
        (!self.page_fonts.0.faces.is_empty() || self.faces.iter().any(|face| face.web)).then(|| Arc::new(self.clone()))
    }

    pub(crate) fn same_faces(&self, other: &Self) -> bool {
        self.faces.len() == other.faces.len()
            && self.faces.iter().zip(&other.faces).all(|(a, b)| a.is(b))
            // Families without a font in use still hide the installed ones.
            && self.page_fonts.members().eq(other.page_fonts.members())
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

    /// Add a font as the installed one that a keyword stands for.
    #[cfg(test)]
    pub(crate) fn add_installed(&mut self, generic: Generic, font: Arc<Font>) {
        let extent = Extent::new(400, false);
        self.faces.push(Arc::new(Face::new(font, matching::generic(generic).unwrap().into(), extent, extent.nearest(&extent.usual()))));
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

    /// Add a font for a rule of the page.
    pub(crate) fn add_page_font(&mut self, face: &crate::css::FontFace, font: &Arc<Font>) -> Result<(), String> {
        let font = self.page_face(face.family.clone(), face.extent(), face.measures.apply(font), face.ranges.clone(), face.settings.clone())?;
        self.faces.push(font);
        Ok(())
    }

    /// Add a font of the page with all of its weights, widths and slants.
    #[cfg(test)]
    fn add_face(&mut self, family: String, extent: Extent, font: Arc<Font>, ranges: Vec<(u32, u32)>) -> Result<(), String> {
        let face = self.page_face(family, extent, font, ranges, FontSettings::default())?;
        self.faces.push(face);
        Ok(())
    }

    /// What the fonts of the page take, with this one. Faces can share a font.
    fn unpacked(&self, other: Option<&Arc<Font>>) -> usize {
        let loose = self.page_fonts.0.faces.iter().filter(|face| !face.member()).filter_map(|face| face.font.as_ref()).filter_map(Drawn::face);
        let fonts = self.faces.iter().filter(|face| face.web).chain(loose).map(|face| &face.font).chain(other);
        let mut seen = std::collections::HashSet::new();
        fonts.filter(|font| seen.insert(font.file())).map(|font| font.size()).sum()
    }

    /// The same for all that are here now.
    pub(crate) fn unpacked_bytes(&self) -> usize { self.unpacked(None) }

    fn page_face(&self, family: String, extent: Extent, font: Arc<Font>, ranges: Vec<(u32, u32)>, settings: FontSettings) -> Result<Arc<Face>, String> {
        // Faces that only a script knows keep their fonts too.
        let loose = self.page_fonts.0.faces.iter().filter(|face| !face.member() && face.font.is_some()).count();
        if self.faces.iter().filter(|face| face.web).count() + loose >= MAX_WEB_FACES {
            return Err(format!("The page has fonts for {MAX_WEB_FACES} faces."));
        }
        if self.unpacked(Some(&font)) > MAX_DECODED_BYTES { return Err(DECODED_FULL.into()); }
        if family.is_empty()
            || family.len() > 256
            || !extent.valid()
            || ranges.iter().any(|&(a, b)| a > b || b > 0x10ffff)
        {
            return Err("Invalid or oversized font-face descriptor.".into());
        }
        Ok(Arc::new(Face::of_page(family, extent, font, ranges, settings)))
    }

    #[cfg(test)]
    pub fn select(&self, families: &[FontFamily], weight: u16, italic: bool) -> Option<Arc<Face>> {
        self.find(families, &Wanted::new(weight, italic), None)
    }

    #[cfg(test)]
    pub fn resolve(&self, families: &[FontFamily], weight: u16, italic: bool, character: char) -> Option<Arc<Face>> {
        self.find(families, &Wanted::new(weight, italic), Some(character))
    }

    /// The face for a text, or for one character of it.
    pub(crate) fn find(&self, families: &[FontFamily], wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        // Only the math font has most mathematical letters and symbols.
        self.first_of(families.iter().map(FontFamily::asked).chain(LAST), wanted, character).or_else(|| self.other(wanted, character?)).or_else(|| self.last(character?))
    }

    /// Mathematical text uses the "math" family before the text families.
    pub(crate) fn select_math(&self, families: &[FontFamily], wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        self.first_of(families.iter().map(FontFamily::asked).chain([Asked::Generic(Generic::Math)]).chain(LAST), wanted, character).or_else(|| self.other(wanted, character?)).or_else(|| self.last(character?))
    }

    /// The first font of the list that is fit for a text. Its faces are looked
    /// up by these characters.
    pub(crate) fn find_for(&self, families: &[FontFamily], wanted: &Wanted, characters: &[char], fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
        self.find_before_last(families, wanted, characters, fit)
            .or_else(|| characters.iter().find_map(|&character| self.last(character)).filter(|face| fit(face)))
    }

    /// The same without the last choice, which only stands in for characters
    /// that no other font has.
    pub(crate) fn find_before_last(&self, families: &[FontFamily], wanted: &Wanted, characters: &[char], fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
        families.iter().map(FontFamily::asked).chain(LAST)
            .find_map(|family| characters.iter().find_map(|&character| self.first_of(std::iter::once(family), wanted, Some(character)).filter(|face| fit(face))))
            .or_else(|| self.installed(wanted, characters, fit))
    }

    /// An installed font for characters that no font of the list has. A page
    /// font with the name of its family is no such font.
    fn installed(&self, wanted: &Wanted, characters: &[char], fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
        // Most characters that come here are in none of them.
        let known = self.system.as_ref().is_some_and(|system| characters.iter().any(|&character| system.has(character)));
        matching::SYSTEM.iter().filter(|_| known)
            .find_map(|family| characters.iter().find_map(|&character| self.best(family.name, wanted, Some(character), true)).filter(|face| fit(face)))
            .or_else(|| self.eastern(wanted, characters, fit))
    }

    /// The same for the languages that need thousands of letters. The emoji
    /// font keeps its pictures, and signs that a text in another language has.
    fn eastern(&self, wanted: &Wanted, characters: &[char], fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
        let system = self.system.as_ref()?;
        characters.iter().filter(|&&character| !character.is_ascii() && !crate::text_graphemes::picture(character) && !system.has(character))
            .filter(|&&character| eastern::belongs(character, wanted) || self.last(character).is_none())
            .find_map(|&character| eastern::other(&system.on_use, wanted, character, fit))
    }

    fn other(&self, wanted: &Wanted, character: char) -> Option<Arc<Face>> { self.installed(wanted, &[character], &|_| true) }

    /// The last choice for a character, after all fonts of the page and the
    /// installed families. No name leads to this font.
    fn last(&self, character: char) -> Option<Arc<Face>> {
        if character.is_ascii() { return None; }
        self.system.as_ref()?.emoji().filter(|face| face.supports(character))
    }

    fn first_of<'n>(&self, families: impl Iterator<Item = Asked<'n>>, wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        for family in families {
            // A keyword leads to installed fonts, whatever names those of the page have.
            let face = match family {
                Asked::Named(name) => self.best(name, wanted, character, false),
                Asked::Generic(generic) => matching::generic(generic).and_then(|name| self.best(name, wanted, character, true)),
            };
            if face.is_some() { return face; }
            if is_math(family) {
                if let Some(face) = self.math().filter(|face| character.is_none_or(|ch| face.supports(ch))) {
                    return Some(face);
                }
            }
        }
        None
    }

    /// The system font with mathematical layout data, read on first use.
    pub(crate) fn math(&self) -> Option<Arc<Face>> { self.system.as_ref()?.math() }

    fn best(
        &self,
        family: &str,
        wanted: &Wanted,
        character: Option<char>,
        local_only: bool,
    ) -> Option<Arc<Face>> {
        // A family of the page hides the installed one with its name, also when
        // none of its fonts could be loaded. The plan knows which of its faces
        // can have a character.
        if let Some(planned) = self.page_fonts.family(family).filter(|_| !local_only) {
            let plan = &self.page_fonts.0;
            let best = |faces: &mut dyn Iterator<Item = usize>| faces.filter_map(|at| plan.faces[at].font.as_ref().and_then(Drawn::face).map(|font| (font, at)))
                .filter(|(font, _)| character.is_none_or(|character| font.supports(character)))
                .min_by_key(|(font, at)| (font.extent.rank(wanted), std::cmp::Reverse(plan.place(*at)))).map(|(font, _)| font.placed(wanted));
            let best = match character { Some(character) => best(&mut plan.near(planned, character)), None => best(&mut planned.faces.iter().copied()) };
            if best.is_some() { return best; }
        }
        // This book can have a font of the page that is not in the plan yet.
        let has_web = !local_only && (self.page_fonts.family(family).is_some() || self.faces.iter().any(|face| face.web && face.named(family)));
        // Most letters of Chinese, Japanese and Korean text are in none of the
        // small families, in no weight.
        if !has_web && character.zip(self.system.as_ref()).is_some_and(|(character, system)| !system.has(character))
            && matching::SYSTEM.iter().any(|own| own.named(family)) { return None; }
        let found = self.faces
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
            .map(|(_, face)| face);
        // The other fonts of an installed family.
        let rank = found.map(|face| face.extent.rank(wanted));
        let other = || self.system.as_ref()?.on_use.best(family, wanted, character, rank);
        let exact = [Rank::default(); 3];
        if has_web || rank == Some(exact) { None } else { other() }.or_else(|| found.map(|face| face.placed(wanted)))
    }
}

/// Whether a response can hold a font: its status and its media type.
/// https://www.w3.org/TR/css-fonts-4/#font-fetching-requirements
pub(crate) fn check_response(status: u16, headers: &[(String, String)]) -> Result<(), String> {
    if !(200..300).contains(&status) { return Err(format!("HTTP {status}")); }
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) { return Ok(()); }
    let mime = crate::loader::media_type(crate::http::response_content_type(headers).unwrap_or(""));
    if mime.starts_with("font/") || matches!(mime.as_str(), "application/octet-stream" | "application/font-woff" | "application/x-font-woff"
        | "application/font-woff2" | "application/x-font-woff2" | "application/x-font-ttf" | "application/x-font-opentype" | "application/vnd.ms-opentype") {
        return Ok(());
    }
    Err(format!("Font source has unsupported media type {mime}."))
}

/// The usual place of a file in the register, also for a system without a
/// catalog.
#[cfg(windows)]
fn system_fonts() -> Option<PathBuf> { catalog::folder().map(|folder| std::os::windows::ffi::OsStringExt::from_wide(&folder)).map(|folder: std::ffi::OsString| folder.into()) }
#[cfg(not(windows))]
fn system_fonts() -> Option<PathBuf> { Some("/usr/share/fonts/truetype/dejavu".into()) }

/// What tells an installed font from another one in its place.
#[derive(Clone, Debug, PartialEq)]
enum Origin {
    #[cfg(windows)]
    Listed(catalog::Key),
    Named(u64, Option<(Option<std::time::SystemTime>, u64)>),
}

/// What tells the contents of an installed file from others in its place. Each
/// start needs it for every font that it reads, so it is a fast hash and not a
/// cryptographic one: it finds a file that was replaced, and protects nothing.
/// It is only compared inside of one program and never stored.
fn contents(bytes: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write(bytes);
    hasher.write_usize(bytes.len());
    hasher.finish()
}

/// The most threads that read the installed fonts.
const READERS: usize = 4;

/// Where the installed fonts of the register are found: in the catalog of the
/// system, and by the names of their files where it has none.
struct Search {
    #[cfg(windows)]
    catalog: Option<catalog::Catalog>,
}

impl Search {
    /// `fresh` looks for fonts that came or went.
    fn new(fresh: bool) -> Self {
        #[cfg(not(windows))]
        let _ = fresh;
        // A page process asks its window.
        Self { #[cfg(windows)] catalog: if crate::loader::page_files::away() { None } else { catalog::Catalog::open(fresh) } }
    }

    /// What makes the same search in another thread, without a new look at the
    /// fonts. Each thread has its own objects of the catalog.
    fn copies(&self) -> impl Fn() -> Self + Copy + Send {
        #[cfg(windows)]
        let listed = self.catalog.is_some();
        move || Self { #[cfg(windows)] catalog: if listed { catalog::Catalog::open(false) } else { None } }
    }

    fn named(about: &std::fs::Metadata, bytes: &[u8]) -> Origin {
        Origin::Named(about.len(), Some((about.modified().ok(), contents(bytes))))
    }

    /// The identity of a font before its metrics are needed. A listed font is
    /// not read for it: its contents join the identity when a text reads it.
    fn origin(&self, family: &str, style: (u16, bool), file: &str) -> Option<Origin> {
        #[cfg(windows)]
        if let Some(listed) = self.catalog.as_ref().and_then(|catalog| catalog.find(family, style.0, style.1)) {
            return Some(Origin::Listed(listed.unread()));
        }
        #[cfg(not(windows))]
        let _ = (family, style);
        let path = system_fonts()?.join(file);
        let about = std::fs::metadata(&path).ok()?;
        let bytes = crate::navigation::read_limited(&path, crate::font::MAX_INSTALLED_BYTES).ok()?;
        Some(Self::named(&about, &bytes))
    }

    /// The character map of a font, without the rest of its file.
    fn map(&self, family: &str, style: (u16, bool), file: &str) -> Option<crate::font::Map> {
        if crate::loader::page_files::away() { return crate::loader::page_files::letters(listed((family, style, file))?)?.map(); }
        self.with_parts(family, style, file, crate::font::Map::read)
    }

    /// Reads parts of the file of a font, which has this number there.
    fn with_parts<T>(&self, family: &str, style: (u16, bool), file: &str, read: impl FnOnce(&dyn Fn(u64, usize) -> Option<Vec<u8>>, usize) -> Option<T>) -> Option<T> {
        #[cfg(windows)]
        if let Some(listed) = self.catalog.as_ref().and_then(|catalog| catalog.find(family, style.0, style.1)) {
            return read(&|at, size| listed.part(at, size), listed.index());
        }
        #[cfg(not(windows))]
        let _ = (family, style);
        let file = std::cell::RefCell::new(std::fs::File::open(system_fonts()?.join(file)).ok()?);
        read(&|at, size| {
            use std::io::{Read, Seek};
            let mut bytes = Vec::new();
            file.borrow_mut().seek(std::io::SeekFrom::Start(at)).ok()?;
            file.borrow_mut().by_ref().take(size as u64).read_to_end(&mut bytes).ok()?;
            Some(bytes).filter(|bytes| bytes.len() == size)
        }, 0)
    }

    /// A font by its family, weight and slant, or by its file. `read` gets the
    /// bytes and the place in them. A font that has the same origin as `known`
    /// is not parsed again.
    fn font<T: Clone>(&self, family: &str, style: (u16, bool), file: &str, known: Option<&(Origin, T)>, read: impl Fn(&[u8], usize) -> Option<T>) -> Option<(Origin, T)> {
        if crate::loader::page_files::away() {
            let FontFile { origin, bytes, index } = crate::loader::page_files::font(listed((family, style, file))?)?;
            return read(&bytes, index).map(|font| (origin, font));
        }
        // A font that is there but cannot be read now, such as one that is
        // being replaced, leaves the known one.
        let mut kept = None;
        #[cfg(windows)]
        if let Some(listed) = self.catalog.as_ref().and_then(|catalog| catalog.find(family, style.0, style.1)) {
            let index = listed.index();
            if let Some((key, bytes)) = listed.read_keyed() {
                let origin = Origin::Listed(key);
                if let Some(known) = known.filter(|known| known.0 == origin) { return Some(known.clone()); }
                if let Some(font) = read(&bytes, index) { return Some((origin, font)); }
            }
            kept = known.cloned();
        }
        #[cfg(not(windows))]
        let _ = (family, style);
        let Some(path) = system_fonts().map(|folder| folder.join(file)) else { return kept };
        let Ok(about) = std::fs::metadata(&path) else { return kept };
        let Ok(bytes) = crate::navigation::read_limited(&path, crate::font::MAX_INSTALLED_BYTES) else { return known.cloned() };
        let origin = Self::named(&about, &bytes);
        if let Some(known) = known.filter(|known| known.0 == origin) { return Some(known.clone()); }
        read(&bytes, 0).map(|font| (origin, font)).or_else(|| known.cloned())
    }
}

/// The fonts that a page reads only when a text needs them.
fn on_need() -> impl Iterator<Item = sides::Name> {
    #[cfg(windows)]
    let late = [MATH, EMOJI];
    #[cfg(not(windows))]
    let late = [MATH];
    late.into_iter().map(|(family, file)| (family, (400, false), file)).chain(on_use::FONTS.iter().map(|own| (own.family, own.style, own.file)))
}

/// The number of a font in that list.
fn listed(name: (&str, (u16, bool), &str)) -> Option<usize> { on_need().position(|own| own == name) }

/// The file of an installed font, for a page process.
pub(crate) struct FontFile { origin: Origin, bytes: Vec<u8>, index: usize }

impl FontFile {
    /// The font with this number in the list.
    pub(crate) fn read(number: usize) -> Option<Self> {
        let (family, style, file) = on_need().nth(number)?;
        let (origin, (bytes, index)) = Search::new(false).font(family, style, file, None, |bytes, index| Some((bytes.to_vec(), index)))?;
        Some(Self { origin, bytes, index })
    }
}

/// The parts of a font file that tell which characters it has.
pub(crate) struct FontLetters { parts: Vec<(u64, Vec<u8>)>, index: usize }

impl FontLetters {
    pub(crate) fn read(number: usize) -> Option<Self> {
        let (family, style, file) = on_need().nth(number)?;
        Search::new(false).with_parts(family, style, file, |part, index| {
            let parts = std::cell::RefCell::new(Vec::new());
            crate::font::Map::read(&|at, size| {
                let bytes = part(at, size)?;
                parts.borrow_mut().push((at, bytes.clone()));
                Some(bytes)
            }, index)?;
            Some(Self { parts: parts.into_inner(), index })
        })
    }

    fn map(&self) -> Option<crate::font::Map> {
        crate::font::Map::read(&|at, size| self.parts.iter().find(|part| part.0 == at && part.1.len() == size).map(|part| part.1.clone()), self.index)
    }
}

/// A font that is read when a text first needs it.
#[derive(Clone, Debug, Default)]
struct Late { origin: Option<Origin>, face: OnceLock<Option<Arc<Face>>> }

/// The installed fonts that text can use, as they were at one time. Pages keep
/// theirs when a newer generation replaces it.
#[derive(Debug)]
pub(crate) struct Installed {
    /// By the family in the register and its regular, bold, italic or bold
    /// italic font.
    faces: Vec<((usize, usize), (Origin, Arc<Face>))>,
    math: Late,
    emoji: Late,
    on_use: on_use::OnUse,
    /// The characters that the families have, by planes of 65,536 and by blocks
    /// of 256. Most texts need one plane.
    blocks: [OnceLock<Box<[OnceLock<[u64; 4]>; 256]>>; 17],
    /// What the other side gets of these fonts, or what they are opened from.
    sealed: OnceLock<Sealed<Installed>>,
}

#[cfg(windows)]
const MATH: (&str, &str) = ("Cambria Math", "cambria.ttc");
#[cfg(not(windows))]
const MATH: (&str, &str) = ("DejaVu Math TeX Gyre", "DejaVuMathTeXGyre.ttf");
#[cfg(windows)]
const EMOJI: (&str, &str) = ("Segoe UI Emoji", "seguiemj.ttf");

impl Installed {
    fn none() -> Self { Self { faces: Vec::new(), math: Late::default(), emoji: Late::default(), on_use: Default::default(), blocks: Default::default(), sealed: OnceLock::new() } }

    fn load(search: &Search, before: Option<&Self>) -> Self {
        let places: Vec<(usize, usize)> = matching::SYSTEM.iter().enumerate()
            .flat_map(|(family, own)| (0..own.files.len()).filter(|&style| !own.files[style].is_empty()).map(move |style| (family, style))).collect();
        let face = |search: &Search, place: (usize, usize)| {
            let ((family, style), own) = (place, &matching::SYSTEM[place.0]);
            let (weight, italic) = (if style % 2 == 1 { 700 } else { 400 }, style >= 2);
            let known = before.and_then(|before| before.faces.iter().find(|face| face.0 == (family, style))).map(|face| &face.1);
            search.font(own.name, (weight, italic), own.files[style], known, |bytes, index| {
                let extent = Extent::new(weight, italic);
                let mut face = Face::new(Arc::new(Font::parse_index(bytes, index).ok()?), own.name.into(), extent, extent.nearest(&Wanted::new(weight, italic)));
                face.aliases = own.aliases.iter().map(|alias| (*alias).to_owned()).collect();
                Some(Arc::new(face))
            })
        };
        // The fonts do not depend on each other, and reading them is most of
        // the time that the browser takes to start.
        let (next, found) = (std::sync::atomic::AtomicUsize::new(0), Mutex::new(Vec::new()));
        let work = &|search: &Search| while let Some(&place) = places.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            // A file that is missing or damaged leaves the other ones in use.
            if let Some(face) = face(search, place) { found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((place, face)); }
        };
        let helpers = std::thread::available_parallelism().map_or(1, |count| count.get()).min(READERS) - 1;
        let copy = search.copies();
        std::thread::scope(|scope| {
            for _ in 0..helpers {
                // Without a further thread this one does all of the work.
                let _ = std::thread::Builder::new().name("fonts".into()).spawn_scoped(scope, move || work(&copy()));
            }
            work(search);
        });
        let mut faces = found.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        faces.sort_unstable_by_key(|face| face.0);
        let late = |(family, file): (&str, &str), known: Option<&Late>| {
            let origin = search.origin(family, (400, false), file);
            known.filter(|known| known.origin == origin).cloned().unwrap_or_else(|| Late { origin, ..Late::default() })
        };
        Self {
            faces,
            math: late(MATH, before.map(|before| &before.math)),
            #[cfg(windows)]
            emoji: late(EMOJI, before.map(|before| &before.emoji)),
            #[cfg(not(windows))]
            emoji: Late::default(),
            on_use: on_use::OnUse::find(search, before.map(|before| &before.on_use)),
            ..Self::none()
        }
    }

    /// Whether both have the same fonts.
    fn same(&self, other: &Self) -> bool {
        self.faces.iter().map(|face| (face.0, &face.1.0)).eq(other.faces.iter().map(|face| (face.0, &face.1.0)))
            && (&self.math.origin, &self.emoji.origin) == (&other.math.origin, &other.emoji.origin) && self.on_use.same(&other.on_use)
    }

    /// Whether one of the families has a character. Each block of 256
    /// characters asks them once.
    fn has(&self, character: char) -> bool {
        let code = character as u32;
        let plane = self.blocks[code as usize >> 16].get_or_init(|| Box::new([const { OnceLock::new() }; 256]));
        let block = plane[code as usize >> 8 & 255].get_or_init(|| {
            let mut known = [0; 4];
            for low in 0..256 {
                let own = char::from_u32(code & !255 | low);
                if own.is_some_and(|own| self.faces.iter().any(|(_, face)| face.1.supports(own))) { known[low as usize >> 6] |= 1 << (low & 63); }
            }
            known
        });
        block[code as usize >> 6 & 3] >> (code & 63) & 1 != 0
    }

    fn late(late: &Late, (family, file): (&'static str, &'static str), read: impl Fn(&[u8], usize) -> Option<Font>) -> Option<Arc<Face>> {
        late.face.get_or_init(|| sides::face_once((family, (400, false), file), late.origin.as_ref(), || {
            let font = Search::new(false).font(family, (400, false), file, None, |bytes, index| read(bytes, index).map(Arc::new))?.1;
            let extent = Extent::new(400, false);
            Some(Face::new(font, family.into(), extent, extent.nearest(&Wanted::new(400, false))))
        })).clone()
    }

    /// The font with mathematical layout data.
    fn math(&self) -> Option<Arc<Face>> { Self::late(&self.math, MATH, |bytes, index| {
        if index == 0 { Font::parse_math(bytes) } else { Font::parse_index(bytes, index) }.ok().filter(|font| font.math_data().is_some())
    }) }

    /// The emoji font of Windows.
    #[cfg(windows)]
    fn emoji(&self) -> Option<Arc<Face>> { Self::late(&self.emoji, EMOJI, |bytes, index| Font::parse_index(bytes, index).ok()) }
    #[cfg(not(windows))]
    fn emoji(&self) -> Option<Arc<Face>> { None }
}

type Generation = Mutex<Option<Sealed<Installed>>>;
static SYSTEM: Generation = Mutex::new(None);

/// The newest generation of the installed fonts, for this thread. A page
/// process has the one of its window.
fn system() -> Arc<Installed> {
    if !crate::loader::page_files::away() { return newest(&SYSTEM); }
    crate::loader::page_files::installed().map_or_else(|| Arc::new(Installed::none()), |fonts| fonts.0.here())
}

/// The installed fonts on their way to a page process.
pub(crate) struct SystemFonts(Sealed<Installed>);

impl SystemFonts { pub(crate) fn newest() -> Self { Self(present(&SYSTEM)) } }

fn newest(generation: &Generation) -> Arc<Installed> { present(generation).here() }

fn present(generation: &Generation) -> Sealed<Installed> {
    let mut newest = generation.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    newest.get_or_insert_with(|| Sealed::of(Installed::load(&Search::new(false), None))).clone()
}

/// Look at the installed fonts again. A changed set replaces the present one
/// as a whole once all of it is read, and shares the fonts that stayed.
fn renew(generation: &Generation, search: &Search) -> bool {
    let before = present(generation);
    let next = Installed::load(search, Some(before.found()));
    if next.same(before.found()) { return false; }
    sides::forget(&next);
    *generation.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Sealed::of(next));
    true
}

/// The system has told that its fonts changed. It can say so many times in a
/// row, and once per window.
#[cfg(windows)]
pub(crate) fn follow_changes() {
    #[derive(PartialEq)]
    enum Work { None, Looking, Again }
    static WORK: Mutex<Work> = Mutex::new(Work::None);
    let work = || WORK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    {
        let mut work = work();
        if *work != Work::None { *work = Work::Again; return; }
        *work = Work::Looking;
    }
    let look = move || loop {
        renew(&SYSTEM, &Search::new(true));
        let mut work = work();
        *work = if *work == Work::Again { Work::Looking } else { Work::None };
        if *work == Work::None { return; }
    };
    if std::thread::Builder::new().name("installed-fonts".into()).spawn(look).is_err() { *work() = Work::None; }
}

#[cfg(all(test, windows))]
#[path = "fonts_installed_tests.rs"]
mod installed_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[cfg(windows)]
    pub(crate) const ON_NEED: usize = 2 + on_use::FONTS.len();
    /// Whether the letters are those of the font, and some of both are there.
    #[cfg(windows)]
    pub(crate) fn same_letters(letters: &FontLetters, file: &FontFile, characters: &[char]) {
        assert_eq!(letters.index, file.index);
        let extent = Extent::new(400, false);
        let font = Face::new(Arc::new(Font::parse_installed(&file.bytes, file.index).unwrap()), "A".into(), extent, extent.nearest(&Wanted::new(400, false)));
        let map = letters.map().unwrap();
        let has: Vec<bool> = characters.iter().map(|character| map.has(*character)).collect();
        assert_eq!(has, characters.iter().map(|character| font.supports(*character)).collect::<Vec<_>>());
        assert!(has.contains(&true) && has.contains(&false));
        assert!(letters.parts.iter().map(|part| part.1.len()).sum::<usize>() < file.bytes.len());
    }
    /// Page and window each keep their own records of the faces.
    #[test]
    fn page_fonts_cross_as_facts_and_an_older_message_changes_nothing() {
        let faces = crate::css::font_faces("@font-face{font-family:A;src:url(/a)}@font-face{font-family:B;src:url(/b)}");
        let rules = faces.into_iter().map(|face| FaceRule { owner: 1, inline: true, layer: usize::MAX, face: Arc::new(face), base: None }).collect();
        let mut page = Book::empty();
        page.replan(rules);
        let window = page.sent().open(None);
        let ids: Vec<u64> = page.page_fonts.states().map(|state| state.id).collect();
        let progress = |book: &Book| book.page_fonts.states().map(|state| state.progress).collect::<Vec<_>>();
        let tell = |message: &Book, side: &Book| message.page_fonts.clone().link(&side.page_fonts);

        // Text of the page needs a face, and a script asks for it.
        let waits = page.want(&["A".into()], &Wanted::new(400, false), "x");
        page.page_fonts.ask(ids[0]);
        let wait = &waits[&'x'];
        assert!(wait.hides());
        assert_eq!(progress(&page), [Progress::Wanted, Progress::Unused]);
        assert_eq!(progress(&window), [Progress::Unused, Progress::Unused]);
        let request = page.sent().open(None);
        tell(&request, &window);
        assert!(window.page_fonts.asked(ids[0]) && !window.page_fonts.asked(ids[1]));
        let orders = window.page_fonts.take_wanted();
        assert_eq!(orders.iter().map(|order| order.id).collect::<Vec<_>>(), [ids[0]]);
        assert_eq!(Some(orders[0].since), page.page_fonts.0.faces[0].since.get().copied());
        // The page says it again until it knows more. Nobody asks twice.
        assert!(page.page_fonts.waiting());
        tell(&request, &window);
        assert!(window.page_fonts.take_wanted().is_empty());

        let loading = window.sent().open(None);
        window.page_fonts.failed(ids[0]);
        assert!(wait.hides(), "nobody has told the page yet");
        tell(&window.sent().open(None), &page);
        tell(&loading, &page);
        assert_eq!(progress(&page), [Progress::Failed, Progress::Unused]);
        assert!(!wait.hides() && !page.page_fonts.waiting());
        assert!(page.want(&["A".into()], &Wanted::new(400, false), "x").is_empty());
    }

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
    fn a_page_and_its_text_set_the_axes_of_a_font() {
        let rule = |text: &str| crate::css::font_faces(&format!("@font-face{{font-family:F;src:url(a.ttf);{text}}}")).remove(0);
        let font = Arc::new(Font::parse(&crate::font::tests::variable_fixture()).unwrap());
        let find = |descriptors: &str, weight: u16, own: &str| {
            let mut book = Book::empty();
            book.add_page_font(&rule(descriptors), &font).unwrap();
            let mut settings = FontSettings::default();
            assert!(settings.read("font-variation-settings", own));
            let (families, settings) = (["F".into()], settings.shared());
            let find = || book.find(&families, &Wanted::new(weight, false), None).unwrap().varied(settings.as_ref());
            assert!(Arc::ptr_eq(&find(), &find()));
            find()
        };
        let advance = |descriptors: &str, weight: u16, own: &str| (find(descriptors, weight, own).font.advance(2, 100.0) * 10.0).round() / 10.0;
        let all = "font-weight:100 900";
        // The weight comes first, then the rule of the page, then the text.
        assert_eq!([400, 650, 800].map(|weight| advance(all, weight, "normal")), [68.0, 73.0, 76.0]);
        assert_eq!([400, 650, 800].map(|weight| advance(all, weight, "'wght' 650")), [73.0; 3]);
        let set = "font-weight:100 900;font-variation-settings:'wght' 800";
        assert_eq!((advance(set, 400, "normal"), advance(set, 650, "normal"), advance(set, 400, "'wght' 650"), advance("font-variation-settings:'wght' 800", 400, "normal")), (76.0, 76.0, 73.0, 76.0));
        // Values stay within the axis, and other names do nothing.
        assert_eq!((advance(all, 400, "'wght' 5000"), advance(all, 400, "'wght' 900")), (78.0, 78.0));
        assert_eq!((advance(all, 650, "'WGHT' 900, 'opsz' 12"), advance(all, 400, "'opsz' 12, 'wght' 650")), (73.0, 73.0));
        // They do not take part in the choice of a face, or in how it is made bold.
        let heavy = find(all, 400, "'wght' 900");
        assert!(heavy.place.weight == 400 && !heavy.embolden(&Wanted::new(400, false)) && heavy.supports('A') && heavy.web);
        assert!(find("", 700, "'wght' 900").embolden(&Wanted::new(700, false)));
        // Fonts without axes stay the same.
        let mut book = Book::empty();
        book.add_page_font(&rule("font-variation-settings:'wght' 800"), &Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
        let mut settings = FontSettings::default();
        settings.read("font-variation-settings", "'wght' 650");
        assert!(Arc::ptr_eq(&book.faces[0].varied(settings.clone().shared().as_ref()), &book.faces[0]) && book.faces[0].instances.lock().unwrap().is_empty());
        // Changing texts cannot fill the memory.
        let mut book = Book::empty();
        book.add_page_font(&rule(all), &font).unwrap();
        for weight in 100..200 {
            settings.read("font-variation-settings", &format!("'wght' {weight}"));
            book.faces[0].varied(settings.clone().shared().as_ref());
        }
        assert_eq!(book.faces[0].instances.lock().unwrap().len(), MAX_INSTANCES);
    }

    #[test]
    fn a_named_instance_counts_after_the_weight_and_before_single_axes() {
        let font = Arc::new(Font::parse(&crate::font::tests::named_fixture()).unwrap());
        let advance = |descriptors: &str, weight: u16, own: &str| {
            let rule = crate::css::font_faces(&format!("@font-face{{font-family:F;src:url(a.ttf);{descriptors}}}")).remove(0);
            let mut book = Book::empty();
            book.add_page_font(&rule, &font).unwrap();
            let mut settings = FontSettings::default();
            assert!(settings.read("font-variation-settings", own));
            (book.find(&["F".into()], &Wanted::new(weight, false), None).unwrap().varied(settings.shared().as_ref()).font.advance(2, 100.0) * 10.0).round() / 10.0
        };
        let heavy = "font-weight:100 900;font-named-instance:'heavy'";
        assert_eq!([400, 650, 100].map(|weight| advance(heavy, weight, "normal")), [78.0; 3]);
        assert_eq!((advance("font-named-instance:'Schwer'", 400, "normal"), advance("font-named-instance:'MIDDLE'", 400, "normal")), (78.0, 73.0));
        // A string is a name, also when it is that of the keyword, and values stay within the axis.
        assert_eq!(advance("font-named-instance:'auto'", 400, "normal"), 78.0);
        // The other settings of the rule count more, in any order, and those of the text most.
        assert_eq!(advance("font-variation-settings:'wght' 800;font-named-instance:'Heavy'", 400, "normal"), 76.0);
        assert_eq!((advance(heavy, 400, "'wght' 650"), advance(heavy, 400, "'opsz' 1")), (73.0, 78.0));
        // Without an instance of the name the weight decides, as with "auto".
        for other in ["'Light'", "'none'", "''", "auto"] {
            assert_eq!([400, 650].map(|weight| advance(&format!("font-weight:100 900;font-named-instance:{other}"), weight, "normal")), [68.0, 73.0], "{other}");
        }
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

    /// The fonts of a page whose faces are not loaded yet.
    pub(crate) fn unloaded(source: &str) -> Book {
        let mut book = Book::empty();
        assert!(book.replan(crate::css::font_faces(source).into_iter().map(rule).collect()));
        book
    }

    fn rule(face: crate::css::FontFace) -> FaceRule { FaceRule { owner: 1, inline: true, layer: usize::MAX, face: Arc::new(face), base: None } }

    /// What the other side gets, which shares no memory with this one.
    fn sent<T: crate::wire::Wire>(side: crate::loader::numbered::Side, value: &T) -> T {
        let mut bytes = crate::wire::Output::of(side);
        value.write(&mut bytes);
        crate::wire::read_whole(bytes, T::read)
    }

    #[test]
    fn a_font_plan_and_its_changes_survive_as_bytes() {
        let (side, families) = (crate::loader::numbered::Side::new(), ["F".into()]);
        let mut window = Book::empty();
        assert!(window.replan(crate::css::font_faces("@font-face{font-family:F;src:url(a)}@font-face{font-family:G;src:url(b)}").into_iter().map(rule).collect()));
        // The page finds out that its text needs a face, and the window hears of it.
        let page = sent(side, &window);
        assert!(window.same_faces(&page));
        page.want(&families, &Wanted::new(400, false), "A");
        assert!(page.page_fonts.waiting() && !window.page_fonts.waiting());
        sent(side, &page.page_fonts).link(&window.page_fonts);
        let orders = window.page_fonts.take_wanted();
        assert_eq!((orders.len(), &*orders[0].face.family), (1, "F"));
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        window.settle(&orders[0], font).unwrap();
        // The page gets a face of its own for the loaded font, and none looks changed.
        let mut page = sent(side, &window);
        assert!(!Arc::ptr_eq(&window.faces[0], &page.faces[0]) && window.faces[0].font.file() != page.faces[0].font.file());
        assert!(window.same_faces(&sent(side, &page)) && page.same_faces(&sent(side, &window)));
        assert_eq!(page.page_fonts.states().map(|state| state.progress).collect::<Vec<_>>(), [Progress::Loaded, Progress::Unused]);
        // Only a new change of the descriptors looks like one.
        let id = page.page_fonts.states().nth(1).unwrap().id;
        let same = (*page.page_fonts.states().nth(1).unwrap().face).clone();
        page.page_fonts.describe(id, same.clone());
        let plan = sent(side, &page.page_fonts);
        assert!(window.adopt(&plan) && !window.adopt(&plan) && !window.adopt(&sent(side, &sent(side, &plan))));
        page.page_fonts.describe(id, same);
        assert!(window.adopt(&sent(side, &page.page_fonts)));
        // A rule that is read again does not take the place of such a change.
        let changed = crate::css::FontFace { family: "H".into(), ..(*page.page_fonts.states().nth(1).unwrap().face).clone() };
        page.page_fonts.describe(id, changed);
        let mut page = sent(side, &page.page_fonts);
        let rules = || crate::css::font_faces("@font-face{font-family:F;src:url(a)}@font-face{font-family:G;src:url(b)}").into_iter().map(rule).collect();
        assert!(!page.follow(rules()) && !page.follow(rules()));
        assert_eq!(page.states().map(|state| state.face.family.clone()).collect::<Vec<_>>(), ["F", "H"]);
    }

    #[test]
    fn faces_that_stay_in_the_page_keep_their_fonts() {
        let font = || Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let place = |name: &str| crate::navigation::address(&format!("https://example.test/{name}/"), &crate::navigation::Location::home()).unwrap();
        let rules = |source: &str, owner: usize, base: Option<&str>| crate::css::font_faces(source).into_iter()
            .map(|face| FaceRule { owner, inline: base.is_none(), layer: usize::MAX, face: Arc::new(face), base: Some(place(base.unwrap_or("page"))) }).collect::<Vec<_>>();
        let (one, two) = ("@font-face{font-family:F;src:url(a)}", "@font-face{font-family:F;src:url(b)}");
        let families = ["F".into()];
        let ask = |book: &Book| { book.want(&families, &Wanted::new(400, false), "A"); book.page_fonts.take_wanted() };
        let mut book = Book::empty();
        assert!(!book.replan(Vec::new()) && book.replan(rules(one, 1, None)));
        let first = ask(&book);
        let a = font();
        book.settle(&first[0], a.clone()).unwrap();
        let shown = |book: &Book| book.select(&families, 400, false).map(|face| face.font.clone());
        let is = |book: &Book, font: &Arc<Font>| shown(book).is_some_and(|shown| Arc::ptr_eq(&shown, font));
        // A new name of the page is not a new base for a sheet inside of it.
        let mut moved = rules(one, 1, None);
        moved[0].base = Some(place("other"));
        let before = book.clone();
        assert!(!book.replan(moved) && book.same_faces(&before) && ask(&book).is_empty() && is(&book, &a));
        // A later face is wanted at once, and wins when it is there.
        let both = || rules(one, 1, None).into_iter().chain(rules(two, 2, Some("sheet"))).collect::<Vec<_>>();
        assert!(book.replan(both()) && !book.replan(both()) && !book.same_faces(&before) && is(&book, &a));
        let second = ask(&book);
        assert_eq!((second.len(), second[0].base.clone()), (1, Some(place("sheet"))));
        // It stays on its way while the sheet before it goes and comes back.
        assert!(book.replan(rules(two, 2, Some("sheet"))) && shown(&book).is_none() && ask(&book).is_empty());
        assert!(!book.page_fonts.has(first[0].id) && book.page_fonts.has(second[0].id));
        assert!(book.settle(&first[0], a.clone()).is_err() && shown(&book).is_none());
        let b = font();
        book.settle(&second[0], b.clone()).unwrap();
        assert!(is(&book, &b) && book.replan(both()) && is(&book, &b));
        // The face in front comes after the other one in time only.
        assert!(ask(&book).is_empty());
        // The order of the sheets decides.
        let turned = rules(two, 2, Some("sheet")).into_iter().chain(rules(one, 1, None)).collect::<Vec<_>>();
        assert!(book.replan(turned));
        let again = ask(&book);
        assert_eq!(again.len(), 1);
        book.settle(&again[0], a.clone()).unwrap();
        assert!(is(&book, &a) && book.replan(both()) && is(&book, &b));
        // The same sheet from another place names other files.
        assert!(book.replan(rules(two, 2, Some("elsewhere"))) && shown(&book).is_none());
        assert!(book.replan(Vec::new()) && book.of_page().is_none());
    }

    #[test]
    fn text_wants_the_unused_faces_that_match_it_best() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let mut book = Book::empty();
        let source = "@font-face{font-family:F;src:url(a)}@font-face{font-family:F;font-weight:700;src:url(b)}
            @font-face{font-family:F;src:url(c);unicode-range:U+56}@font-face{font-family:G;font-display:optional;src:url(d)}
            @font-face{font-family:F;font-display:SWAP;font-display:later;src:url(e);unicode-range:U+100-200}";
        let faces = crate::css::font_faces(source);
        assert_eq!(faces.iter().map(|face| face.display).collect::<Vec<_>>(), [Display::Auto, Display::Auto, Display::Auto, Display::Optional, Display::Swap]);
        for face in faces { book.plan_face(rule(face), Progress::Unused); }
        let plan = book.page_fonts.clone();
        let asked = |book: &Book, families: &[&str], weight: u16, text: &str| {
            let families: Vec<FontFamily> = families.iter().map(|name| (*name).into()).collect();
            book.want(&families, &Wanted::new(weight, false), text);
            plan.take_wanted()
        };
        let index = |orders: &[Order]| orders.iter().map(|order| ["a", "b", "c", "d", "e"].iter()
            .position(|name| matches!(&order.face.sources[0], crate::css::FontSource::Url { url, .. } if url == name)).unwrap()).collect::<Vec<_>>();
        let id = |at: usize| plan.0.faces[at].id;
        assert!(asked(&book, &["Other"], 400, "AV").is_empty() && asked(&book, &["F"], 400, "").is_empty());
        let first = asked(&book, &["f", "G"], 400, "A");
        assert_eq!(index(&first), [0]);
        // It is on its way, and the next family is not needed.
        assert!(asked(&book, &["F", "G"], 400, "AAA").is_empty());
        book.settle(&first[0], font.clone()).unwrap();
        // An equal face that comes later in the page wins for its characters.
        crate::text::FontSpec::new(&book, &["F".into()], 400, false, 16.0).unwrap().shape("AV");
        let second = plan.take_wanted();
        assert_eq!(index(&second), [2]);
        assert_eq!(index(&asked(&book, &["F"], 700, "A")), [1]);
        // A face that fails leaves its text to the next family.
        plan.failed(id(1));
        assert_eq!(index(&asked(&book, &["F"], 400, "\u{150}")), [4]);
        plan.failed(id(4));
        assert_eq!(index(&asked(&book, &["F", "G"], 400, "\u{150}")), [3]);
        plan.give_up();
        assert!(asked(&book, &["F", "G"], 400, "AV\u{150}").is_empty());
        // The late face keeps its place in the page.
        let mut other = Book::empty();
        for face in crate::css::font_faces("@font-face{font-family:F;src:url(a)}@font-face{font-family:F;src:url(b)}") { other.plan_face(rule(face), Progress::Unused); }
        other.want(&["F".into()], &Wanted::new(400, false), "A");
        let last = other.page_fonts.take_wanted();
        assert_eq!(index(&last), [1]);
        let copy = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        other.settle(&last[0], copy.clone()).unwrap();
        let first = Order { id: other.page_fonts.0.faces[0].id, ..last[0].clone() };
        other.settle(&first, font).unwrap();
        assert!(Arc::ptr_eq(&other.select(&["F".into()], 400, false).unwrap().font, &copy));
    }

    #[test]
    fn of_equal_faces_the_one_in_the_last_layer_wins() {
        let font = || Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let page = crate::navigation::Location::home();
        let rules = |sheet: &str| super::rules(&crate::css::faces_of([(1, sheet)].into_iter(), Default::default(), None), &HashMap::new(), &page);
        let (a, b) = ("@font-face{font-family:F;src:url(a)}", "@font-face{font-family:F;src:url(b)}");
        let used = |book: &Book| {
            book.want(&["F".into()], &Wanted::new(400, false), "A");
            book.page_fonts.take_wanted()
        };
        let name = |order: &Order| match &order.face.sources[0] { crate::css::FontSource::Url { url, .. } => url.clone(), source => panic!("{source:?}") };
        for (sheet, wins) in [
            (format!("{a}{b}"), "b"), (format!("{a}@layer x{{{b}}}"), "a"), (format!("@layer y,x;@layer x{{{a}}}@layer y{{{b}}}"), "a"),
            (format!("@layer x{{{a}}}@layer y{{{b}}}"), "b"),
        ] {
            let mut book = Book::empty();
            assert!(book.replan(rules(&sheet)));
            let orders = used(&book);
            assert_eq!(orders.iter().map(name).collect::<Vec<_>>(), [wins], "{sheet}");
            // The other one does not replace it when it has a font too.
            let first = font();
            book.settle(&orders[0], first.clone()).unwrap();
            for index in 0..2 {
                let other = Order { id: book.page_fonts.0.faces[index].id, ..orders[0].clone() };
                if other.id != orders[0].id { book.settle(&other, font()).unwrap(); }
            }
            assert!(Arc::ptr_eq(&book.select(&["F".into()], 400, false).unwrap().font, &first), "{sheet}");
        }
        // Another order of the layers asks for no font again.
        let mut book = Book::empty();
        book.replan(rules(&format!("@layer x{{{a}}}@layer y{{{b}}}")));
        let orders = used(&book);
        let second = font();
        book.settle(&orders[0], second.clone()).unwrap();
        assert!(book.replan(rules(&format!("@layer y,x;@layer x{{{a}}}@layer y{{{b}}}"))));
        let orders = used(&book);
        assert_eq!(orders.iter().map(name).collect::<Vec<_>>(), ["a"]);
        let first = font();
        book.settle(&orders[0], first.clone()).unwrap();
        assert!(used(&book).is_empty() && Arc::ptr_eq(&book.select(&["F".into()], 400, false).unwrap().font, &first));
        assert!(!book.replan(rules(&format!("@layer y,x,z;@layer x{{{a}}}@layer y{{{b}}}"))));
    }

    #[test]
    fn a_plan_without_the_newest_face_does_not_take_its_request() {
        let (mut page, held) = (PageFonts::default(), Arc::new(()));
        let window = page.clone();
        let face = crate::css::font_faces("@font-face{font-family:F;src:url(a)}").remove(0);
        let id = page.make(face, None, Some(vec![1]), &held).unwrap();
        page.ask(id);
        assert!(!window.waiting() && window.take_wanted().is_empty());
        assert!(page.waiting());
        assert_eq!(page.take_wanted().iter().map(|order| order.id).collect::<Vec<_>>(), [id]);
        assert!(!page.waiting() && page.take_wanted().is_empty());
    }

    #[test]
    fn a_keyword_is_no_name_of_a_family() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let extent = Extent::new(400, false);
        let mut book = Book::empty();
        for name in ["Arial", "Times New Roman", "Comic Sans MS"] { book.faces.push(Arc::new(Face::new(font.clone(), name.into(), extent, extent.nearest(&extent.usual())))); }
        for name in ["sans-serif", "math", "Arial"] { book.add(name.into(), 400, false, font.clone()).unwrap(); }
        let named = |name: &str| FontFamily::Named(name.into());
        let found = |families: &[FontFamily]| book.select(families, 400, false).map(|face| (face.family.clone(), face.web)).unwrap();
        #[cfg(windows)]
        for (keyword, family) in [("sans-serif", "Arial"), ("ui-sans-serif", "Arial"), ("serif", "Times New Roman"), ("cursive", "Comic Sans MS"), ("fantasy", "Comic Sans MS")] {
            assert_eq!(found(&[keyword.into()]), (family.into(), false), "{keyword}");
        }
        // The page has fonts with these names, and one of them hides the installed one.
        for name in ["sans-serif", "math", "Arial", "ARIAL"] { assert_eq!(found(&[named(name)]).1, true, "{name}"); }
        // A name that no font has, and kinds without a font, leave it to the next family.
        #[cfg(windows)]
        for first in [named("cursive"), Generic::UiRounded.into(), Generic::Fangsong.into(), Generic::Nastaliq.into()] {
            assert_eq!(found(&[first.clone(), "cursive".into()]), ("Comic Sans MS".into(), false), "{first}");
        }
    }

    #[test]
    fn names_compare_without_case_in_every_alphabet() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        for (own, asked, same) in [("Straße", "STRASSE", true), ("ΣΊΣΥΦΟΣ", "σίσυφος", true), ("Шрифт", "шРИФТ", true), ("\u{c5}re", "A\u{30a}re", false), ("İ", "i", false), ("K", "\u{212a}", true), ("ıx", "ix", false)] {
            let mut book = Book::empty();
            book.add(own.into(), 400, false, font.clone()).unwrap();
            assert_eq!(book.select(&[FontFamily::Named(asked.into())], 400, false).is_some(), same, "{own} {asked}");
            let rule = crate::css::font_faces(&format!("@font-face{{font-family:'{own}';src:url(a)}}")).remove(0);
            book = Book::empty();
            book.replan(vec![FaceRule { owner: 1, inline: true, layer: usize::MAX, face: Arc::new(rule), base: None }]);
            book.want(&[FontFamily::Named(asked.into())], &Wanted::new(400, false), "A");
            assert_eq!(book.page_fonts.take_wanted().len(), usize::from(same), "{own} {asked}");
        }
    }

    #[test]
    fn a_family_of_the_page_hides_the_installed_one() {
        let font = Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap());
        let mut book = Book::empty();
        let extent = Extent::new(400, false);
        for name in ["Arial", "Other"] { book.faces.push(Arc::new(Face::new(font.clone(), name.into(), extent, extent.nearest(&extent.usual())))); }
        let family = |book: &Book| book.select(&["arial".into(), "other".into()], 400, false).unwrap().family.clone();
        assert_eq!(family(&book), "Arial");
        let before = book.clone();
        assert!(before.of_page().is_none() && before.same_faces(&book));
        for face in crate::css::font_faces("@font-face{font-family:Arial;src:url(missing.ttf)}@font-face{font-family:Other}") { book.record_page_face(face, false); }
        // Drawings of the page have to know that too.
        assert!(!before.same_faces(&book));
        assert_eq!(family(&book.of_page().unwrap()), "Other");
        assert_eq!(family(&book), "Other");
        // A font of the page can still name an installed face as its source.
        let local = book.local("Arial").unwrap();
        book.add_face("Arial".into(), extent, local.font.clone(), Vec::new()).unwrap();
        assert_eq!(family(&book), "Arial");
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

#[cfg(test)]
#[path = "font_many_faces_tests.rs"]
mod many_faces_tests;

/// Files of fonts cross as they are, and who draws with a font reads its file.
mod bytes {
    use super::*;
    use crate::css::{FontFace, FontSource};
    use crate::wire::{wire, Broken, Input, Wire};
    #[cfg(test)]
    use crate::wire::Pick;

    wire!(enum Slants { Italic, Oblique(low, high) });
    wire!(enum Display { Auto, Block, Swap, Fallback, Optional });
    wire!(enum Progress { Unused, Wanted, Loading, Loaded, Failed, Late });
    wire!(enum Standing { Sheet, Added, Loose });
    wire!(struct Measures { size, lines });
    // Only the rule for a face goes this way, and it has no variants.
    wire!(struct FontSettings { features, variations, language, instance } apart { variants });
    wire!(struct FaceRule { owner, inline, layer, face, base });
    wire!(enum FontSource { Local(name), Url { url }, Unusable(reason) });
    wire!(struct FontFace { family, weight, heaviest, widths, slants, sources, ranges, display, family_display, measures, settings, error });

    impl Wire for PageFace {
        fn write(&self, out: &mut crate::wire::Output) {
            let Self { id, standing, rule, face, changed, extent, ranges, progress, since, font, first, asked, bytes, held } = self;
            // The object of a script stays with its page, which links it again.
            let _ = held;
            assert!(*extent == face.extent() && **ranges == merged(&face.ranges));
            (*id, *changed, *first).write(out);
            standing.write(out);
            rule.write(out);
            face.write(out);
            Progress::of(progress).write(out);
            since.get().copied().write(out);
            font.write(out);
            asked.load(Ordering::Relaxed).write(out);
            bytes.write(out);
        }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
            let (id, changed, first) = Wire::read(input)?;
            let (standing, rule) = (Wire::read(input)?, Wire::read(input)?);
            let face: Arc<FontFace> = Wire::read(input)?;
            let (extent, ranges) = (face.extent(), Arc::new(merged(&face.ranges)));
            let progress = Arc::new(AtomicU8::new(Progress::read(input)? as u8));
            let since = Arc::new(Option::<Instant>::read(input)?.map_or_else(OnceLock::new, OnceLock::from));
            let font = Wire::read(input)?;
            let asked = Arc::new(AtomicBool::new(Wire::read(input)?));
            Ok(Self { id, standing, rule, face, changed, extent, ranges, progress, since, font, first, asked, bytes: Wire::read(input)?, held: Default::default() })
        }
        #[cfg(test)]
        fn any(pick: &mut Pick) -> Self {
            let mut face = Self { standing: Wire::any(pick), changed: Wire::any(pick), bytes: Wire::any(pick), ..Self::new(Wire::any(pick), Wire::any(pick)) };
            face.face = Wire::any(pick);
            (face.extent, face.ranges) = (face.face.extent(), Arc::new(merged(&face.face.ranges)));
            face.font = Wire::any(pick);
            face
        }
    }

    impl Wire for PageFonts {
        fn write(&self, out: &mut crate::wire::Output) {
            let Plan { version, faces, families, bytes, unseen } = &*self.0;
            // The families follow from the faces. What a picture has left out
            // stays with the one who paints it.
            let _ = (families, unseen);
            (*version, *bytes).write(out);
            faces.write(out);
        }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
            let (version, bytes) = Wire::read(input)?;
            Ok(Self(Arc::new(Plan::of(version, Wire::read(input)?, bytes))))
        }
        #[cfg(test)]
        fn any(pick: &mut Pick) -> Self { Self(Arc::new(Plan::of(Wire::any(pick), Wire::any(pick), Wire::any(pick)))) }
    }
}
