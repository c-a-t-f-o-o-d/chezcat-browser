//! Glyphs and places of words by the rules of their font: ligatures, other
//! forms by context, kerning, and marks on their letters.
//! https://learn.microsoft.com/en-us/typography/script-development/standard
use crate::font::layout::{Feature, Hidden, Plan, Slot, Tables, Tag, Widths, NEXT};
use crate::font::Font;
use crate::text_canonical;
use crate::text_clusters;
use crate::text_indic::{self, Forms};
use crate::text_myanmar;
use crate::text_joining::{join_between, places_between, script_joins, Form, Place};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
#[path = "text_hangul.rs"]
mod hangul;
#[path = "text_spacing.rs"]
pub(crate) mod spacing;
#[path = "text_capitals.rs"]
pub(crate) mod capitals;
use capitals::{Caps, Means, Tongue};

const ALWAYS: u32 = 1;
pub(crate) const LIGATURES: u32 = 2;
/// Features that a page asks for apply to every glyph.
const CHOSEN: u32 = 1 << 31;
/// Those of the usual features that a page can turn off. The others belong to
/// the script or are always needed.
const SWITCHED: [&Tag; 5] = [b"locl", b"ccmp", b"calt", b"liga", b"clig"];
/// https://www.w3.org/TR/css-text-3/#letter-spacing-property
const OPTIONAL: [&Tag; 4] = [b"liga", b"clig", b"dlig", b"hlig"];
/// Forms and places that are for letters next to each other.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/featurelist
const LEVEL: [&Tag; 14] = [b"chws", b"apkn", b"calt", b"clig", b"liga", b"rclt", b"cswh", b"kern", b"dist", b"curs", b"palt", b"halt", b"cpsp", b"opbd"];
/// The forms for vertical text. Its orientation chooses one of the first two,
/// and never the last, which has turned glyphs.
const TURNED: [&Tag; 3] = [b"vert", b"vrtr", b"vrt2"];
/// The forms for formulas: smaller letters in scripts, letters without dots
/// below accents and flat accents. Fonts have them for a script of their own.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/math#opentype-layout-tags-used-with-the-math-table
const FORMULA: [&Tag; 3] = [b"ssty", b"dtls", b"flac"];
/// The glyphs that get the form for their orientation.
const STANDING: u32 = 1 << 30;
/// Other and mirrored forms for the direction of the line, the two from left to
/// right first. A character whose partner is shown is mirrored already.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/ttochap1#left-to-right-and-right-to-left-text
const SIDES: [(&Tag, u32); 4] = [(b"ltra", TO_RIGHT), (b"ltrm", TO_RIGHT), (b"rtla", TO_LEFT), (b"rtlm", MIRRORED)];
const TO_RIGHT: u32 = 1 << 29;
const TO_LEFT: u32 = 1 << 28;
const MIRRORED: u32 = 1 << 27;
/// The features that change the widths of glyphs side by side and the heights
/// of glyphs below each other.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/featurelist
struct Widening { kerning: &'static Tag, proportional: &'static Tag, companion: &'static Tag, contextual: &'static Tag, half: &'static Tag, fixed: &'static [&'static Tag], free: &'static [&'static Tag] }
const WIDTHS: Widening = Widening { kerning: b"kern", proportional: b"palt", companion: b"apkn", contextual: b"chws", half: b"halt", fixed: &[b"chws", b"fwid", b"halt", b"hwid", b"qwid", b"twid", b"tnum"], free: &[b"palt", b"pwid", b"pkna"] };
const HEIGHTS: Widening = Widening { kerning: b"vkrn", proportional: b"vpal", companion: b"vapk", contextual: b"vchw", half: b"vhal", fixed: &[b"vchw", b"vhal"], free: &[b"vpal", b"valt"] };
/// Glyphs that are kerned unless the page says otherwise.
const KERNED: u32 = 1 << 26;
/// Capitals that become small ones, letters that do, and the glyphs of raised
/// or lowered text.
const LOWERED: u32 = 1 << 24;
const SMALL: u32 = 1 << 23;
const SHIFTED: u32 = 1 << 22;
/// Signs without a script between Chinese, Japanese or Korean letters.
const SIGNS: Tag = *b"sign";
/// The scripts whose letters are all equally wide.
const EVEN: [Tag; 9] = [SIGNS, *b"hani", *b"hira", *b"kana", *b"hang", *b"bopo", *b"yiii", *b"nshu", *b"tang"];
/// The scripts, languages and settings that a face has rules for at a time.
const MAX_RULES: usize = 64;
const MYANMAR: Tag = *b"mymr";
/// The forms of joining letters, in the order in which fonts replace them.
const FORMS: [(&Tag, Place, u32); 4] = [(b"isol", Place::Alone, 4), (b"fina", Place::Last, 8), (b"medi", Place::Middle, 16), (b"init", Place::First, 32)];
/// Words that a face remembers, and the longest one of them.
const MAX_WORDS: usize = 4096;
const MAX_REMEMBERED: usize = 32;

/// A glyph with its place, in em with y upward from the start of the word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub(crate) glyph: u16,
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// What the rules add to the height of an upright glyph.
    pub(crate) down: f32,
    /// The characters that it stands for, together with the other glyphs of
    /// the same ones.
    pub(crate) first: usize,
    pub(crate) count: usize,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Word {
    pub(crate) glyphs: Vec<Placed>,
    /// Where each character ends. The parts of a ligature have equal widths,
    /// and marks end where their letter does.
    pub(crate) edges: Vec<f32>,
    /// Where it ends when the line ends with it, without kerning to the next.
    pub(crate) free: Vec<f32>,
}

impl Word {
    pub(crate) fn width(&self) -> f32 { self.edges.last().copied().unwrap_or(0.0) }

    /// This word for another text, as `placed` says.
    pub(crate) fn of(&self, places: &[usize], count: usize) -> Self {
        Self { glyphs: self.glyphs.clone(), edges: self.edges.clone(), free: self.free.clone() }.placed(places, count)
    }

    /// The same word for a text of `count` other characters. Each letter stands
    /// for those from its place up to the next one.
    fn placed(mut self, places: &[usize], count: usize) -> Self {
        for glyph in &mut self.glyphs {
            let first = places[glyph.first];
            let end = places[glyph.first..].iter().skip(glyph.count).copied().find(|&place| place > first).unwrap_or(count);
            (glyph.first, glyph.count) = (first, end - first);
        }
        let last = |at: usize| places.partition_point(|&place| place <= at).saturating_sub(1);
        self.edges = (0..count).map(|at| self.edges[last(at)]).collect();
        self.free = (0..count).map(|at| self.free[last(at)]).collect();
        self
    }
}

/// The rules for a script and language, if the font has some, and the words in it, apart by
/// ligatures, direction and the letters that join from outside.
#[derive(Debug)]
struct Rules { widths: Fitted, script: Option<Tag>, language: Option<Tag>, stance: Stance, features: Box<[(Tag, u32)]>, variants: Box<[(Tag, u32)]>, caps: Caps, tongue: Tongue, shift: Shift, plan: Plan, stages: usize, active: bool, kerning: bool, syllables: Option<Syllables>, myanmar: bool, words: [HashMap<Box<[char]>, Arc<Word>>; 16] }

/// What the rules do with letters and signs that are equally wide.
#[derive(Debug, Default)]
struct Fitted {
    /// The font has other widths for these glyphs, and the page does not ask
    /// for them. They are not kerned.
    even: Option<Plan>,
    /// Halves the signs that `spacing` names.
    half: Option<Plan>,
    /// The signs have other spaces between them, or all glyphs fixed widths.
    unkerned: bool,
}

/// How a font writes the syllables of an Indic script: by its newer or older
/// rules, with the first stage after the last order and the known consonants.
#[derive(Debug)]
struct Syllables { script: text_indic::Script, newer: bool, last: usize, forms: RefCell<HashMap<char, Forms>> }

/// A font with the rules for a script, for questions about its consonants.
struct Asked<'a> { font: &'a Font, plan: &'a Plan, own: &'a Syllables }

impl text_indic::Font for Asked<'_> {
    fn glyph(&self, character: char) -> u16 { self.font.glyph_index(character) }

    fn forms(&self, consonant: char) -> Forms {
        if let Some(known) = self.own.forms.borrow().get(&consonant) { return *known; }
        let [letter, halant] = [consonant, self.own.script.halant()].map(|character| self.font.glyph_index(character));
        let forms = Forms::of(&self.font.layout(), self.plan, self.own.newer, letter, halant);
        self.own.forms.borrow_mut().insert(consonant, forms);
        forms
    }
}

/// How letters stand in their line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Stance {
    /// Next to each other, on a line that is not a vertical one.
    #[default]
    Level,
    /// Below each other in vertical text.
    Upright,
    /// On their side in vertical text. The painter turns them.
    Sideways,
}

