//! Font selection, proportional advances and coverage painting. Browser UI
//! selects its own local font separately from each document's font book.
use crate::font_shaping::spacing::eastern;
use crate::font_shaping::capitals::{self, Caps, Means, Tongue};
use crate::font_shaping::{script, script_or_signs, together, Choice, Manner, Shift, Stance, Word};
use crate::css::Combine;
use crate::fonts::{Book, Face, Slant, Wanted};
use crate::paint::{Canvas, GLYPH_ADVANCE, GLYPH_HEIGHT};
use crate::text_breaks::SOFT_HYPHEN;
use crate::text_canonical;
use crate::text_joining::{places_between, script_joins};
use crate::text_letter_spacing::Letters;
use std::sync::Arc;

#[path = "text_shadow.rs"]
pub(crate) mod shadow;
#[path = "text_emphasis.rs"]
pub(crate) mod emphasis;
#[path = "text_decoration.rs"]
pub(crate) mod decoration;
#[path = "text_places.rs"]
mod places;
#[path = "text_vertical.rs"]
mod vertical;
#[path = "text_combine.rs"]
mod combine;
#[path = "text_transform.rs"]
pub(crate) mod transform;
pub(crate) use combine::{APART, CUT};

pub(crate) const MAX_SHAPED_CHARACTERS: usize = 1_000_000;

/// Word separators eligible for extra spacing after whitespace processing.
/// Fixed-width spaces and punctuation keep their original advances.
pub(crate) fn is_word_separator(character: char) -> bool {
    matches!(character, ' ' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}')
}

/// Joiners, soft hyphens, marks for the direction of text, variation
/// selectors, and the separators of lines and paragraphs. They change other
/// characters or end a line, and have no picture or width of their own. Some
/// fonts have the label of the code charts for them.
pub(crate) fn unseen(character: char) -> bool {
    matches!(character, SOFT_HYPHEN | '\u{2028}' | '\u{2029}') || character >= '\u{61c}' && crate::bidi::ignorable(character)
}

/// The sign of a key around the character before it.
const KEY: char = '\u{20e3}';

/// Whether a character goes on with the one before it. A digit waits for the
/// sign of a key behind the selector.
fn follows(before: char, character: char) -> bool {
    text_canonical::follows(before, character) || character == KEY && !before.is_whitespace()
        || character == '\u{fe0f}' && matches!(before, '0'..='9' | '#' | '*')
}

/// Whether a character asks for a form of the one before it.
/// https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-23/#G19053
fn is_selector(character: char) -> bool { matches!(character, '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}') }

#[derive(Clone, Debug)]
pub struct FontSpec {
    book: Book,
    primary: Arc<Face>,
    families: Vec<crate::css::FontFamily>,
    wanted: Wanted,
    pub size: f32,
    pub scale: i32,
    /// Show the italic letters of mathematics, as text-transform: math-auto.
    math_auto: bool,
    /// The letters that a whole text shows for its own.
    transform: Option<(crate::css::TextTransform, Tongue)>,
    /// The room between the letters and between the words of such a text.
    spacing: [i32; 2],
    /// How a control places its lines.
    lines: Option<Arc<crate::text_line::ControlLines>>,
    /// Whether letters may become one glyph where the font does so for looks.
    ligatures: bool,
    /// Whether all of the text is written from right to left.
    rtl: bool,
    /// Whether the text has been split by direction.
    split: bool,
    /// How the letters stand in their line.
    stance: Stance,
    /// The same font for the upright letters of a line that runs down, if it
    /// has such letters, and whether all are.
    upright: Option<Arc<FontSpec>>,
    all_upright: bool,
    /// What shares the room of one letter there, and the same font for it.
    combine: Combine,
    level: Option<Arc<FontSpec>>,
    /// The language that chooses among the forms of the font.
    language: Option<crate::text_language::Tag>,
    /// The features and axes that the text asks for itself.
    settings: Option<Arc<crate::css::FontSettings>>,
    /// Whether small capitals and shifted letters may be made from others.
    made: [bool; 2],
    /// The size on the page, if the painter scales the text.
    painted: Option<f32>,
    /// The ASCII characters of the first face, and those with rules here.
    ascii: std::sync::OnceLock<[u128; 2]>,
}

/// A picture and its place, from the baseline at the start of the text. The
/// place is the left side, or the right side for text from right to left,
/// where it counts to the left.
#[derive(Debug)]
struct Glyph {
    face: Option<Arc<Face>>,
    id: u16,
    /// The first character that it stands for and that a reader can see.
    character: char,
    /// The place of its first character, and how many there are.
    first: usize,
    count: usize,
    x: f32,
    y: f32,
    bold: bool,
    /// How far the painter moves each row to the right, for a step up.
    shear: f32,
    /// The painter mirrors it within its advance.
    mirrored: bool,
    /// Its size, as a part of the size of the text.
    scale: f32,
    /// Where its picture is if it stands upright in a line that runs down.
    upright: Option<vertical::Upright>,
    /// The width of its picture, as a part of the usual one.
    narrow: f32,
}

/// A character and its part of the line.
#[derive(Debug)]
struct Unit { character: char, x: f32, advance: f32 }

#[derive(Debug)]
pub struct Shape {
    glyphs: Vec<Glyph>,
    units: Vec<Unit>,
    positions: Vec<i32>,
    size: f32,
    scale: i32,
    pub ascent: i32,
    pub descent: i32,
    /// How far above the baseline this text meets others in its line.
    pub(crate) central: i32,
    non_monotonic: bool,
    /// The text starts at the right side. All places count from the start.
    rtl: bool,
    /// The characters whose font is on its way, and how long they stay unseen.
    waits: std::collections::HashMap<char, crate::fonts::Wait>,
    /// The first pixel of each glyph, from the first time that they are drawn.
    places: std::sync::OnceLock<Vec<i32>>,
}

/// The rows of pixels that a text or several ones paint.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    pub(crate) top: i32,
    /// The left and the right edge of each row. Rows without ink have none.
    pub(crate) rows: std::collections::VecDeque<Option<[i32; 2]>>,
}

impl Ink {
    pub(crate) fn add(&mut self, row: i32, edges: [i32; 2]) {
        if self.rows.is_empty() { self.top = row; }
        while row < self.top { self.rows.push_front(None); self.top -= 1; }
        let at = (row - self.top) as usize;
        if at >= self.rows.len() { self.rows.resize(at + 1, None); }
        self.rows[at] = Some(self.rows[at].map_or(edges, |own| [own[0].min(edges[0]), own[1].max(edges[1])]));
    }

    pub(crate) fn join(&mut self, other: &Self, [x, y]: [i32; 2]) {
        for (row, edges) in (other.top..).zip(&other.rows) { if let Some(edges) = edges { self.add(row + y, edges.map(|edge| edge + x)); } }
    }

    pub(crate) fn bottom(&self) -> i32 { self.top + self.rows.len() as i32 }

    /// The left and the right edge of all rows.
    pub(crate) fn sides(&self) -> Option<[i32; 2]> {
        self.rows.iter().flatten().copied().reduce(|one, other| [one[0].min(other[0]), one[1].max(other[1])])
    }
}

/// Whether lines go on below a letter unless the page asks for more. That of
/// an ideograph or of a sign beside it reaches so low everywhere that little
/// of a line would be left.
/// https://www.w3.org/TR/css-text-decor-4/#text-decoration-skip-ink-property
fn keeps_lines(character: char) -> bool {
    matches!(crate::font_shaping::script(character).as_ref(), Some(b"hani" | b"kana" | b"hira" | b"bopo" | b"hang"))
        || matches!(character, '\u{3000}'..='\u{303f}' | '\u{30fb}' | '\u{30fc}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff01}'..='\u{ffee}')
}

#[derive(Clone, Default)]
pub struct Pen {
    x: f32,
    previous_x: f32,
    previous: Option<(Arc<Face>, u16)>,
    previous_character: char,
    /// The word that the font shapes as a whole, and where it starts.
    word: Vec<char>,
    start: f32,
    /// Whether the word has grown since `x` was its end.
    open: bool,
    /// Whether a letter before the text joins to its first word, and whether
    /// one does to this word.
    joined: bool,
    word_joined: bool,
    word_spacing_offset: f32,
    letter_spacing_offset: i32,
    /// Only of a text with space between its letters.
    letters: Letters,
    shared: combine::Shared,
}

impl Pen {
    /// A pen for a part of a text, and whether a letter before it joins to it.
    pub(crate) fn after(joined: bool) -> Self { Self { joined, ..Self::default() } }

    /// The space of `letter-spacing` before the next character of the text.
    pub(crate) fn room(&mut self, character: char, letter: i32) -> i32 {
        if letter != 0 && self.letters.room(character) { letter } else { 0 }
    }
}

/// Characters of one face and script. The word has the glyphs of a font with
/// rules, and other characters stand for themselves.
pub(crate) struct Run { pub(crate) face: Option<Arc<Face>>, pub(crate) script: Option<[u8; 4]>, pub(crate) first: usize, pub(crate) end: usize, pub(crate) word: Option<Arc<Word>>, pub(crate) made: Made, pub(crate) upright: bool, pub(crate) combined: bool }

/// The size of made letters, as a part of the size of the text, and how far
/// they stand above the line, in em.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Made { pub(crate) scale: f32, pub(crate) up: f32 }

impl Made {
    const NOT: Self = Self { scale: 1.0, up: 0.0 };
    /// Capitals about as high as small letters.
    const SMALL: f32 = 0.7;

    /// Raised or lowered letters. Small text needs larger ones.
    /// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-variant-position-prop
    fn shifted(shift: Shift, size: f32) -> Self {
        let scale = (1.0 - size / 60.0).clamp(0.65, 0.8);
        Self { scale, up: match shift { Shift::None => 0.0, Shift::Sub => -0.15, Shift::Super => 0.35 } }
    }
}

/// A word ends for the font after so many characters, at the next one that
/// can stand alone, and at the latest after the second number of them.
const WORD: [usize; 2] = [32, 256];

/// Whether a character belongs to the one before it.
fn attached(character: char) -> bool { unseen(character) || crate::bidi::mark(character) || crate::text_indic::sign(character) || crate::text_clusters::sign(character) }

/// Whether a letter after this character belongs to it.
fn links(character: char) -> bool { crate::text_indic::links(character) || crate::text_clusters::links(character) }

impl FontSpec {
    pub fn new(book: &Book, families: &[crate::css::FontFamily], weight: u16, italic: bool, size: f32) -> Option<Self> {
        Self::matching(book, families, Wanted::new(weight, italic), size)
    }

    pub(crate) fn matching(book: &Book, families: &[crate::css::FontFamily], wanted: Wanted, size: f32) -> Option<Self> {
        let primary = book.find(families, &wanted, None)?;
        let size = if size.is_finite() {
            size.clamp(1.0, 512.0)
        } else {
            16.0
        };
        Some(Self {
            book: book.clone(),
            primary,
            families: families.to_vec(),
            wanted,
            size,
            scale: (size / 8.0).round().clamp(1.0, 16.0) as i32,
            math_auto: false,
            transform: None,
            spacing: [0; 2],
            lines: None,
            ligatures: true,
            rtl: false,
            split: false,
            stance: Stance::Level,
            upright: None,
            all_upright: false,
            combine: Combine::None,
            level: None,
            language: None,
            settings: None,
            made: [true; 2],
            painted: None,
            ascii: Default::default(),
        })
    }

    pub(crate) fn with_math_auto(mut self, math_auto: bool) -> Self {
        self.math_auto = math_auto;
        self
    }

    /// Show other letters in lines that are shaped as a whole, such as those of
    /// controls. Every place still counts in the letters of the text.
    pub(crate) fn with_transform(mut self, change: crate::css::TextTransform, tongue: Tongue) -> Self {
        self.transform = (change != crate::css::TextTransform::NONE).then_some((change, tongue));
        self
    }

    /// Put room between the letters and the words of lines that are shaped as
    /// a whole.
    pub(crate) fn with_spacing(mut self, spacing: [i32; 2]) -> Self {
        self.spacing = spacing;
        self
    }
    pub(crate) fn spacing(&self) -> [i32; 2] { self.spacing }

    pub(crate) fn with_control_lines(mut self, lines: Option<crate::text_line::ControlLines>) -> Self {
        self.lines = lines.map(Arc::new);
        self
    }
    pub(crate) fn control_lines(&self) -> Option<&crate::text_line::ControlLines> { self.lines.as_deref() }

    pub(crate) fn with_ligatures(mut self, ligatures: bool) -> Self {
        self.ligatures = ligatures;
        self
    }

    /// Use the forms that a font has for a language.
    pub(crate) fn with_language(mut self, language: Option<crate::text_language::Tag>) -> Self {
        (self.language, self.ascii) = (language, Default::default());
        self
    }

    pub(crate) fn with_settings(mut self, settings: Option<Arc<crate::css::FontSettings>>) -> Self {
        (self.settings, self.ascii) = (settings, Default::default());
        self.primary = self.primary.varied(self.settings.as_ref());
        self
    }

    /// Whether small capitals and raised or lowered letters may be made where
    /// a font has none.
    pub(crate) fn with_synthesis(mut self, small: bool, shifted: bool) -> Self {
        self.made = [small, shifted];
        self
    }

    /// The size of a text that is shaped at another one.
    pub(crate) fn painted_at(mut self, size: f64) -> Self {
        self.painted = Some(size as f32);
        self
    }