/// Letters above or below their usual place, by glyphs of the font.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shift { #[default] None, Sub, Super }

impl Shift {
    fn feature(self) -> Option<&'static Tag> { match self { Self::None => None, Self::Sub => Some(b"subs"), Self::Super => Some(b"sups") } }
}

/// What a text asks of the rules of its font besides the script. The variants
/// come before the features by name, which have the last word.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Choice<'a> {
    pub(crate) language: Option<Tag>,
    /// The language is that of the style, or the rule of the face has had its
    /// say. It counts more than the language of the text.
    pub(crate) settled: bool,
    pub(crate) features: &'a [(Tag, u32)],
    pub(crate) variants: &'a [(Tag, u32)],
    pub(crate) stance: Stance,
    pub(crate) caps: Caps,
    pub(crate) tongue: Tongue,
    pub(crate) shift: Shift,
}

impl<'a> Choice<'a> {
    /// What the properties for features say. The other parts are the usual ones.
    pub(crate) fn of(settings: Option<&'a crate::css::FontSettings>) -> Self {
        settings.map_or(Self::default(), |settings| Self { features: &settings.features, variants: &settings.variants().features, language: settings.language, settled: settings.language.is_some(), ..Self::default() })
    }

    /// Whether the page turns a feature off by its name.
    fn off(&self, tag: &Tag) -> bool { self.features.iter().any(|own| own.0 == *tag && own.1 == 0) }
}

/// How a word is written. A whole word has its glyphs here also in a font
/// without rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Manner<'a> { pub(crate) whole: bool, pub(crate) ligatures: bool, pub(crate) rtl: bool, pub(crate) joined: [bool; 2], pub(crate) choice: Choice<'a> }

#[derive(Debug, Default)]
struct State { rules: Vec<Rules>, count: usize, offers: Vec<(Offer, bool)> }

/// A feature for a script and a language.
type Offer = (Option<Tag>, Option<Tag>, Tag);

/// The rules and the words of one face.
#[derive(Debug, Default)]
pub(crate) struct Shaper {
    state: Mutex<State>,
    /// The ASCII characters that the face has, and those with rules.
    ascii: OnceLock<[u128; 2]>,
    /// What the rule of the face says about features. Text can say otherwise.
    features: Vec<(Tag, u32)>,
    /// The language system that it has instead of that of the text.
    language: Option<Tag>,
    /// The languages that have rules of their own.
    languages: OnceLock<Vec<Tag>>,
}

impl Shaper {
    /// A face whose rule in the page asks for these features and this language.
    pub(crate) fn with(features: Vec<(Tag, u32)>, language: Option<Tag>) -> Self { Self { features, language, ..Self::default() } }

    /// Which ASCII characters the face has, and which of them have rules.
    pub(crate) fn ascii(&self, font: &Font, choice: Choice<'_>, supports: impl Fn(char) -> bool) -> [u128; 2] {
        const LETTERS: u128 = ((1 << 26) - 1) << b'a' | ((1 << 26) - 1) << b'A';
        let ruled = |has: u128, choice| {
            let of = |script, letters| if self.active(font, script, choice) { has & letters } else { 0 };
            of(script('a'), LETTERS) | of(None, !LETTERS)
        };
        let usual = *self.ascii.get_or_init(|| {
            let has = (0..128u8).map(char::from).filter(|&character| supports(character)).fold(0, |has, character| has | 1 << character as u32);
            [has, ruled(has, Choice::default())]
        });
        let choice = self.known(font, choice);
        if choice == self.known(font, Choice::default()) { usual } else { [usual[0], ruled(usual[0], choice)] }
    }