    /// What this text asks of the rules of a font, without its capitals and
    /// its place. The fonts need not have rules for these.
    fn choice(&self) -> Choice<'_> {
        let own = Choice::of(self.settings.as_deref());
        Choice { language: own.language.or(self.language), stance: self.stance, ..own }
    }

    /// Whether the text wants other capitals or another place.
    fn formed(&self) -> bool { self.settings.as_ref().is_some_and(|settings| settings.variants().caps != Caps::Usual || settings.variants().shift != Shift::None) }

    /// Shape text from right to left. The caller has split it by direction.
    pub(crate) fn with_right_to_left(mut self, rtl: bool) -> Self {
        // Upright letters go from top to bottom in every script.
        (self.rtl, self.split) = (rtl && !self.all_upright, true);
        self
    }

    /// Shape text for a vertical line.
    pub(crate) fn with_stance(mut self, stance: Stance) -> Self {
        (self.stance, self.ascii) = (stance, Default::default());
        self
    }

    /// Which characters of a word have a form for upright text in their font.
    pub(crate) fn standing(&self, word: &[char]) -> Vec<bool> {
        self.runs(word, [false; 2]).iter().flat_map(|run| word[run.first..run.end].iter().map(|&character| {
            run.face.as_ref().is_some_and(|face| face.shaper.stands(&face.font, run.script, character, self.choice()))
        })).collect()
    }

    fn manner(&self, joined: [bool; 2]) -> Manner<'_> { Manner { whole: self.combine != Combine::None, ligatures: self.ligatures, rtl: self.rtl, joined, choice: self.choice() } }

    /// The glyph of a character that stands for itself. Brackets and the
    /// like turn around in text from right to left.
    /// `next` can be a selector for its form.
    fn plain_glyph(&self, face: &Face, character: char, next: Option<char>) -> u16 {
        let shown = self.shown(character);
        if let Some(own) = next.filter(|&next| is_selector(next)).and_then(|next| face.font.variant(shown, next)) { return own; }
        let turned = if self.rtl { crate::bidi::mirrored(shown) } else { shown };
        let id = face.font.glyph_index(turned);
        if id == 0 && turned != shown { face.font.glyph_index(shown) } else { id }
    }

    /// Whether the painter turns the sign of an old script around, because its
    /// font has no form for this direction.
    pub(crate) fn mirrors(&self, face: &Face, character: char) -> bool {
        self.split && self.stance == Stance::Level && crate::bidi::turned(character, self.rtl)
            && !face.shaper.turns(&face.font, script(character), character, self.rtl, self.choice())
    }

    /// Kerning between two glyphs that follow each other in the text.
    fn kerning(&self, face: &Face, before: u16, after: u16) -> f32 {
        if !face.shaper.kerns(self.choice()) { return 0.0; }
        let [left, right] = if self.rtl { [after, before] } else { [before, after] };
        face.font.kerning(left, right, self.size)
    }

    /// The character that is drawn. The text itself keeps the original, which
    /// also shows where no font has the italic letter.
    fn shown(&self, character: char) -> char {
        if !self.math_auto { return character; }
        crate::mathml::italic_letter(character).filter(|letter| self.face(*letter).is_some()).unwrap_or(character)
    }

    /// Reuse the selected faces and glyph caches at another text size.
    pub fn resized(&self, size: f32) -> Self {
        let mut font = self.clone();
        font.size = if size.is_finite() {
            size.clamp(1.0, 512.0)
        } else {
            16.0
        };
        font.scale = (font.size / 8.0).round().clamp(1.0, 16.0) as i32;
        font.upright = font.upright.map(|upright| Arc::new(upright.resized(size)));
        font.level = font.level.map(|level| Arc::new(level.resized(size)));
        font
    }

    fn face(&self, character: char) -> Option<Arc<Face>> {
        if self.primary.supports(character) {
            return Some(self.primary.clone());
        }
        self.book.find(&self.families, &self.wanted, Some(character)).map(|face| face.varied(self.settings.as_ref()))
    }

    pub fn metrics(&self) -> (i32, i32) {
        // The first font of the list. Looking it up again would be slow.
        let metrics = self.primary.metrics(self.size);
        (metrics.ascent.ceil().max(0.0) as i32, metrics.descent.ceil().max(0.0) as i32)
    }

    /// The height of the letter x, and twice that of the middle of the minus
    /// sign, which is where formulas have their axis.
    pub(crate) fn letter_heights(&self) -> [f32; 2] {
        let font = &self.primary.font;
        let edges = |letter: char| Some(font.glyph_index(letter)).filter(|glyph| *glyph != 0).and_then(|glyph| font.bounds(glyph));
        let letter = font.os2(86).filter(|height| *height > 0.0)
            .or_else(|| edges('x').map(|edges| edges[3]).filter(|height| *height > 0.0)).unwrap_or(0.5);
        let axis = edges('\u{2212}').map_or(letter, |edges| edges[1] + edges[3]);
        [letter, axis].map(|height| height as f32 * self.size)
    }

    /// Where the first font wants a line under the text and one through it: how
    /// far their upper side is below and above the baseline, each with its
    /// thickness behind it. A font can leave them out.
    pub(crate) fn line_places(&self) -> [[Option<f32>; 2]; 2] {
        let font = &self.primary.font;
        let size = |value: Option<f64>| value.map(|value| value as f32 * self.size);
        let thick = |value: Option<f64>| size(value.filter(|value| *value > 0.0));
        [[size(font.underline_position().map(|place| -place)), thick(font.underline_thickness())], [size(font.os2(28).filter(|place| *place > 0.0)), thick(font.os2(26))]]
    }

    /// How wide an ideograph is, for lengths that count them. Without one in
    /// the fonts it is as wide as the text is high.
    /// https://www.w3.org/TR/css-values-4/#ic
    pub(crate) fn ideograph(&self) -> i32 { if self.face('\u{6c34}').is_some() { self.shape("\u{6c34}").width() } else { self.size.round() as i32 } }

    /// The lines that large initials meet: the top of the capitals, the upper
    /// and the lower side of ideographs, and the line that letters hang from.
    /// All are heights above the baseline but the third, which is below it.
    /// Those of the font that shows the character, or of the first one.
    /// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#baseline-synthesis-fonts
    pub(crate) fn initial_heights(&self, character: Option<char>) -> [f32; 4] {
        let face = character.and_then(|character| self.face(character)).unwrap_or_else(|| self.primary.clone());
        let font = &face.font;
        let edges = |letter: char| Some(font.glyph_index(letter)).filter(|glyph| *glyph != 0).and_then(|glyph| font.bounds(glyph));
        let capital = font.os2(88).filter(|height| *height > 0.0)
            .or_else(|| edges('O').map(|edges| edges[3] + edges[1].min(0.0)).filter(|height| *height > 0.0)).unwrap_or(0.66);
        let lines = face.metrics(self.size);
        let ideographs = edges('\u{6c38}').map_or([lines.ascent, lines.descent], |edges| [edges[3] as f32 * self.size, -edges[1] as f32 * self.size]);
        let first = match self.language.as_ref() { Some(b"BEN ") => '\u{995}', Some(b"PAN ") => '\u{a15}', Some(b"TIB ") => '\u{f40}', _ => '\u{915}' };
        let hanging = [first, '\u{915}', '\u{995}', '\u{a15}', '\u{f40}'].into_iter().find_map(edges).map_or(0.6, |edges| edges[3]);
        [capital as f32 * self.size, ideographs[0], ideographs[1], hanging as f32 * self.size]
    }

    pub fn height(&self) -> i32 {
        let (ascent, descent) = self.metrics();
        ascent + descent
    }

    pub fn line_height(&self) -> i32 {
        self.height()
            + self
                .primary
                .metrics(self.size)
                .line_gap
                .ceil()
                .max(0.0) as i32
    }

    /// Whether the font has rules for a character that begins a word. Letters
    /// from right to left need a caller that knows the direction.
    fn ruled(&self, character: char) -> bool {
        if self.may_stand(character) || self.combine.takes(character) { return true; }
        // Next to digits that can combine every letter is part of a word.
        let formed = self.formed() || self.combine != Combine::None;
        if character.is_ascii() && formed {
            return !character.is_ascii_whitespace();
        } else if character.is_ascii() && !self.math_auto {
            let [has, rules] = self.ascii();
            let bit = 1 << character as u32;
            if has & bit != 0 { return rules & bit != 0; }
        } else if unseen(character) || !self.rtl && crate::bidi::needed(&[character]) && !(self.split && !script(character).is_some_and(|script| script_joins(&script))) { return false; }
        if formed && !character.is_whitespace() { return true; }
        let shown = self.shown(character);
        let script = script_or_signs(shown);
        // Another font can have the rules for a syllable.
        self.face(shown).map_or_else(|| self.divided(shown).is_some(), |face| face.shaper.active(&face.font, script, self.choice()) || crate::font_shaping::needs_rules(script))
    }

    fn ascii(&self) -> [u128; 2] {
        *self.ascii.get_or_init(|| self.primary.shaper.ascii(&self.primary.font, self.choice(), |character| self.primary.supports(character)))
    }

    /// The first font of the list that draws a letter with its marks, also with
    /// other characters for the same.
    /// https://www.w3.org/TR/css-fonts-4/#cluster-matching
    fn drawing(&self, cluster: &[char]) -> Option<Arc<Face>> {
        let mut known = vec![cluster[0]];
        known.extend(text_canonical::first(cluster[0]));
        known.extend(text_canonical::single(cluster));
        self.book.find_for(&self.families, &self.wanted, &known, &|face| text_canonical::drawn(cluster, &|character| face.supports(character)))
            .map(|face| face.varied(self.settings.as_ref()))
    }

    /// The font for a character with a selector behind it, if the list has one
    /// for the form that it asks for: a font that knows the sequence, one with
    /// colors for the form of an emoji, and one without for the form of a text.
    /// `key` says that the sign of a key goes around the character. The other
    /// selectors have no part in the choice of a font.
    /// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#cluster-matching
    fn selected(&self, character: char, selector: char, key: bool) -> Option<Arc<Face>> {
        if !matches!(selector, '\u{fe0e}' | '\u{fe0f}') { return None; }
        let first = |fit: &dyn Fn(&Face) -> bool| self.book.find_before_last(&self.families, &self.wanted, &[character], fit).map(|face| face.varied(self.settings.as_ref()));
        let colored = |face: &Face| face.color_glyph(face.font.glyph_index(character), 16.0, 0).is_some();
        let sign = crate::text_graphemes::picture(character) || key;
        match selector {
            '\u{fe0f}' if sign => first(&|face| (colored(face) || key && face.font.has_colors()) && (!key || face.supports(KEY))),
            '\u{fe0e}' if sign => first(&|face| !colored(face) && (!key || face.supports(KEY))),
            _ => None,
        }.or_else(|| first(&|face| face.font.variant(character, selector).is_some()))
    }

    /// The font and the glyph of a character that stands for itself, once a
    /// selector follows it.
    fn reselected(&self, face: &Arc<Face>, glyph: u16, character: char, selector: char) -> (Arc<Face>, u16) {
        if !is_selector(selector) { return (face.clone(), glyph); }
        let chosen = self.selected(character, selector, false).unwrap_or_else(|| face.clone()).before(character, Some(selector));
        let usual = if Arc::ptr_eq(&chosen, face) { glyph } else { chosen.font.glyph_index(character) };
        let glyph = chosen.font.variant(character, selector).unwrap_or(usual);
        (chosen, glyph)
    }

    /// A font with the parts of a character that no font has.
    fn divided(&self, character: char) -> Option<Arc<Face>> {
        text_canonical::first(character).and_then(|_| self.drawing(&[character]))
    }

    /// Whether a character belongs to the word before it.
    fn joins(&self, word: &[char], character: char) -> bool {
        let Some(&last) = word.last() else { return false };
        if word.len() >= WORD[1] && self.combine != Combine::All { return false; }
        if self.combine.takes(last) && self.combine.takes(character) { return true; }
        if attached(character) || follows(last, character) { return true; }
        let space = |character: char| character != '\u{3000}' && character.is_whitespace() || is_word_separator(character);
        !space(last) && !space(character) && (word.len() < WORD[0] || last == '\u{200d}' || links(last) || self.rtl || eastern(last) && eastern(character)) && self.ruled(character)
    }

    /// The first font of the list that has rules for a syllable of several
    /// characters, or this one.
    fn writing(&self, face: Arc<Face>, script: Option<[u8; 4]>, syllable: &[char]) -> Arc<Face> {
        if syllable.len() < 2 || face.shaper.writes(&face.font, script, self.choice()) { return face; }
        self.book.find_for(&self.families, &self.wanted, &syllable[..1], &|face| {
            face.shaper.writes(&face.font, script, self.choice()) && syllable.iter().all(|&character| unseen(character) || face.supports(character))
        }).map_or(face, |face| face.varied(self.settings.as_ref()))
    }

    /// The parts of a word, each with one face and one script.
    /// `joined` tells whether letters outside join to it, before and after.
    pub(crate) fn runs(&self, word: &[char], joined: [bool; 2]) -> Vec<Run> {
        if self.upright.is_none() && self.combine == Combine::None { self.runs_along(word, joined) } else { self.runs_down(word, joined) }
    }

    fn runs_along(&self, word: &[char], joined: [bool; 2]) -> Vec<Run> {
        if !self.math_auto && !self.formed() {
            let [has, _] = self.ascii();
            if word.iter().all(|character| character.is_ascii() && has & 1 << *character as u32 != 0) {
                let script = word.iter().find_map(|&character| script(character));
                let shaped = self.primary.shaper.word(&self.primary.font, script, word, self.manner(joined));
                return vec![Run { face: Some(self.primary.clone()), script, first: 0, end: word.len(), word: shaped, made: Made::NOT, upright: false, combined: false }];
            }
        }
        let mut runs: Vec<Run> = Vec::new();
        let shown: Vec<char> = word.iter().map(|&character| self.shown(character)).collect();
        let mut at = 0;
        while at < shown.len() {
            let attached = |mut from: usize| {
                while from < shown.len() && (attached(shown[from]) || follows(shown[from - 1], shown[from])) { from += 1; }
                from
            };
            let mut end = attached(at + 1);
            // The consonants of a syllable are one piece.
            let script_of = |at: usize| script(shown[at]);
            while end < shown.len() && shown[at..end].iter().rev().find(|&&character| !unseen(character)).is_some_and(|&last| links(last)) && script_of(end) == script_of(at) {
                end = attached(end + 1);
            }
            // Signs can stand on a space that has no script.
            let own = script_of(at).or_else(|| (at + 1..end).find_map(script_of)).or_else(|| script_or_signs(shown[at]));
            let marks = || shown[at + 1..end].iter().filter(|&&character| !unseen(character));
            let cluster: Vec<char> = if end == at + 1 { Vec::new() } else { std::iter::once(&shown[at]).chain(marks()).copied().collect() };
            let has = |face: &Arc<Face>| cluster.len() < 2 || text_canonical::drawn(&cluster, &|character| face.supports(character));
            // One font draws a letter and its marks, if there is one.
            let next = shown.get(at + 1).copied().filter(|&next| is_selector(next));
            let first = next.and_then(|next| self.selected(shown[at], next, shown.get(at + 2) == Some(&KEY))).or_else(|| self.face(shown[at]))
                .map(|face| self.writing(face, own, &shown[at..end]));
            let all = first.clone().filter(has).or_else(|| if cluster.len() < 2 { self.divided(shown[at]) } else { self.drawing(&cluster) });
            let end = if all.is_some() { end } else { at + 1 };
            let face = all.or(first).map(|face| face.before(shown[at], shown.get(at + 1).copied()));
            match runs.last_mut() {
                Some(run) if same(&run.face, &face) && together(run.script, own).is_some() => {
                    run.end = end;
                    run.script = together(run.script, own).flatten();
                }
                _ => runs.push(Run { face, script: own, first: at, end, word: None, made: Made::NOT, upright: false, combined: false }),
            }
            at = end;
        }
        if self.formed() { runs = self.forms(runs, &shown); }
        // Letters of two fonts still join.
        let places = if runs.len() > 1 { places_between(&shown, joined) } else { Vec::new() };
        runs.into_iter().map(|mut run| {
            let joined = places.get(run.first..run.end).map_or(joined, |places| crate::text_joining::joined(places.iter().copied()));
            if run.word.is_none() { run.word = run.face.as_ref().and_then(|face| face.shaper.word(&face.font, run.script, &shown[run.first..run.end], self.manner(joined))); }
            run
        }).collect()
    }

    /// The words of a text with other capitals or in another place, each with
    /// its size. A font without the glyphs gets them from its usual ones.
    fn forms(&self, runs: Vec<Run>, shown: &[char]) -> Vec<Run> {
        let Some(variants) = self.settings.as_ref().map(|settings| settings.variants()) else { return runs };
        let tongue = Tongue::of(self.language);
        let places = places_between(shown, [false; 2]);
        let mut upper: Option<Vec<(char, usize)>> = None;
        let mut out = Vec::with_capacity(runs.len());
        for run in runs {
            let Some(face) = run.face.clone() else { out.push(run); continue };
            let text = &shown[run.first..run.end];
            let mut choice = Choice { shift: variants.shift, tongue, ..self.choice() };
            let mut made = Made::NOT;
            if !face.shaper.shifts(&face.font, run.script, text, choice) {
                choice.shift = Shift::None;
                if self.made[1] { made = Made::shifted(variants.shift, self.painted.unwrap_or(self.size)); }
            }
            let means = face.shaper.capitals(&face.font, run.script, choice, variants.caps);
            let joined = |first: usize, end: usize| crate::text_joining::joined(places[first..end].iter().copied());
            let own = |first: usize, end: usize, letters: &[char], choice| face.shaper.word(&face.font, run.script, letters, Manner { whole: true, choice, ..self.manner(joined(first, end)) });
            let (small, large) = match means {
                Means::Made { small, large } if self.made[0] => (small, large),
                Means::Made { .. } => (false, false),
                Means::Own(caps) => { choice.caps = caps; (false, false) }
            };
            if !small && !large {
                out.push(Run { word: own(run.first, run.end, text, choice), made, ..run });
                continue;
            }
            // Letters next to each other that get the same size are one word.
            let upper = upper.get_or_insert_with(|| capitals::upper(shown, tongue));
            let of = |first: usize, end: usize| &upper[upper.partition_point(|own| own.1 < first)..upper.partition_point(|own| own.1 < end)];
            let mut parts: Vec<(usize, usize, bool)> = Vec::new();
            let mut at = run.first;
            while at < run.end {
                let mut end = at + 1;
                while end < run.end && (attached(shown[end]) || follows(shown[end - 1], shown[end])) { end += 1; }
                let capital = capitals::capital(shown[at]);
                let letters: Vec<char> = of(at, end).iter().map(|own| own.0).collect();
                // Signs without a small letter stay as they are, and letters
                // whose capital the font does not have.
                let lowered = if capital { large } else {
                    small && letters != shown[at..end] && letters.iter().any(|&letter| capitals::capital(letter)) && text_canonical::drawn(&letters, &|character| unseen(character) || face.supports(character))
                };
                match parts.last_mut() {
                    Some(last) if last.2 == lowered => last.1 = end,
                    _ => parts.push((at, end, lowered)),
                }
                at = end;
            }
            for (first, end, lowered) in parts {
                let part = Run { face: Some(face.clone()), script: run.script, first, end, word: None, made, upright: false, combined: false };
                if !lowered { out.push(Run { word: own(first, end, &shown[first..end], choice), ..part }); continue; }
                let (letters, at): (Vec<char>, Vec<usize>) = of(first, end).iter().map(|&(letter, at)| (letter, at - first)).unzip();
                let word = own(first, end, &letters, choice).map(|word| Arc::new(word.of(&at, end - first)));
                out.push(Run { word, made: Made { scale: made.scale * Made::SMALL, ..made }, ..part });
            }
        }
        out
    }

    /// The advance of a character that stands for itself.
    fn plain_advance(&self, face: &Option<Arc<Face>>, character: char, next: Option<char>) -> f32 {
        if unseen(character) { return 0.0; }
        face.as_ref().map_or((GLYPH_ADVANCE * self.scale) as f32, |face| face.font.advance(self.plain_glyph(face, character, next), self.size).clamp(0.0, 8192.0))
    }

    /// Where a word ends that starts here. This adds in the same order as
    /// `place_word`, so that both round to the same pixel.
    fn word_end(&self, word: &[char], start: f32, joined: [bool; 2]) -> f32 {
        self.runs(word, joined).iter().fold(start, |x, run| match &run.word {
            _ if run.combined => x + self.size,
            _ if run.upright => x + self.column(run, word).edges.last().copied().unwrap_or(0.0),
            Some(word) => x + word.width() * self.size * run.made.scale,
            None => (run.first..run.end).fold(x, |x, at| x + self.plain_advance(&run.face, word[at], word.get(at + 1).copied())),
        }).min(1_000_000.0)
    }

    /// Kerning between a word that ends for its length and what follows.
    fn between(&self, word: &[char], next: char) -> f32 {
        let Some(&last) = word.last().filter(|_| word.len() >= WORD[0]) else { return 0.0 };
        if next.is_whitespace() || !self.ruled(next) || !self.ruled(last) { return 0.0; }
        // Digits on both sides do not share a room.
        let end = |letters: &[char]| if self.combine == Combine::None { self.word_end(letters, 0.0, [false; 2]) } else { self.word_end(&[&[CUT], letters].concat(), 0.0, [false; 2]) };
        end(&[last, next]) - end(&[last]) - end(&[next])
    }

    pub fn advance_pen(&self, pen: &mut Pen, character: char) -> i32 {
        self.feed(pen, character);
        self.settle(pen, false);
        pen.x.round() as i32
    }

    /// Find the end of the word that the pen is in, and whether the letter
    /// after it joins to it.
    fn settle(&self, pen: &mut Pen, joined: bool) {
        if std::mem::take(&mut pen.open) {
            pen.x = self.word_end(&pen.word, pen.start, [pen.word_joined, joined]);
            pen.previous_x = pen.x;
        }
    }

    /// Move the pen without measuring a word that may go on.
    fn feed(&self, pen: &mut Pen, character: char) {
        if self.joins(&pen.word, character) {
            pen.word.push(character);
            pen.open = true;
            return;
        }
        self.settle(pen, false);
        if pen.word.is_empty() && !self.math_auto && pen.previous.is_some() && !unseen(pen.previous_character) && follows(pen.previous_character, character) {
            // The letter before it can become another one.
            pen.word.extend([pen.previous_character, character]);
            (pen.start, pen.previous, pen.open, pen.word_joined) = (pen.previous_x, None, true, false);
            return;
        }
        if self.ruled(character) {
            pen.start = (pen.x + self.between(&pen.word, character)).max(pen.start);
            pen.word.clear();
            pen.word.push(character);
            pen.word_joined = std::mem::take(&mut pen.joined);
            (pen.previous, pen.open) = (None, true);
            return;
        }
        pen.word.clear();
        if unseen(character) {
            if let Some((face, glyph)) = &mut pen.previous {
                let width = |face: &Face, glyph| face.font.advance(glyph, self.size).clamp(0.0, 8192.0);
                let before = width(face, *glyph);
                (*face, *glyph) = self.reselected(face, *glyph, pen.previous_character, character);
                pen.x = (pen.x + width(face, *glyph) - before).clamp(pen.previous_x, 1_000_000.0);
            }
            // A selector only belongs to the character right before it.
            pen.previous_character = character;
            return;
        }
        let shown = self.shown(character);
        pen.previous_character = shown;
        if let Some(face) = self.face(shown) {
            let id = self.plain_glyph(&face, character, None);
            if let Some((before, glyph)) = &pen.previous {
                if Arc::ptr_eq(before, &face) {
                    pen.x = (pen.x + self.kerning(&face, *glyph, id))
                        .clamp(pen.previous_x, 1_000_000.0);
                }
            }
            pen.previous_x = pen.x;
            pen.x += face.font.advance(id, self.size).clamp(0.0, 8192.0);
            pen.previous = Some((face, id));
        } else {
            pen.x += (GLYPH_ADVANCE * self.scale) as f32;
            pen.previous = None;
        }
        pen.x = pen.x.min(1_000_000.0);
    }

    /// Where the pen is after all characters, with the spacing between them.
    pub(crate) fn pen_width(&self, pen: &mut Pen) -> i32 { self.pen_width_joined(pen, false) }

    /// The same if the text ends here, and whether the letter after it joins.
    pub(crate) fn pen_width_joined(&self, pen: &mut Pen, joined: bool) -> i32 {
        self.settle(pen, joined);
        let x = if pen.word_spacing_offset == 0.0 { pen.x } else { (pen.x + pen.word_spacing_offset).clamp(-1_000_000.0, 1_000_000.0) };
        (x.round() as i32).saturating_add(pen.letter_spacing_offset).clamp(-1_000_000, 1_000_000)
    }

    /// Move the pen by a character and its spacing. Only `pen_width` has to
    /// measure the word, so that this is the faster way through a longer text.
    pub(crate) fn feed_spaced(&self, pen: &mut Pen, character: char, spacing: i32, letter: i32) {
        self.feed(pen, character);
        if spacing != 0 && is_word_separator(character) && self.face(character).is_none_or(|face| {
            face.font.advance(face.font.glyph_index(character), self.size) > 0.0
        }) {
            pen.word_spacing_offset = (pen.word_spacing_offset + spacing as f32).clamp(-1_000_000.0, 1_000_000.0);
        }
        let room = pen.room(character, letter);
        let room = if letter == 0 || self.combine == Combine::None { room } else { pen.shared.room(self.combine, character, room) };
        pen.letter_spacing_offset = pen.letter_spacing_offset.saturating_add(room).clamp(-1_000_000, 1_000_000);
    }

    /// Add spacing between admitted horizontal units, keeping font kerning separate.
    pub(crate) fn advance_pen_letter_spaced(&self, pen: &mut Pen, character: char, word: i32, letter: i32) -> i32 {
        self.feed_spaced(pen, character, word, letter);
        self.pen_width(pen)
    }

    pub(crate) fn measure_word_spaced(&self, text: &str, spacing: i32) -> i32 {
        if spacing == 0 { return self.measure(text); }
        let mut pen = Pen::default();
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) { self.feed_spaced(&mut pen, character, spacing, 0); }
        self.pen_width(&mut pen)
    }

    pub fn measure(&self, text: &str) -> i32 {
        let mut pen = Pen::default();
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) { self.feed(&mut pen, character); }
        self.settle(&mut pen, false);
        pen.x.round() as i32
    }

    /// The hyphen that shows where a line divides a word. Some fonts have only
    /// the one of keyboards.
    pub(crate) fn hyphen(&self) -> Shape {
        self.shape_joined(if self.primary.supports('\u{2010}') { "\u{2010}" } else { "-" }, [false; 2])
    }

    pub fn shape(&self, text: &str) -> Shape {
        if self.transform.is_none() { return self.spaced(self.shape_joined(text, [false; 2])); }
        let characters: Vec<char> = text.chars().take(MAX_SHAPED_CHARACTERS).collect();
        self.shape_part(&characters, 0..characters.len(), &self.transformed(&characters))
    }

    pub(crate) fn transforms(&self) -> bool { self.transform.is_some() }

    /// The letters that a text shows for its own, with their places in it.
    pub(crate) fn transformed(&self, text: &[char]) -> Vec<(char, usize)> {
        let Some((change, tongue)) = self.transform else { return text.iter().copied().zip(0..).collect() };
        transform::changed(text, &[transform::Part { range: 0..text.len(), change, tongue, spaces: true, digits: 0 }])
    }

    /// Shape a part of a text with the letters that the whole text shows.
    pub(crate) fn shape_part(&self, text: &[char], part: std::ops::Range<usize>, shown: &[(char, usize)]) -> Shape {
        let own = &shown[shown.partition_point(|own| own.1 < part.start)..shown.partition_point(|own| own.1 < part.end)];
        let places: Vec<usize> = own.iter().map(|own| own.1 - part.start).collect();
        self.spaced(self.shape_joined(&own.iter().map(|own| own.0).collect::<String>(), [false; 2])).standing_for(&text[part], &places)
    }

    fn spaced(&self, shape: Shape) -> Shape {
        let [letter, word] = self.spacing;
        shape.with_letter_spacing(letter).with_word_spacing(word)
    }

    /// Shape a part of a text. `joined` tells whether letters outside join to
    /// it, before it and after it.
    pub(crate) fn shape_joined(&self, text: &str, joined: [bool; 2]) -> Shape {
        let waits = self.book.want(&self.families, &self.wanted, text);
        let (ascent, descent) = self.metrics();
        let mut shape = Shape {
            glyphs: Vec::new(), units: Vec::new(), positions: vec![0], size: self.size, scale: self.scale,
            ascent, descent, central: self.central(), non_monotonic: false, rtl: self.rtl, waits, places: Default::default(),
        };
        let mut word = Vec::new();
        let mut x = 0.0f32;
        let mut start = 0.0f32;
        // The last glyph that stands for itself, for kerning and selectors.
        let mut previous: Option<usize> = None;
        let mut before = joined[0];
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            if self.joins(&word, character) {
                word.push(character);
                continue;
            }
            let between = self.between(&word, character);
            if !word.is_empty() {
                x = self.place_word(&mut shape, &word, x, [std::mem::take(&mut before), false]);
                word.clear();
                previous = None;
            } else if let Some(at) = previous.filter(|&at| !self.math_auto && shape.glyphs[at].first + 1 == shape.units.len() && follows(shape.glyphs[at].character, character)) {
                // The letter before it can become another one.
                shape.glyphs.truncate(at);
                shape.positions.pop();
                if let Some(letter) = shape.units.pop() {
                    (x, start) = (letter.x, letter.x);
                    word.extend([letter.character, character]);
                }
                previous = None;
                continue;
            }
            if self.ruled(character) {
                start = (x + between).max(start);
                x = start;
                word.push(character);
                continue;
            }
            x = self.place_plain(&mut shape, character, x, &mut previous);
        }
        if !word.is_empty() { self.place_word(&mut shape, &word, x, [before, joined[1]]); }
        shape
    }

    fn cover(&self, shape: &mut Shape, face: &Option<Arc<Face>>) {
        let (ascent, descent) = face.as_ref().map_or((GLYPH_HEIGHT * self.scale, 2 * self.scale), |face| {
            let metrics = face.metrics(self.size);
            (metrics.ascent.ceil() as i32, metrics.descent.ceil() as i32)
        });
        shape.ascent = shape.ascent.max(ascent);
        shape.descent = shape.descent.max(descent);
    }

    fn glyph(&self, face: &Option<Arc<Face>>, id: u16, character: char, first: usize, x: f32) -> Glyph {
        let bold = face.as_ref().map_or_else(|| self.wanted.embolden(400), |face| face.embolden(&self.wanted));
        let shear = face.as_ref().map_or_else(|| self.wanted.shear(Slant::UPRIGHT), |face| face.shear(&self.wanted));
        let mirrored = face.as_ref().is_some_and(|face| self.mirrors(face, character));
        Glyph { face: face.clone(), id, character, first, count: 1, x, y: 0.0, bold, shear, mirrored, scale: 1.0, upright: None, narrow: 1.0 }
    }

    /// Add a word that the font shapes, and give the place after it.
    fn place_word(&self, shape: &mut Shape, word: &[char], start: f32, joined: [bool; 2]) -> f32 {
        let mut x = start;
        for run in self.runs(word, joined) {
            let first = shape.units.len();
            if run.combined {
                x = self.place_combined(shape, &word[run.first..run.end], x);
                continue;
            }
            self.cover(shape, &run.face);
            match &run.word {
                _ if run.upright => {
                    let column = self.column(&run, word);
                    for (id, at, count, along, place) in column.glyphs {
                        let own = &word[run.first + at..][..count];
                        let character = own.iter().copied().find(|&character| !unseen(character)).unwrap_or(own[0]);
                        shape.glyphs.push(Glyph { count, scale: run.made.scale, upright: Some(place), ..self.glyph(&run.face, id, character, first + at, x + along) });
                    }
                    let mut before = 0.0;
                    for (at, &edge) in column.edges.iter().enumerate() {
                        shape.units.push(Unit { character: word[run.first + at], x: x + before, advance: edge - before });
                        before = edge;
                        shape.positions.push((x + before).min(1_000_000.0).round() as i32);
                    }
                    x += before;
                }
                Some(shaped) => {
                    let size = self.size * run.made.scale;
                    for placed in &shaped.glyphs {
                        let side = if self.rtl { shaped.width() - placed.x } else { placed.x };
                        // A sign that nobody sees can stand before the one that
                        // the picture is for.
                        let own = &word[run.first + placed.first..][..placed.count];
                        let character = own.iter().copied().find(|&character| !unseen(character)).unwrap_or(own[0]);
                        shape.glyphs.push(Glyph {
                            count: placed.count, y: placed.y * size + run.made.up * self.size, scale: run.made.scale,
                            ..self.glyph(&run.face, placed.glyph, character, first + placed.first, x + side * size)
                        });
                    }
                    let mut before = 0.0;
                    for (at, &character) in word[run.first..run.end].iter().enumerate() {
                        shape.units.push(Unit { character, x: x + before * size, advance: (shaped.free[at] - before) * size });
                        before = shaped.edges[at];
                        shape.positions.push((x + before * size).min(1_000_000.0).round() as i32);
                    }
                    x += shaped.width() * size;
                }
                None => for at in run.first..run.end {
                    let (character, next) = (word[at], word.get(at + 1).copied());
                    let advance = self.plain_advance(&run.face, character, next);
                    if !unseen(character) {
                        let id = run.face.as_ref().map_or(0, |face| self.plain_glyph(face, character, next));
                        shape.glyphs.push(self.glyph(&run.face, id, character, shape.units.len(), if self.rtl { x + advance } else { x }));
                    }
                    shape.units.push(Unit { character, x, advance });
                    x += advance;
                    shape.positions.push(x.min(1_000_000.0).round() as i32);
                },
            }
        }
        x.min(1_000_000.0)
    }

    /// Add a character that stands for itself, and give the place after it.
    fn place_plain(&self, shape: &mut Shape, character: char, mut x: f32, previous: &mut Option<usize>) -> f32 {
        if unseen(character) {
            // The glyph right before it can change its form. This one only
            // has a place for the caret.
            if let Some(last) = previous.map(|at| &mut shape.glyphs[at]).filter(|last| last.first + 1 == shape.units.len()) {
                if let Some(face) = last.face.clone().filter(|_| is_selector(character)) {
                    let (chosen, id) = self.reselected(&face, last.id, self.shown(last.character), character);
                    if id != last.id || !Arc::ptr_eq(&chosen, &face) {
                        let advance = chosen.font.advance(id, self.size).clamp(0.0, 8192.0);
                        if let Some(unit) = shape.units.last_mut() {
                            unit.advance = advance;
                            x = (unit.x + advance).min(1_000_000.0);
                        }
                        let chosen = Some(chosen);
                        *last = self.glyph(&chosen, id, last.character, last.first, if self.rtl { x } else { last.x });
                        if let Some(end) = shape.positions.last_mut() { *end = x.round() as i32; }
                        self.cover(shape, &chosen);
                    }
                }
            }
            shape.units.push(Unit { character, x, advance: 0.0 });
            shape.positions.push(x.round() as i32);
            return x;
        }
        let shown = self.shown(character);
        let face = self.face(shown);
        let id = face.as_ref().map_or(0, |face| self.plain_glyph(face, character, None));
        if let (Some(face), Some(before)) = (&face, previous.map(|at| &shape.glyphs[at])) {
            if before.face.as_ref().is_some_and(|before| Arc::ptr_eq(before, face)) {
                // Caret positions stay monotonic even for hostile kern tables.
                x = (x + self.kerning(face, before.id, id)).clamp(shape.units[before.first].x, 1_000_000.0);
                // Characters without a picture stay between the two.
                let place = before.first + 1;
                shape.positions[place..].fill(x.round() as i32);
                shape.units[place..].iter_mut().for_each(|unit| unit.x = x);
            }
        }
        self.cover(shape, &face);
        let advance = self.plain_advance(&face, character, None);
        *previous = Some(shape.glyphs.len());
        shape.glyphs.push(self.glyph(&face, id, character, shape.units.len(), if self.rtl { x + advance } else { x }));
        shape.units.push(Unit { character, x, advance });
        x = (x + advance).min(1_000_000.0);
        shape.positions.push(x.round() as i32);
        x
    }

    pub fn fit(&self, text: &str, pixels: i32) -> String {
        let shape = self.shape(text);
        if shape.width() <= pixels {
            return text.to_owned();
        }
        let suffix = "...";
        // Letters that change or have room between them are measured as they stand.
        let measure = |text: &str| if self.transform.is_some() || self.spacing != [0; 2] { self.shape(text).width() } else { self.measure(text) };
        let allowance = (pixels - measure(suffix)).max(0);
        // No part of a character of the reader stands alone.
        let characters: Vec<char> = text.chars().collect();
        let whole = |count: usize| crate::text_graphemes::floor(&characters, count);
        let mut count = whole(shape.fitting_count(0, allowance));
        if pixels < measure(suffix) {
            return characters[..whole(shape.fitting_count(0, pixels.max(0)))].iter().collect();
        }
        // Joining a prefix and an ellipsis introduces a new kerning pair.
        while count > 0 {
            let joined: String = text.chars().take(count).chain(suffix.chars()).collect();
            if measure(&joined) <= pixels { return joined; }
            count = whole(count - 1);
        }
        text.chars().take(count).chain(suffix.chars()).collect()
    }
}

fn same(first: &Option<Arc<Face>>, second: &Option<Arc<Face>>) -> bool {
    match (first, second) { (Some(first), Some(second)) => Arc::ptr_eq(first, second), (first, second) => first.is_none() && second.is_none() }
}

impl Shape {
    #[cfg(test)]
    pub(crate) fn glyph_ids(&self) -> impl Iterator<Item = u16> + '_ { self.glyphs.iter().map(|glyph| glyph.id) }

    /// The characters whose pictures it has.
    #[cfg(test)]
    pub(crate) fn pictures(&self) -> String { self.glyphs.iter().map(|glyph| glyph.character).collect() }

    /// Move each character by the space before it and all that came earlier.
    /// The space after a character belongs to its own part of the line.
    fn spread(mut self, mut spaces: impl FnMut(&Unit) -> [i32; 2]) -> Self {
        let mut offsets = Vec::with_capacity(self.units.len());
        let mut offset = 0i32;
        self.places = Default::default();
        for (index, unit) in self.units.iter_mut().enumerate() {
            let [before, after] = spaces(unit);
            offset = offset.saturating_add(before).clamp(-1_000_000, 1_000_000);
            offsets.push(offset);
            unit.x = (unit.x + offset as f32).clamp(-1_000_000.0, 1_000_000.0);
            self.positions[index] = self.positions[index].saturating_add(offset).clamp(-1_000_000, 1_000_000);
            unit.advance += after as f32;
            offset = offset.saturating_add(after).clamp(-1_000_000, 1_000_000);
        }
        for glyph in &mut self.glyphs { glyph.x = (glyph.x + offsets[glyph.first] as f32).clamp(-1_000_000.0, 1_000_000.0); }
        if let Some(last) = self.positions.last_mut() { *last = last.saturating_add(offset).clamp(-1_000_000, 1_000_000); }
        self.non_monotonic = self.positions.windows(2).any(|pair| pair[1] < pair[0]);
        self
    }