    /// The part of a choice that makes a difference for the font. Most fonts
    /// have the same rules for all languages of a script. The language of the
    /// style counts before that of the rule, and both before that of the text.
    /// https://www.w3.org/TR/css-fonts-4/#feature-variation-precedence
    fn known<'a>(&self, font: &Font, choice: Choice<'a>) -> Choice<'a> {
        let language = if choice.settled { choice.language } else { self.language.or(choice.language) };
        let language = language.filter(|language| self.languages.get_or_init(|| font.layout().languages()).contains(language));
        let tongue = if choice.caps == Caps::Usual { Tongue::Usual } else { choice.tongue };
        Choice { language, settled: self.language.is_some(), tongue, ..choice }
    }

    /// Whether letters of the face are kerned.
    pub(crate) fn kerns(&self, choice: Choice<'_>) -> bool {
        [choice.features, choice.variants, &self.features].iter().find_map(|list| list.iter().rfind(|feature| feature.0 == *b"kern")).is_none_or(|feature| feature.1 != 0)
    }

    /// Whether the font has rules for a feature.
    fn offers(&self, font: &Font, script: Option<Tag>, choice: Choice<'_>, tag: &Tag) -> bool {
        if !font.has_layout() { return false; }
        let language = self.known(font, choice).language;
        let Ok(mut state) = self.state.lock() else { return false };
        let key = (script, language, *tag);
        if let Some(known) = state.offers.iter().find(|own| own.0 == key) { return known.1; }
        let offered = font.layout().plan(&tags(script), language.as_slice(), &[vec![(*tag, ALWAYS)]], &[], font.place()).replaces();
        if state.offers.len() >= MAX_RULES { state.offers.clear(); }
        state.offers.push((key, offered));
        offered
    }

    /// How the font writes capitals for a script. This does not depend on the
    /// characters of the text.
    /// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-variant-caps-prop
    pub(crate) fn capitals(&self, font: &Font, script: Option<Tag>, choice: Choice<'_>, caps: Caps) -> Means {
        let has = |tags: [&Tag; 2]| tags.iter().any(|tag| self.offers(font, script, choice, tag));
        let small = has([b"smcp", b"c2sc"]);
        match caps {
            Caps::Petite | Caps::AllPetite if has([b"pcap", b"c2pc"]) => Means::Own(caps),
            Caps::Small | Caps::Petite => if small { Means::Own(Caps::Small) } else { Means::Made { small: true, large: false } },
            Caps::AllSmall | Caps::AllPetite => if small { Means::Own(Caps::AllSmall) } else { Means::Made { small: true, large: true } },
            Caps::Unicase if !has([b"unic"; 2]) => if small { Means::Own(Caps::Lowered) } else { Means::Made { small: false, large: true } },
            _ => Means::Own(caps),
        }
    }

    /// Whether the font has raised or lowered glyphs for all of a text, or the
    /// page does not want those that it has.
    pub(crate) fn shifts(&self, font: &Font, script: Option<Tag>, text: &[char], choice: Choice<'_>) -> bool {
        let Some(tag) = choice.shift.feature() else { return true };
        self.offers(font, script, choice, tag) && (choice.off(tag) || text.iter().all(|&character| {
            crate::text::unseen(character) || crate::bidi::mark(character) || self.changes(font, script, character, choice, SHIFTED)
        }))
    }

    /// The place of the rules for a script in the list.
    fn rules(&self, state: &mut State, font: &Font, script: Option<Tag>, choice: Choice<'_>) -> usize {
        let choice = self.known(font, choice);
        let Choice { language, settled: _, features, variants, stance, caps, tongue, shift } = choice;
        if let Some(at) = state.rules.iter().position(|rules| rules.script == script && rules.language == language && rules.stance == stance && *rules.features == *features && *rules.variants == *variants && (rules.caps, rules.tongue, rules.shift) == (caps, tongue, shift)) { return at; }
        let every = |tags: &[&Tag]| tags.iter().map(|tag| (**tag, ALWAYS)).collect::<Vec<_>>();
        let late = [(*b"liga", LIGATURES), (*b"clig", LIGATURES)];
        let joining = script.is_some_and(|script| script_joins(&script));
        let mut stages = vec![every(&[b"rvrn"])];
        let clusters = text_clusters::covers(script);
        if clusters {
            let forms = FORMS.map(|(tag, _, bit)| (*tag, bit));
            stages = text_clusters::stages(if joining { &forms } else { &[] }, ALWAYS, LIGATURES);
        } else if script == Some(hangul::SCRIPT) {
            stages = hangul::stages(ALWAYS, LIGATURES);
        } else if joining {
            // Each form is complete before the next one, and ligatures come
            // after all of them.
            stages.push(every(&[b"locl", b"ccmp"]));
            stages.extend(FORMS.iter().map(|(tag, _, bit)| vec![(**tag, *bit)]));
            stages.extend([every(&[b"rlig"]), every(&[b"calt"]), late.into_iter().chain(every(&[b"rclt", b"mset"])).collect()]);
        } else {
            stages.push(every(&[b"locl", b"ccmp", b"rlig", b"calt", b"rclt"]).into_iter().chain(late).collect());
        }
        let mut names = tags(script);
        let mut syllables = None;
        if let Some(own) = text_indic::Script::new(script) {
            // The name of the script tells how the font wants its glyphs. The
            // rules for places have to be of the same kind.
            if let Some(name) = font.layout().script(&names[..if own.has_older() { 2 } else { 1 }]) {
                let last;
                (stages, last) = own.stages(LIGATURES);
                syllables = Some(Syllables { script: own, newer: name == names[0], last, forms: RefCell::default() });
                names = vec![name];
            }
        }
        // Fonts with the older name do not expect another order.
        let myanmar = script == Some(MYANMAR) && font.layout().script(&names[..1]).is_some();
        if myanmar {
            stages = text_myanmar::stages(ALWAYS, LIGATURES);
            names.truncate(1);
        }
        if stance == Stance::Level {
            let first = stages.iter().position(|stage| stage.iter().any(|feature| [b"locl", b"ccmp"].contains(&&feature.0))).unwrap_or(0);
            stages[first].extend(SIDES.map(|(tag, bit)| (*tag, bit)));
        }
        let upright = stance == Stance::Upright;
        let (own, others) = if upright { (&HEIGHTS, &WIDTHS) } else { (&WIDTHS, &HEIGHTS) };
        let mut positions = every(&[own.kerning, b"dist", b"mark", b"mkmk", b"abvm", b"blwm", b"curs"]);
        // The text has the last word, and the rule of the face the first one.
        let mut settings: Vec<(Tag, u32)> = Vec::with_capacity(features.len());
        for list in [&self.features, variants, features] {
            settings.retain(|own| !list.iter().any(|other| other.0 == own.0));
            settings.extend(list);
        }
        settings.retain(|setting| ![others.kerning, others.proportional, others.companion, others.contextual, others.half].contains(&&setting.0));
        if upright {
            // The general model has its required ligatures side by side only:
            // https://learn.microsoft.com/en-us/typography/script-development/use
            for stage in &mut stages { stage.retain(|feature| !LEVEL.contains(&&feature.0) && !(clusters && feature.0 == *b"rlig")); }
            positions.retain(|feature| !LEVEL.contains(&&feature.0));
            settings.retain(|setting| !LEVEL.contains(&&setting.0));
        }
        let widths = self.widths(own, script, |tag| font.layout().plan(&names, language.as_slice(), &[], &[(*tag, ALWAYS)], font.place()), &mut positions, &mut settings);
        if stance != Stance::Level { settings.retain(|setting| !TURNED.contains(&&setting.0)); }
        let mut formula = Vec::new();
        for &(tag, value) in &settings {
            if FORMULA.contains(&&tag) { formula.extend((value != 0).then_some((tag, CHOSEN))); continue; }
            // Spaced letters lose their ligatures unless the text itself asks
            // for them.
            let bit = if OPTIONAL.contains(&&tag) && !features.iter().any(|own| own.0 == tag) { LIGATURES } else { CHOSEN };
            choose(&mut stages, &mut positions, tag, value, bit);
        }
        // What the page asks for by name applies to all glyphs.
        let formed = |tag: &Tag, bit: u32| if settings.iter().any(|own| own.0 == *tag && own.1 != 0) { (*tag, bit | CHOSEN) } else { (*tag, bit) };
        let by_caps: &[(&Tag, u32)] = match caps {
            Caps::Usual => &[],
            Caps::Small | Caps::AllSmall | Caps::Lowered => &[(b"c2sc", LOWERED), (b"smcp", SMALL)],
            Caps::Petite | Caps::AllPetite => &[(b"c2pc", LOWERED), (b"pcap", SMALL)],
            Caps::Unicase => &[(b"unic", SMALL)],
            Caps::Titling => &[(b"titl", SMALL)],
        };
        for (tag, bit) in by_caps.iter().copied().chain(shift.feature().map(|tag| (tag, SHIFTED))).filter(|own| !choice.off(own.0)) {
            for stage in &mut stages { stage.retain(|own| own.0 != *tag); }
            if let Some(last) = stages.last_mut() { last.push(formed(tag, bit)); }
        }
        if stance != Stance::Level { stages.push(vec![(*if stance == Stance::Upright { b"vert" } else { b"vrtr" }, STANDING)]); }
        let tables = Tables { values: &settings, ..font.layout() };
        let mut plan = tables.plan(&names, language.as_slice(), &stages, &positions, font.place());
        let stages = plan.count();
        if !formula.is_empty() { plan.follow(tables.plan(&[*b"math"], &[], &[formula], &[], font.place())); }
        plan.widths = if syllables.is_some() { Widths::Kept } else if clusters || myanmar { Widths::Added } else { Widths::Removed };
        if state.rules.len() >= MAX_RULES { *state = State::default(); }
        state.rules.push(Rules { script, language, stance, features: features.into(), variants: variants.into(), caps, tongue, shift, kerning: !upright && !widths.unkerned && self.kerns(choice), active: widths.even.is_some() || joining || clusters || myanmar || syllables.is_some() || !plan.is_empty(), plan, stages, syllables, myanmar, widths, words: Default::default() });
        state.rules.len() - 1
    }

    /// Choose one way to fit equally wide letters and signs together. What the
    /// page asks for comes first.
    /// https://learn.microsoft.com/en-us/typography/opentype/spec/features_ko#tag-kern
    fn widths(&self, own: &Widening, script: Option<Tag>, plan: impl Fn(&Tag) -> Plan, positions: &mut Vec<Feature>, settings: &mut Vec<(Tag, u32)>) -> Fitted {
        let has = |tag: &Tag| Some(plan(tag)).filter(Plan::places);
        let asked = |tag: &Tag| settings.iter().rfind(|setting| setting.0 == *tag).map(|setting| setting.1 != 0);
        let any = |tags: &[&Tag]| tags.iter().any(|tag| asked(tag) == Some(true));
        let other = |tags: &[&Tag]| tags.iter().any(|tag| ![own.contextual, b"tnum"].contains(tag) && asked(tag) == Some(true));
        let letters = script.is_some_and(|script| EVEN.contains(&script));
        let (kerning, proportional) = (asked(own.kerning), asked(own.proportional) == Some(true));
        let mut fitted = Fitted::default();
        let mut more = Vec::new();
        // This kerning is for the other widths alone.
        if proportional && !any(own.fixed) && asked(own.companion) != Some(false) && has(own.proportional).is_some() { more.push((*own.companion, ALWAYS)); }
        let mut contextual = false;
        if letters && kerning != Some(true) && asked(own.contextual) != Some(false) && !other(own.fixed) && !other(own.free) {
            contextual = has(own.contextual).is_some();
            if contextual { more.push((*own.contextual, ALWAYS)); }
            else if asked(own.half) != Some(false) {
                fitted.half = has(own.half);
                if fitted.half.is_some() { more.push((*own.half, NEXT)); }
            }
        }
        if kerning.is_none() {
            fitted.unkerned = letters && (contextual || any(own.fixed));
            if !proportional && has(own.companion).is_none() { fitted.even = has(own.proportional); }
            if fitted.unkerned { positions.retain(|feature| feature.0 != *own.kerning); }
            else if fitted.even.is_some() || fitted.half.is_some() { for feature in positions.iter_mut().filter(|feature| feature.0 == *own.kerning) { feature.1 = KERNED; } }
        }
        settings.retain(|setting| setting.0 != *own.companion);
        positions.extend(more);
        fitted
    }

    /// Whether there can be rules for a script without a look at them.
    fn possible(font: &Font, script: Option<Tag>) -> bool { font.has_layout() || text_clusters::covers(script) || script.is_some_and(|script| script_joins(&script)) }

    /// Whether the font has rules for text of this script.
    pub(crate) fn active(&self, font: &Font, script: Option<Tag>, choice: Choice<'_>) -> bool { 
        Self::possible(font, script) && self.state.lock().is_ok_and(|mut state| {
            let at = self.rules(&mut state, font, script, choice);
            state.rules[at].active
        })
    }

    /// Whether the font has the rules that the syllables of a script need.
    pub(crate) fn writes(&self, font: &Font, script: Option<Tag>, choice: Choice<'_>) -> bool {
        !needs_rules(script) || self.state.lock().is_ok_and(|mut state| {
            let at = self.rules(&mut state, font, script, choice);
            state.rules[at].syllables.is_some() || state.rules[at].myanmar
        })
    }

    /// Whether the font has a form of its own for an upright character.
    pub(crate) fn stands(&self, font: &Font, script: Option<Tag>, character: char, choice: Choice<'_>) -> bool {
        self.changes(font, script, character, Choice { stance: Stance::Upright, ..choice }, STANDING)
    }

    /// Whether the font has a form of its own for a direction.
    pub(crate) fn turns(&self, font: &Font, script: Option<Tag>, character: char, rtl: bool, choice: Choice<'_>) -> bool {
        self.changes(font, script, character, choice, if rtl { TO_LEFT | MIRRORED } else { TO_RIGHT })
    }

    /// Whether the rules with one of these bits change a character.
    fn changes(&self, font: &Font, script: Option<Tag>, character: char, choice: Choice<'_>, bits: u32) -> bool {
        let glyph = font.glyph_index(character);
        glyph != 0 && font.has_layout() && self.state.lock().is_ok_and(|mut state| {
            let at = self.rules(&mut state, font, script, choice);
            let [with, without] = [bits, 0].map(|bit| {
                let mut run = vec![Slot::default()];
                (run[0].glyph, run[0].features) = (glyph, ALWAYS | bit);
                font.layout().substitute(&state.rules[at].plan, &mut run, false, |_, _| {});
                run.iter().map(|slot| slot.glyph).collect::<Vec<_>>()
            });
            with != without
        })
    }

    /// The form of a single glyph that a formula or its page asks for. Without
    /// a wish, one letter keeps the picture that the font has for it.
    pub(crate) fn letter(&self, font: &Font, character: char, glyph: u16, features: &[(Tag, u32)]) -> u16 {
        if glyph == 0 || !font.has_layout() || features.is_empty() && self.features.is_empty() { return glyph; }
        let Ok(mut state) = self.state.lock() else { return glyph };
        let at = self.rules(&mut state, font, script(character), Choice { features, ..Choice::default() });
        let mut run = vec![Slot::default()];
        (run[0].glyph, run[0].features) = (glyph, CHOSEN);
        font.layout().substitute(&state.rules[at].plan, &mut run, false, |_, _| {});
        if let [slot] = &run[..] { slot.glyph } else { glyph }
    }

    /// The glyphs of a word that the font has pictures for.
    pub(crate) fn word(&self, font: &Font, script: Option<Tag>, text: &[char], manner: Manner<'_>) -> Option<Arc<Word>> {
        let has = |character: char| crate::text::unseen(character) || font.glyph_index(character) != 0;
        // Models with an order of their own know the parts of their signs.
        let own_order = needs_rules(script) || text_clusters::covers(script);
        let fitted = || text_canonical::fitted(text, &has).filter(|_| !own_order || !text.iter().all(|&character| has(character)));
        // Text with other characters for the same does not need rules.
        let mut letters = None;
        let toned = script == Some(hangul::SCRIPT) && hangul::toned(text);
        let ringed = text.iter().skip(1).any(|&character| rings(character));
        let possible = Self::possible(font, script) || toned || ringed || manner.whole;
        if !possible { letters = Some(fitted()?); }
        let kind = [manner.ligatures, manner.rtl, manner.joined[0], manner.joined[1]].iter().rev().fold(0, |kind, &part| 2 * kind + usize::from(part));
        let mut state = self.state.lock().ok()?;
        let at = self.rules(&mut state, font, script, manner.choice);
        let own = &state.rules[at];
        if let Some(word) = own.words[kind].get(text) { return Some(word.clone()); }
        let small = own.caps != Caps::Usual;
        if possible && !small { letters = fitted(); }
        let word = Arc::new(match letters {
            _ if small => {
                let (characters, mut places, mut bits) = lowered(font, own, text, manner.choice);
                match text_canonical::fitted(&characters, &has) {
                    Some(fitted) => {
                        let (characters, at): (Vec<char>, Vec<usize>) = fitted.into_iter().unzip();
                        (places, bits) = at.into_iter().map(|at| (places[at], bits[at])).unzip();
                        shape(font, own, script, &characters, manner, &bits)
                    }
                    None => shape(font, own, script, &characters, manner, &bits),
                }.placed(&places, text.len())
            }
            Some(letters) => {
                let (characters, places): (Vec<char>, Vec<usize>) = letters.into_iter().unzip();
                shape(font, own, script, &characters, manner, &[]).placed(&places, text.len())
            }
            None if own.active || toned || ringed || manner.whole => shape(font, own, script, text, manner, &[]),
            None => return None,
        });
        if text.len() > MAX_REMEMBERED { return Some(word); }
        if state.count >= MAX_WORDS {
            for rules in &mut state.rules { rules.words = Default::default(); }
            state.count = 0;
        }
        state.count += 1;
        state.rules[at].words[kind].insert(text.into(), word.clone());
        Some(word)
    }
}