    /// Show the soft hyphen that this text ends with. The text stays as it is.
    pub(crate) fn with_hyphen(mut self, hyphen: impl FnOnce(bool) -> Shape, spacing: i32) -> Self {
        let Some(last) = self.units.last_mut().filter(|last| last.character == SOFT_HYPHEN && last.advance == 0.0) else { return self };
        let hyphen = hyphen(self.rtl);
        self.places = Default::default();
        let place = last.x + spacing as f32;
        let width = hyphen.width().saturating_add(spacing);
        last.advance += width as f32;
        let first = self.units.len() - 1;
        self.glyphs.extend(hyphen.glyphs.into_iter().map(|glyph| Glyph { first, count: 1, x: glyph.x + place, ..glyph }));
        if let Some(end) = self.positions.last_mut() { *end = end.saturating_add(width).clamp(-1_000_000, 1_000_000); }
        self.non_monotonic = self.positions.windows(2).any(|pair| pair[1] < pair[0]);
        self.waits.extend(hyphen.waits);
        self
    }

    pub(crate) fn waiting(mut self, waits: std::collections::HashMap<char, crate::fonts::Wait>) -> Self {
        self.waits = waits;
        self
    }

    /// The same picture for a text whose letters became these. `places` tells
    /// for each character here which one of the text it stands for.
    pub(crate) fn standing_for(mut self, text: &[char], places: &[usize]) -> Self {
        let count = self.units.len().min(places.len());
        let first = |own: usize| places[..count].partition_point(|&place| place < own);
        let end = self.units.last().map_or(0.0, |last| last.x + last.advance);
        let units = text.iter().enumerate().map(|(at, &character)| {
            let own = &self.units[first(at)..first(at + 1)];
            let x = own.first().or(self.units.get(first(at))).map_or(end, |unit| unit.x);
            Unit { character, x, advance: own.last().map_or(0.0, |last| last.x + last.advance - x) }
        }).collect();
        self.positions = (0..=text.len()).map(|at| self.positions[first(at)]).collect();
        for glyph in &mut self.glyphs {
            let last = (glyph.first + glyph.count).min(count).saturating_sub(1);
            let own = [glyph.first, last].map(|at| places.get(at).copied().unwrap_or(0));
            (glyph.first, glyph.count) = (own[0], own[1] - own[0] + 1);
        }
        self.units = units;
        self.non_monotonic = self.positions.windows(2).any(|pair| pair[1] < pair[0]);
        self
    }