/// Whether only fonts with rules of their own can write a script.
pub(crate) fn needs_rules(script: Option<Tag>) -> bool { script == Some(MYANMAR) || text_indic::Script::new(script).is_some() }

/// Turn a feature on or off. One that is not among the usual ones works
/// together with the last of them.
fn choose(stages: &mut [Vec<Feature>], positions: &mut Vec<Feature>, tag: Tag, value: u32, bit: u32) {
    let known = |list: &[Feature]| list.iter().any(|feature| feature.0 == tag);
    if stages.iter().any(|stage| known(stage)) {
        if !SWITCHED.contains(&&tag) { return; }
        for stage in stages.iter_mut() {
            if value == 0 { stage.retain(|feature| feature.0 != tag); }
            for feature in stage.iter_mut().filter(|feature| feature.0 == tag) { feature.1 |= bit; }
        }
    } else if let Some(last) = stages.last_mut().filter(|_| value != 0) { last.push((tag, bit)); }
    if value == 0 { positions.retain(|feature| feature.0 != tag); } else if !known(positions) { positions.push((tag, CHOSEN)); }
}

/// Whether the rules with one of these bits change a character of the font.
fn covers(font: &Font, plan: &Plan, character: char, bits: u32) -> bool {
    let glyph = font.glyph_index(character);
    let [with, without] = [bits, 0].map(|bit| {
        let mut run = vec![Slot::default()];
        (run[0].glyph, run[0].features) = (glyph, ALWAYS | bit);
        font.layout().substitute(plan, &mut run, false, |_, _| {});
        run.iter().map(|slot| slot.glyph).collect::<Vec<_>>()
    });
    glyph != 0 && with != without
}