    /// The characters whose picture begins with one before them.
    pub(crate) fn joined(&self) -> Vec<bool> {
        let mut whole = vec![false; self.units.len()];
        for glyph in self.glyphs.iter().filter(|glyph| glyph.count > 1) {
            let end = (glyph.first + glyph.count).min(whole.len());
            whole[(glyph.first + 1).min(end)..end].fill(true);
        }
        whole
    }

    /// Whether a character takes room of its own.
    pub(crate) fn advances(&self, at: usize) -> bool { self.units.get(at).is_some_and(|unit| unit.advance > 0.0) }

    /// Put room before and after each character.
    pub(crate) fn stretched(self, rooms: &[[i32; 2]]) -> Self {
        let mut rooms = rooms.iter();
        self.spread(|_| rooms.next().copied().unwrap_or_default())
    }

    /// Put space between the characters of a reader. A picture of several
    /// characters stays whole.
    pub(crate) fn with_letter_spacing(self, spacing: i32) -> Self {
        if spacing == 0 { return self; }
        let mut whole = self.joined().into_iter();
        let mut letters = Letters::default();
        self.spread(|unit| {
            let inside = whole.next() == Some(true);
            [if letters.room(unit.character) && !inside { spacing } else { 0 }, 0]
        })
    }

    /// Preserve original font positions and add spacing only after advancing spaces.
    pub(crate) fn with_word_spacing(self, spacing: i32) -> Self {
        if spacing == 0 { return self; }
        self.spread(|unit| [0, if is_word_separator(unit.character) && unit.advance > 0.0 { spacing } else { 0 }])
    }