/// The letters that the font draws for small capitals, with their places in the
/// text and the bits of their features. A small letter becomes the small form
/// of its capital, which knows the language. Without that form the font
/// replaces the small letter itself.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/features_pt#smcp
fn lowered(font: &Font, rules: &Rules, text: &[char], choice: Choice<'_>) -> (Vec<char>, Vec<usize>, Vec<u32>) {
    let mut out: Vec<(char, (usize, u32))> = Vec::with_capacity(text.len());
    let all = matches!(rules.caps, Caps::AllSmall | Caps::AllPetite | Caps::Lowered);
    let tags: [&Tag; 2] = match rules.caps {
        Caps::Small | Caps::AllSmall | Caps::Lowered => [b"c2sc", b"smcp"],
        Caps::Petite | Caps::AllPetite => [b"c2pc", b"pcap"],
        // These forms are for all letters alike.
        _ => {
            let bits = vec![SMALL; text.len()];
            return (text.to_vec(), (0..text.len()).collect(), bits);
        }
    };
    let whole = capitals::upper(text, rules.tongue);
    let becomes = |mut letters: &mut dyn Iterator<Item = char>| (&mut letters).all(|letter| !capitals::capital(letter) || covers(font, &rules.plan, letter, LOWERED));
    let mut at = 0;
    while at < text.len() {
        let mut end = at + 1;
        while end < text.len() && (crate::text::unseen(text[end]) || crate::bidi::mark(text[end])) { end += 1; }
        let own = &whole[whole.partition_point(|own| own.1 < at)..whole.partition_point(|own| own.1 < end)];
        let changed = !own.iter().map(|own| own.0).eq(text[at..end].iter().copied());
        let source = |bits: u32| text[at..end].iter().zip(at..end).map(move |(&letter, at)| (letter, (at, bits)));
        if capitals::capital(text[at]) {
            let lower = capitals::small(text[at]).filter(|&lower| !choice.off(tags[1]) && covers(font, &rules.plan, lower, SMALL));
            if !all { out.extend(source(SMALL)); }
            else if becomes(&mut std::iter::once(text[at])) { out.extend(source(LOWERED)); }
            else if let Some(lower) = lower { out.extend(std::iter::once((lower, (at, SMALL))).chain(source(SMALL).skip(1))); }
            else { out.extend(source(0)); }
        } else if rules.caps == Caps::Lowered { out.extend(source(0)); }
        else if changed && !choice.off(tags[1]) && own.iter().any(|own| capitals::capital(own.0)) && becomes(&mut own.iter().map(|own| own.0)) {
            out.extend(own.iter().map(|&(letter, at)| (letter, (at, LOWERED))));
        } else { out.extend(source(if all { SMALL | LOWERED } else { SMALL })); }
        at = end;
    }
    let (letters, rest): (Vec<char>, Vec<(usize, u32)>) = out.into_iter().unzip();
    let (places, bits) = rest.into_iter().unzip();
    (letters, places, bits)
}

fn shape(font: &Font, rules: &Rules, script: Option<Tag>, text: &[char], manner: Manner<'_>, bits: &[u32]) -> Word {
    let (plan, syllables) = (&rules.plan, rules.syllables.as_ref());
    let features = if manner.ligatures { ALWAYS | LIGATURES | CHOSEN | SHIFTED } else { ALWAYS | CHOSEN | SHIFTED };
    let rtl = manner.rtl;
    let joining = script.filter(script_joins);
    // Letters below each other do not join.
    let upright = rules.stance == Stance::Upright;
    let places = joining.map(|_| if upright { vec![Place::Alone; text.len()] } else { places_between(text, manner.joined) }).unwrap_or_default();
    // Older fonts have the joined forms of Arabic as characters.
    let old = joining.filter(|script| script == b"arab" && !upright && !(2..6).any(|stage| plan.uses(stage))).map(|_| join_between(text, manner.joined)).unwrap_or_default();
    let mut run: Vec<Slot> = Vec::with_capacity(text.len());
    let mut before = None;
    let mut common = false;
    for (cluster, &character) in text.iter().enumerate() {
        let unseen = crate::text::unseen(character);
        if let Some((slot, variant)) = run.last_mut().zip(before.filter(|_| unseen).and_then(|before| font.variant(before, character))) {
            slot.glyph = variant;
            before = None;
            continue;
        }
        before = Some(character);
        let has = |character: &char| font.glyph_index(*character) != 0;
        let mut shown = Some(character).filter(|_| rtl).map(crate::bidi::mirrored).filter(has).unwrap_or(character);
        let side = if rules.stance != Stance::Level { 0 } else if !rtl { TO_RIGHT } else if shown == character { TO_LEFT | MIRRORED } else { TO_LEFT };
        match old.get(cluster) {
            Some(Form::Joined(form)) if has(form) => (shown, common) = (*form, true),
            // Without a picture for lam and alef, each has its own form.
            Some(Form::Joined(form @ '\u{fef5}'..='\u{fefc}')) => {
                shown = Some(if *form as u32 % 2 == 1 { '\u{fedf}' } else { '\u{fee0}' }).filter(has).unwrap_or(character);
                common = false;
            }
            // The letter before it has the picture of both.
            Some(Form::Merged) if common => continue,
            Some(Form::Merged) => {
                let last = match character { '\u{622}' => '\u{fe82}', '\u{623}' => '\u{fe84}', '\u{625}' => '\u{fe88}', _ => '\u{fe8e}' };
                shown = Some(last).filter(has).unwrap_or(character);
            }
            _ => {}
        }
        let form = places.get(cluster).and_then(|place| FORMS.iter().find(|form| form.1 == *place)).map_or(0, |form| form.2);
        let hidden = if !unseen { Hidden::No } else if character == '\u{200c}' { Hidden::Barrier } else { Hidden::Clear };
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster, slot.features) = (font.glyph_index(shown), cluster, features | form | side | bits.get(cluster).copied().unwrap_or(0));
        (slot.hidden, slot.mark) = (hidden, crate::bidi::mark(character));
        run.push(slot);
    }
    let tables = font.layout();
    if let Some(own) = syllables { text_indic::arrange(own.script, own.newer, &mut run, text, features & LIGATURES, &Asked { font, plan, own }); }
    let glyph = |character| font.glyph_index(character);
    let clusters = text_clusters::covers(script);
    let halants = if clusters { text_clusters::arrange(&mut run, text, &glyph); text_clusters::halants(text, &glyph) } else { Vec::new() };
    if rules.myanmar { text_myanmar::arrange(&mut run, text, &glyph); }
    let korean = script == Some(hangul::SCRIPT);
    if korean { hangul::arrange(&mut run, text, hangul::forms().any(|stage| plan.uses(stage)), &glyph, &|glyph| font.advance_units(glyph)); }
    let mut next = 0;
    tables.substitute(plan, &mut run, rtl, |stage, run| {
        if let Some(own) = syllables.filter(|own| own.last == stage) { text_indic::finish(own.script, run); }
        if clusters { text_clusters::between(stage, run, &halants); }
        if rules.myanmar { text_myanmar::between(stage, run); }
        if korean { hangul::between(stage, run); }
        if rules.stance != Stance::Level && stage + 1 == rules.stages { for slot in run.iter_mut() { slot.features |= STANDING; } }
        next = stage + 1;
    });
    // The order does not need rules.
    if clusters { for stage in next..=text_clusters::ORDERED { text_clusters::between(stage, &mut run, &halants); } }
    fit(&tables, &rules.widths, &mut run, text, upright, font.units() as f32);
    for slot in run.iter_mut().filter(|slot| slot.hidden == Hidden::No) { slot.advance = font.advance_units(slot.glyph); }
    if !plan.kerning && rules.kerning {
        let mut left: Option<usize> = None;
        for at in 0..run.len() {
            if run[at].mark || run[at].hidden != Hidden::No { continue; }
            if let Some(before) = left.filter(|&before| run[before].features & run[at].features & KERNED != 0) {
                // The table has the glyph on the left first. The space is the
                // one in front of the later glyph.
                if rtl { run[at].advance += font.kerning_units(run[at].glyph, run[before].glyph); }
                else { run[before].advance += font.kerning_units(run[before].glyph, run[at].glyph); }
            }
            left = Some(at);
        }
    }
    tables.position(plan, &mut run, rtl);
    if rules.stance == Stance::Level { surround(font, &mut run, text, rtl); }

    let units = font.units() as f32;
    let mut word = Word { glyphs: Vec::with_capacity(run.len()), edges: Vec::with_capacity(text.len()), free: Vec::with_capacity(text.len()) };
    let mut start = 0.0;
    // From right to left, the word ends at zero.
    let all: f32 = if rtl { run.iter().filter(|slot| slot.hidden == Hidden::No).map(|slot| slot.advance / units).sum() } else { 0.0 };
    for cluster in run.chunk_by(|a, b| a.cluster == b.cluster) {
        let first = word.edges.len();
        let end = cluster.last().and_then(|last| run.get(run.partition_point(|slot| slot.cluster <= last.cluster))).map_or(text.len(), |next| next.cluster);
        let count = end.saturating_sub(first);
        let mut pen = start;
        let mut own = 0.0;
        for slot in cluster.iter().filter(|slot| slot.hidden == Hidden::No) {
            let left = if rtl { all - pen - slot.advance / units } else { pen };
            word.glyphs.push(Placed { glyph: slot.glyph, x: left + slot.x / units, y: slot.y / units, down: slot.down / units, first, count });
            pen += slot.advance / units;
            if slot.advance != 0.0 { own += (font.advance_units(slot.glyph) + slot.alone) / units; }
        }
        // Damaged fonts cannot move the text back or very far.
        let width = (pen - start).clamp(0.0, 16.0 * count as f32);
        let letters = |text: &[char]| text.iter().filter(|&&character| !crate::bidi::mark(character) && !text_indic::sign(character) && !text_clusters::sign(character) && !crate::text::unseen(character)).count();
        let one = korean && hangul::whole(&text[first..end]);
        let all = if one { 1.0 } else { letters(&text[first..end]).max(1) as f32 };
        for at in first..end {
            let part = if one { 1.0 } else { letters(&text[first..=at]).max(1) as f32 / all };
            word.edges.push(start + width * part);
            word.free.push(start + if part < 1.0 { width * part } else { own });
        }
        start += width;
    }
    word.edges.resize(text.len(), start);
    word.free.resize(text.len(), start);
    word
}