    /// The existing bitmap glyphs also use shaped positions when spaces move.
    pub(crate) fn bitmap_word_spaced(text: &str, scale: i32, spacing: i32, bold: bool, italic: bool) -> Self {
        let (mut glyphs, mut units) = (Vec::new(), Vec::new());
        let mut positions = vec![0];
        let advance = (GLYPH_ADVANCE * scale) as f32;
        let mut x = 0.0f32;
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            let advance = if character == SOFT_HYPHEN { 0.0 } else { advance };
            glyphs.push(Glyph { face: None, id: 0, character, first: units.len(), count: 1, x, y: 0.0, bold, shear: if italic { 0.2 } else { 0.0 }, mirrored: false, scale: 1.0, upright: None, narrow: 1.0 });
            units.push(Unit { character, x, advance });
            x = (x + advance).min(1_000_000.0);
            positions.push(x.round() as i32);
        }
        Self { glyphs, units, positions, size: (8 * scale) as f32, scale,
            ascent: GLYPH_HEIGHT * scale, descent: 2 * scale, central: 0, non_monotonic: false, rtl: false, waits: Default::default(), places: Default::default() }.with_word_spacing(spacing)
    }

    /// The rows of pixels that the text paints, from its upper side down: the
    /// first row, and the left and the right edge of each one.
    pub(crate) fn ink(&self) -> Ink {
        let mut ink = Ink::default();
        self.each_row(|_| true, |_, row, edges| ink.add(row, edges));
        ink
    }

    /// The parts that the letters cover in some rows, in order from the left.
    /// What is between two edges of the same letter counts too.
    pub(crate) fn crossed(&self, [first, last]: [i32; 2], all: bool) -> Vec<[i32; 2]> {
        let mut letters: Vec<(usize, [i32; 2])> = Vec::new();
        self.each_row(|character| all || !keeps_lines(character), |glyph, row, edges| {
            if row < first || row >= last { return; }
            match letters.last_mut().filter(|own| own.0 == glyph) {
                Some((_, own)) => *own = [own[0].min(edges[0]), own[1].max(edges[1])],
                None => letters.push((glyph, edges)),
            }
        });
        let mut parts: Vec<[i32; 2]> = letters.into_iter().map(|letter| letter.1).collect();
        parts.sort_unstable();
        parts
    }

    /// The left and the right edge of each row that a glyph paints, glyph
    /// after glyph, for the characters that count.
    fn each_row(&self, counts: impl Fn(char) -> bool, mut add: impl FnMut(usize, i32, [i32; 2])) {
        for (number, (&origin, glyph)) in self.places().iter().zip(&self.glyphs).enumerate().filter(|(_, (_, glyph))| !unseen(glyph.character) && !glyph.character.is_whitespace() && counts(glyph.character)) {
            let up = glyph.y.round() as i32;
            let Some(face) = &glyph.face else {
                let slant = if glyph.shear != 0.0 { 2 } else { 0 };
                let width = (crate::paint::GLYPH_WIDTH + slant) * self.scale + i32::from(glyph.bold);
                for row in 0..GLYPH_HEIGHT * self.scale { add(number, self.ascent - GLYPH_HEIGHT * self.scale - up + row, [origin, origin + width]); }
                continue;
            };
            let color = face.color_glyph(glyph.id, self.size * glyph.scale, 0);
            let bitmap = if color.is_some() { None } else { self.picture(face, glyph) };
            let (left, top, width, height) = match (&color, &bitmap) {
                (Some(picture), _) => (picture.left, picture.top, picture.width, picture.height),
                (_, Some(bitmap)) => (bitmap.left, bitmap.top, bitmap.width, bitmap.height),
                _ => continue,
            };
            let covered = |row: usize, column: usize| {
                let at = row * width + if glyph.mirrored { width - 1 - column } else { column };
                color.as_ref().map_or_else(|| bitmap.as_ref().is_some_and(|bitmap| bitmap.coverage[at] != 0), |picture| picture.pixels[at] >> 24 != 0)
            };
            for row in 0..height {
                let Some(first) = (0..width).find(|&column| covered(row, column)) else { continue };
                let last = (first..width).rev().find(|&column| covered(row, column)).unwrap_or(first);
                let slant = (-(top + row as i32) as f32 * glyph.shear).round() as i32;
                let bold = i32::from(glyph.bold && color.is_none());
                if let Some([right, down]) = glyph.upright {
                    // The letter stands in a line that runs down. Its columns
                    // are rows of the line, and its right side is above.
                    let along = origin.saturating_add(down.round() as i32).saturating_add(top).saturating_add(row as i32);
                    let start = self.ascent - self.central - right.round() as i32 - left - slant;
                    for column in first as i32..=last as i32 + bold { add(number, start - 1 - column, [along, along + 1]); }
                } else {
                    let start = origin.saturating_add(self.side(glyph, left, width)).saturating_add(slant);
                    add(number, self.ascent + top - up + row as i32, [start + first as i32, start + last as i32 + 1 + bold]);
                }
            }
        }
    }

    /// Conservative actual ink, including synthetic bold/italic and the
    /// existing bitmap fallback if a later glyph cache access is unavailable.
    /// Called only by opacity paint preflight after admitting glyph visits.
    pub(crate) fn paint_bounds(&self) -> crate::paint::ClipRect {
        use crate::paint::ClipRect;
        let mut bounds = ClipRect::new(0, 0, self.width(), self.height());
        let mut include = |rect: ClipRect| {
            if rect.left < rect.right && rect.top < rect.bottom {
                bounds.left = bounds.left.min(rect.left);
                bounds.top = bounds.top.min(rect.top);
                bounds.right = bounds.right.max(rect.right);
                bounds.bottom = bounds.bottom.max(rect.bottom);
            }
        };
        for (&origin, glyph) in self.places().iter().zip(&self.glyphs).filter(|(_, glyph)| !unseen(glyph.character)) {
            if let Some([right, down]) = glyph.upright {
                // The picture turns with the line, and what is on its right
                // side is above the line then.
                let Some(bitmap) = glyph.face.as_ref().and_then(|face| self.picture(face, glyph)) else { continue };
                let slant = (bitmap.height as f32 * glyph.shear).ceil() as i32 + (bitmap.top as f32 * glyph.shear).abs().ceil() as i32 + 1;
                let left = (right.round() as i32).saturating_add(bitmap.left).saturating_sub(slant);
                let width = (bitmap.width as i32).saturating_add(2 * slant).saturating_add(i32::from(glyph.bold));
                include(ClipRect::new(origin.saturating_add(down.round() as i32).saturating_add(bitmap.top),
                    (self.ascent - self.central).saturating_sub(left).saturating_sub(width), bitmap.height as i32, width));
                continue;
            }
            let up = glyph.y.round() as i32;
            if let Some(face) = &glyph.face {
                if let Ok(bitmap) = face.glyph(glyph.id, self.size * glyph.scale) {
                    let slant = |row: i32| (-row as f32 * glyph.shear).round() as i32;
                    let first = slant(bitmap.top);
                    let last = slant(bitmap.top.saturating_add(bitmap.height.saturating_sub(1) as i32));
                    include(ClipRect::new(
                        origin.saturating_add(self.side(glyph, bitmap.left, bitmap.width)).saturating_add(first.min(last)),
                        self.ascent.saturating_add(bitmap.top).saturating_sub(up),
                        (bitmap.width as i32).saturating_add(first.abs_diff(last) as i32).saturating_add(i32::from(glyph.bold)),
                        bitmap.height as i32,
                    ));
                }
            }
            include(ClipRect::new(origin, self.ascent - GLYPH_HEIGHT * self.scale,
                (crate::paint::GLYPH_WIDTH + if glyph.shear != 0.0 { 2 } else { 0 }) * self.scale + i32::from(glyph.bold),
                GLYPH_HEIGHT * self.scale));
        }
        bounds
    }

    /// Caret positions for text that a picture draws. There is nothing to paint.
    pub(crate) fn placed(positions: Vec<i32>, rtl: bool, ascent: i32, descent: i32) -> Self {
        let non_monotonic = positions.windows(2).any(|pair| pair[1] < pair[0]);
        Self { glyphs: Vec::new(), units: Vec::new(), positions, size: 1.0, scale: 1, ascent, descent, central: 0, non_monotonic, rtl, waits: Default::default(), places: Default::default() }
    }

    pub fn width(&self) -> i32 {
        self.positions.last().copied().unwrap_or(0)
    }
    pub fn height(&self) -> i32 {
        self.ascent + self.descent
    }
    pub fn len(&self) -> usize {
        self.units.len()
    }
    /// The side of a character where the text begins, from the left.
    pub fn x(&self, index: usize) -> i32 {
        let along = self.along(index);
        if self.rtl { self.width() - along } else { along }
    }
    /// The middle of the room that some characters have themselves, from the
    /// left.
    pub(crate) fn middle(&self, start: usize, end: usize) -> i32 {
        let own = self.units.get(start..end.min(self.units.len())).unwrap_or_default();
        let Some(from) = own.first().map(|unit| unit.x) else { return self.x(start) };
        let to = own.iter().map(|unit| unit.x + unit.advance).fold(from, f32::max);
        let middle = ((from + to) / 2.0).round() as i32;
        if self.rtl { self.width() - middle } else { middle }
    }
    /// How much room the characters before this one take.
    pub(crate) fn along(&self, index: usize) -> i32 {
        self.positions
            .get(index)
            .copied()
            .unwrap_or_else(|| self.width())
    }
    /// Where a glyph starts, from the left side of the text.
    fn pen(&self, glyph: &Glyph) -> f32 { if self.rtl { self.width() as f32 - glyph.x } else { glyph.x } }
    #[cfg(test)]
    fn left(&self, glyph: &Glyph) -> i32 { self.pen(glyph).round() as i32 }

    /// The first pixel of each glyph, from the left side of the text.
    fn places(&self) -> &[i32] {
        self.places.get_or_init(|| {
            let mut column: Option<(&Arc<Face>, bool)> = None;
            let mut all: Vec<(usize, places::Ink)> = self.glyphs.iter().enumerate().map(|(at, glyph)| {
                let mut ink = places::Ink { pen: self.pen(glyph), ideal: None, drawn: [0.0; 2], column: false };
                // Pictures with colors have no program that changes them.
                let Some(face) = glyph.face.as_ref().filter(|face| glyph.upright.is_none() && !unseen(glyph.character) && !face.font.has_colors()) else { return (at, ink) };
                let Some([ideal, drawn]) = face.glyph(glyph.id, self.size * glyph.scale).ok().and_then(|bitmap| bitmap.ink) else { return (at, ink) };
                let advance = face.font.advance(glyph.id, self.size * glyph.scale);
                let mirror = |[left, right]: [f32; 2], advance: f32| if glyph.mirrored { [advance - right, advance - left] } else { [left, right] };
                if column.is_none_or(|(last, _)| !Arc::ptr_eq(last, face)) { column = Some((face, face.font.has_columns())); }
                ink = places::Ink { ideal: Some(mirror(ideal, advance)), drawn: mirror(drawn, advance.round()), column: column.is_some_and(|column| column.1), ..ink };
                (at, ink)
            }).collect();
            all.sort_by(|a, b| a.1.pen.total_cmp(&b.1.pen));
            let inks: Vec<places::Ink> = all.iter().map(|entry| entry.1).collect();
            let mut out = vec![0; all.len()];
            for ((at, _), place) in all.iter().zip(places::places(&inks)) { out[*at] = place; }
            out
        })
    }
    pub fn fitting_count(&self, start: usize, pixels: i32) -> usize {
        let start = start.min(self.len());
        let origin = self.units.get(start).map_or(0.0, |unit| unit.x);
        // A line break removes kerning with the following character. Caret
        // positions include that adjustment and cannot measure a standalone
        // substring, e.g. the A in AV when V moves to the next line.
        self.units[start..]
            .iter()
            .take_while(|unit| (unit.x + unit.advance - origin).round() as i32 <= pixels.max(0))
            .count()
    }
    /// Where a selection can start or end: beside each character of the reader,
    /// and not between letters that share the room of one.
    pub(crate) fn stops(&self) -> Vec<usize> {
        // Places alone do not tell which characters they belong to.
        if self.units.is_empty() { return (0..self.positions.len()).collect(); }
        let characters: Vec<char> = self.units.iter().map(|unit| unit.character).collect();
        let mut stops: Vec<usize> = crate::text_graphemes::starts(&characters).chain([characters.len()]).collect();
        if self.glyphs.iter().any(|glyph| glyph.upright.is_some() && glyph.count > 1) {
            let shared: Vec<bool> = self.shared();
            stops.retain(|&at| shared.get(at) != Some(&true));
        }
        stops
    }
    /// The nearest edge of a character of the reader.
    pub fn hit(&self, x: i32) -> usize {
        let x = if self.rtl { self.width().saturating_sub(x) } else { x };
        let places = self.stops();
        if self.non_monotonic {
            // Signed spacing can move a later caret behind an earlier one.
            let (mut best, mut distance) = (0, i64::MAX);
            for &index in &places {
                let next = (i64::from(x) - i64::from(self.positions[index])).abs();
                if next <= distance { best = index; distance = next; }
            }
            return best;
        }
        let edge = |index: usize| self.positions[index];
        let passed = places.windows(2).take_while(|pair| x >= edge(pair[0]) + (edge(pair[1]) - edge(pair[0])) / 2).count();
        places[passed]
    }
    pub fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, color: u32) {
        self.draw_range(canvas, x, y, color, 0, self.len());
    }
    pub fn draw_range(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        color: u32,
        start: usize,
        end: usize,
    ) {
        self.draw_part(canvas, [x, y], color, 255, start..end);
    }

    /// Whether a letter has colors of its own.
    pub(crate) fn colored(&self) -> bool {
        self.glyphs.iter().any(|glyph| !unseen(glyph.character) && glyph.face.as_ref().is_some_and(|face| face.color_glyph(glyph.id, self.size * glyph.scale, 0).is_some()))
    }

    /// Draw all of the text so that what is behind it shows through.
    pub(crate) fn draw_faint(&self, canvas: &mut Canvas, x: i32, y: i32, color: u32, alpha: u8) { self.draw_part(canvas, [x, y], color, alpha, 0..self.len()); }

    fn draw_part(&self, canvas: &mut Canvas, [x, y]: [i32; 2], color: u32, strength: u8, std::ops::Range { start, end }: std::ops::Range<usize>) {
        let clip = canvas.clip();
        for (&place, glyph) in self.places().iter().zip(&self.glyphs).filter(|(_, glyph)| !unseen(glyph.character) && glyph.first < end && start < glyph.first + glyph.count) {
            let left = x.saturating_add(place);
            if !self.waits.is_empty() && self.waits.get(&glyph.character).is_some_and(crate::fonts::Wait::hides) { continue; }
            // A part of a ligature is the part of the picture above it.
            if glyph.first < start || glyph.first + glyph.count > end {
                let part = [start.max(glyph.first), end.min(glyph.first + glyph.count)].map(|at| x.saturating_add(self.x(at)));
                let part = crate::paint::ClipRect { left: part[0].min(part[1]), right: part[0].max(part[1]), ..clip };
                let part = clip.intersect(part);
                canvas.set_clip(Some(part));
                self.draw_glyph(canvas, glyph, [left, y], (color, strength), part);
                canvas.set_clip(Some(clip));
            } else {
                self.draw_glyph(canvas, glyph, [left, y], (color, strength), clip);
            }
        }
    }

    /// Where the picture of a glyph starts, from the place of the glyph.
    fn side(&self, glyph: &Glyph, left: i32, width: usize) -> i32 {
        let Some(face) = glyph.face.as_ref().filter(|_| glyph.mirrored) else { return left };
        (face.font.advance(glyph.id, self.size * glyph.scale).round() as i32).saturating_sub(left).saturating_sub(width as i32)
    }

    fn draw_glyph(&self, canvas: &mut Canvas, glyph: &Glyph, [origin, y]: [i32; 2], color: (u32, u8), clip: crate::paint::ClipRect) {
        let Some([right, down]) = glyph.upright else { return self.paint_glyph(canvas, glyph, origin, y, color, clip) };
        canvas.level((origin, y.saturating_add(self.ascent - self.central)), |canvas, (x, y)| {
            let (left, top) = (x.saturating_add(right.round() as i32), y.saturating_add(down.round() as i32).saturating_sub(self.ascent));
            let clip = canvas.clip();
            self.paint_glyph(canvas, glyph, left, top, color, clip);
        });
    }

    fn paint_glyph(&self, canvas: &mut Canvas, glyph: &Glyph, origin: i32, y: i32, (color, strength): (u32, u8), clip: crate::paint::ClipRect) {
        let faint = |alpha: u8| if strength == 255 { alpha } else { (u32::from(alpha) * u32::from(strength) / 255) as u8 };
        let y = y.saturating_sub(glyph.y.round() as i32);
        if let Some(face) = &glyph.face {
            // Colors have no bold or slanted form that a painter could make.
            if let Some(picture) = face.color_glyph(glyph.id, self.size * glyph.scale, color) {
                let (left, top) = (origin.saturating_add(self.side(glyph, picture.left, picture.width)), y.saturating_add(self.ascent).saturating_add(picture.top));
                let part = |from: i32, low: i32, high: i32, size: usize| low.saturating_sub(from).max(0) as usize..(high.saturating_sub(from).max(0) as usize).min(size);
                for row in part(top, clip.top, clip.bottom, picture.height) {
                    for column in part(left, clip.left, clip.right, picture.width) {
                        let pixel = picture.pixels[row * picture.width + if glyph.mirrored { picture.width - 1 - column } else { column }];
                        canvas.blend_pixel(left + column as i32, top + row as i32, pixel, faint((pixel >> 24) as u8));
                    }
                }
                return;
            }
            if let Some(bitmap) = self.picture(face, glyph) {
                let top = y.saturating_add(self.ascent).saturating_add(bitmap.top);
                let first = clip.top.saturating_sub(top).max(0) as usize;
                let last = (clip.bottom.saturating_sub(top).max(0) as usize).min(bitmap.height);
                for row in first..last {
                    let baseline_y = bitmap.top + row as i32;
                    let slant = (-baseline_y as f32 * glyph.shear).round() as i32;
                    let left = origin.saturating_add(self.side(glyph, bitmap.left, bitmap.width)).saturating_add(slant);
                    let first_col = clip
                        .left
                        .saturating_sub(left)
                        .saturating_sub(i32::from(glyph.bold))
                        .max(0) as usize;
                    let last_col =
                        (clip.right.saturating_sub(left).max(0) as usize).min(bitmap.width);
                    for col in first_col..last_col {
                        let alpha = bitmap.coverage[row * bitmap.width + if glyph.mirrored { bitmap.width - 1 - col } else { col }];
                        if alpha == 0 {
                            continue;
                        }
                        let alpha = faint(alpha);
                        let px = left + col as i32;
                        let py = top + row as i32;
                        canvas.blend_pixel(px, py, color, alpha);
                        if glyph.bold {
                            canvas.blend_pixel(px + 1, py, color, alpha);
                        }
                    }
                }
                return;
            }
        }
        // A missing or rejected outline stays visible through the original
        // bitmap fallback; it cannot remove surrounding page text.
        let mut buffer = [0; 4];
        let character = if glyph.character == '\u{a0}' {
            ' '
        } else {
            glyph.character
        };
        let text = character.encode_utf8(&mut buffer);
        let top = y + self.ascent - GLYPH_HEIGHT * self.scale;
        canvas.styled_text(origin, top, text, self.scale, color, glyph.shear != 0.0);
        if glyph.bold {
            canvas.styled_text(origin + 1, top, text, self.scale, color, glyph.shear != 0.0);
        }
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