/// Whether a character is drawn around the one before it.
/// https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-7/#G19663
pub(crate) fn rings(character: char) -> bool { matches!(character, '\u{20dd}'..='\u{20e0}' | '\u{20e2}'..='\u{20e4}') }

/// Put circles, squares and keys around their character where the font has no
/// place for them. The character gets the room that they need.
fn surround(font: &Font, run: &mut [Slot], text: &[char], rtl: bool) {
    let units = font.units() as f32;
    for at in 1..run.len() {
        let ring = &run[at];
        if !rings(text[ring.cluster]) || ring.hidden != Hidden::No || ring.advance != 0.0 || (ring.x, ring.y) != (0.0, 0.0) { continue; }
        let Some(base) = (0..at).rev().find(|&before| run[before].hidden == Hidden::No && !run[before].mark) else { continue };
        let Some([left, _, right, _]) = font.bounds(ring.glyph).map(|edges| edges.map(|edge| edge as f32 * units)) else { continue };
        let room = ((right - left - run[base].advance) / 2.0).clamp(0.0, 2.0 * units);
        run[base].advance += 2.0 * room;
        run[base].alone += 2.0 * room;
        run[base].x += room;
        // The pen of a mark is at the end of its character.
        let back = if rtl { 1.0 } else { -1.0 };
        for mark in &mut run[base + 1..at] { mark.x += back * room; }
        run[at].x = back * run[base].advance / 2.0 - (left + right) / 2.0;
    }
}

/// Choose the signs that get half of their width and the glyphs with kerning.
fn fit(tables: &Tables<'_>, widths: &Fitted, run: &mut [Slot], text: &[char], upright: bool, units: f32) {
    let mut halved = false;
    if let Some(half) = &widths.half {
        // The font moves a sign from its middle to the start.
        let centered = |at: usize| run.iter().find(|slot| slot.cluster == at).is_some_and(|slot| {
            let mut one = vec![Slot::default()];
            (one[0].glyph, one[0].features) = (slot.glyph, ALWAYS);
            tables.position(half, &mut one, false);
            8.0 * if upright { one[0].y } else { one[0].x }.abs() > units
        });
        let signs = spacing::halved(text, centered);
        for slot in run.iter_mut().filter(|slot| signs[slot.cluster] && half.moves(slot)) {
            slot.features |= NEXT;
            halved = true;
        }
    }
    if halved { return; }
    for slot in run { if !widths.even.as_ref().is_some_and(|even| even.moves(slot)) { slot.features |= KERNED; } }
}

/// Whether two scripts can be in one run, and the script of that run.
pub(crate) fn together(one: Option<Tag>, other: Option<Tag>) -> Option<Option<Tag>> {
    match (one, other) {
        (Some(one), Some(other)) if one == other || [one, other] == [*b"hira", *b"kana"] || [one, other] == [*b"kana", *b"hira"] => Some(Some(one)),
        (Some(SIGNS), Some(own)) | (Some(own), Some(SIGNS)) => EVEN.contains(&own).then_some(Some(own)),
        (Some(_), Some(_)) => None,
        _ => Some(one.or(other)),
    }
}

/// The script of a character, also of the signs between Chinese, Japanese and
/// Korean letters.
pub(crate) fn script_or_signs(character: char) -> Option<Tag> { script(character).or_else(|| spacing::eastern(character).then_some(SIGNS)) }

/// The script of a character by its code in ISO 15924. Characters that many
/// scripts have in common are in none.
pub(crate) fn script(character: char) -> Option<Tag> {
    static SCRIPTS: OnceLock<Vec<(u32, u32, Tag)>> = OnceLock::new();
    if character.is_ascii() { return character.is_ascii_alphabetic().then_some(*b"latn"); }
    let scripts = SCRIPTS.get_or_init(|| {
        let mut all: Vec<_> = crate::javascript::regexp::scripts()
            .filter_map(|(name, ranges)| Some((<Tag>::try_from(name.to_ascii_lowercase().as_bytes()).ok()?, ranges)))
            .filter(|(tag, _)| ![b"zyyy", b"zinh", b"zzzz", b"qaai", b"qaac", b"hrkt", b"miao"].contains(&tag))
            .flat_map(|(tag, ranges)| ranges.iter().map(move |&(first, last)| (first, last, tag))).collect();
        all.sort_unstable();
        all
    });
    let code = character as u32;
    let at = scripts.partition_point(|range| range.1 < code);
    scripts.get(at).filter(|range| range.0 <= code).map(|range| range.2)
}

/// The names of a script in fonts, the preferred one first.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/scripttags
fn tags(script: Option<Tag>) -> Vec<Tag> {
    let Some(script) = script else { return Vec::new() };
    if script == SIGNS { return vec![*b"kana", *b"hani", *b"hang", *b"bopo"]; }
    let newer: Option<Tag> = Some(match &script {
        b"beng" => *b"bng2", b"deva" => *b"dev2", b"gujr" => *b"gjr2", b"guru" => *b"gur2", b"knda" => *b"knd2",
        b"mlym" => *b"mlm2", b"orya" => *b"ory2", b"taml" => *b"tml2", b"telu" => *b"tel2", b"mymr" => *b"mym2",
        _ => [0; 4],
    }).filter(|tag| tag[0] != 0);
    let own = match &script { b"hira" => *b"kana", b"laoo" => *b"lao ", b"yiii" => *b"yi  ", b"nkoo" => *b"nko ", b"vaii" => *b"vai ", _ => script };
    newer.into_iter().chain([own]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_have_their_names_in_fonts() {
        let own = |character| script(character).map(|tag| String::from_utf8(tag.to_vec()).unwrap());
        for (character, tag) in [('a', "latn"), ('\u{e9}', "latn"), ('\u{3b1}', "grek"), ('\u{416}', "cyrl"), ('\u{5d0}', "hebr"), ('\u{628}', "arab"),
            ('\u{915}', "deva"), ('\u{e01}', "thai"), ('\u{4e00}', "hani"), ('\u{3042}', "hira"), ('\u{30a2}', "kana"), ('\u{ac00}', "hang"), ('\u{10330}', "goth"), ('\u{16f00}', "plrd")] {
            assert_eq!(own(character).as_deref(), Some(tag), "{character:?}");
        }
        for common in ['1', ' ', '-', '\u{301}', '\u{200d}', '\u{3001}', '\u{1f600}', '\u{378}'] { assert_eq!(own(common), None, "{common:?}"); }
        assert_eq!(tags(script('\u{915}')), [*b"dev2", *b"deva"]);
        assert_eq!((tags(script('\u{3042}')), tags(script('\u{e81}')), tags(None)), (vec![*b"kana"], vec![*b"lao "], vec![]));
    }
}
