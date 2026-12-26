//! The order of the glyphs in the syllables of nine scripts of India, whose
//! signs are written before, above, below and after the consonants that they
//! follow in the text.
//! https://learn.microsoft.com/en-us/typography/script-development/devanagari
use crate::font::layout::{Feature, Hidden, Plan, Slot, Tables, Tag};
use crate::text_unicode_data::{INDIC_KINDS, INDIC_KIND_NAMES, INDIC_SIDES, INDIC_SIDE_NAMES, SPLIT_VOWELS};

/// The bits of the features for a part of a syllable. Fonts replace the first
/// two groups everywhere.
pub(crate) const LOCAL: u32 = 1;
const BASIC: u32 = 4;
const REPH: u32 = 8;
const PRE: u32 = 16;
const BELOW: u32 = 32;
const HALF: u32 = 64;
const POST: u32 = 128;
const START: u32 = 256;
const SHOWN: u32 = 512;

/// The place of a glyph in its syllable, in the order in which fonts expect
/// them. Reph and the signs in front get their last place after the font has
/// formed the consonants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place {
    #[default]
    None,
    Reph,
    Front,
    Before,
    Main,
    AfterMain,
    BeforeBelow,
    Below,
    AfterBelow,
    BeforePost,
    Post,
    AfterPost,
    Modifier,
    Accent,
}

/// Where a glyph belongs. Rules of a font see only glyphs with one number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Part { pub(crate) syllable: u32, pub(crate) place: Place, pub(crate) halant: bool, pub(crate) role: crate::text_clusters::Role }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Other,
    Consonant,
    Vowel,
    /// A character that can carry signs, such as a digit or a dotted circle.
    Carrier,
    /// The character for a reph in front of its consonant.
    Reph,
    Nukta,
    Halant,
    Joiner,
    NonJoiner,
    Sign,
    Modifier,
    Accent,
}

pub(crate) fn named(code: u32, ranges: &[(u32, u32, u8)], names: &[&'static str]) -> Option<&'static str> {
    let range = ranges[..ranges.partition_point(|range| range.0 <= code)].last().filter(|range| code <= range.1)?;
    names.get(usize::from(range.2)).copied()
}

fn kind(character: char) -> Kind {
    let code = character as u32;
    // Letters with the sound of a mark stand alone.
    if matches!(code, 0x9fc | 0xc80 | 0xd04) { return Kind::Carrier; }
    match named(code, INDIC_KINDS, INDIC_KIND_NAMES).unwrap_or("") {
        "Consonant" | "Consonant_Dead" | "Consonant_With_Stacker" => Kind::Consonant,
        "Vowel_Independent" => Kind::Vowel,
        "Consonant_Placeholder" | "Number" | "Avagraha" | "Modifying_Letter" => Kind::Carrier,
        "Consonant_Preceding_Repha" => Kind::Reph,
        "Nukta" => Kind::Nukta,
        "Virama" => Kind::Halant,
        "Joiner" => Kind::Joiner,
        "Non_Joiner" => Kind::NonJoiner,
        "Vowel_Dependent" | "Consonant_Medial" | "Pure_Killer" => Kind::Sign,
        "Bindu" | "Visarga" | "Syllable_Modifier" | "Gemination_Mark" => Kind::Modifier,
        "Cantillation_Mark" => Kind::Accent,
        _ => Kind::Other,
    }
}

/// Whether a character belongs to the letter before it.
pub(crate) fn sign(character: char) -> bool {
    character as u32 >= 0x900 && matches!(kind(character), Kind::Nukta | Kind::Halant | Kind::Sign | Kind::Modifier | Kind::Accent)
}

/// Whether a letter after this character is in the same syllable.
pub(crate) fn links(character: char) -> bool { character as u32 >= 0x900 && kind(character) == Kind::Halant }

/// One of the nine scripts, by the first code point of its block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Script(u32);

const DEVANAGARI: Script = Script(0x900);
const BENGALI: Script = Script(0x980);
const GURMUKHI: Script = Script(0xa00);
const GUJARATI: Script = Script(0xa80);
const ODIA: Script = Script(0xb00);
const TAMIL: Script = Script(0xb80);
const TELUGU: Script = Script(0xc00);
const KANNADA: Script = Script(0xc80);
const MALAYALAM: Script = Script(0xd00);

impl Script {
    pub(crate) fn new(script: Option<Tag>) -> Option<Self> {
        Some(match &script? {
            b"deva" => DEVANAGARI, b"beng" => BENGALI, b"guru" => GURMUKHI, b"gujr" => GUJARATI, b"orya" => ODIA,
            b"taml" => TAMIL, b"telu" => TELUGU, b"knda" => KANNADA, b"mlym" => MALAYALAM,
            _ => return None,
        })
    }

    /// The model of fonts with the older name of the script. Odia has none.
    pub(crate) fn has_older(self) -> bool { self != ODIA }

    pub(crate) fn halant(self) -> char { char::from_u32(self.0 + 0x4d).unwrap_or_default() }
    fn is_ra(self, character: char) -> bool { character as u32 == self.0 + 0x30 || self == BENGALI && character == '\u{9f0}' }

    /// The features in their stages, and the first stage after the last change
    /// of the order.
    pub(crate) fn stages(self, ligatures: u32) -> (Vec<Vec<Feature>>, usize) {
        let basic: &[&Tag] = match self {
            DEVANAGARI | GUJARATI => &[b"nukt", b"akhn", b"rphf", b"rkrf", b"blwf", b"half", b"vatu", b"cjct"],
            BENGALI | GURMUKHI => &[b"nukt", b"akhn", b"rphf", b"blwf", b"half", b"pstf", b"vatu", b"cjct"],
            ODIA => &[b"nukt", b"akhn", b"rphf", b"blwf", b"pstf", b"cjct"],
            TAMIL => &[b"nukt", b"akhn", b"rphf", b"pref", b"half"],
            _ => &[b"nukt", b"akhn", b"rphf", b"pref", b"blwf", b"half", b"pstf", b"cjct"],
        };
        let mut stages = vec![vec![(*b"rvrn", LOCAL)], vec![(*b"locl", LOCAL), (*b"ccmp", LOCAL)]];
        stages.extend(basic.iter().map(|tag| vec![(**tag, match *tag { b"rphf" => REPH, b"pref" => PRE, b"blwf" => BELOW, b"half" => HALF, b"pstf" => POST, _ => BASIC })]));
        let last = stages.len();
        let mut shown = [b"pres", b"abvs", b"blws", b"psts", b"haln", b"calt", b"rlig", b"rclt"].map(|tag| (*tag, SHOWN)).to_vec();
        if self == BENGALI { shown.push((*b"init", START)); }
        shown.extend([(*b"liga", ligatures), (*b"clig", ligatures)]);
        stages.push(shown);
        (stages, last)
    }

    /// The place of reph among the parts after the main consonant.
    fn reph(self) -> Place {
        match self {
            DEVANAGARI | GUJARATI => Place::BeforePost,
            BENGALI => Place::AfterBelow,
            GURMUKHI => Place::BeforeBelow,
            ODIA | MALAYALAM => Place::AfterMain,
            _ => Place::AfterPost,
        }
    }

    /// Whether signs in front stand right before the main consonant, also
    /// after half forms.
    fn near(self) -> bool { matches!(self, TAMIL | MALAYALAM) }

    fn place(self, sign: char) -> Place {
        let code = sign as u32;
        let side = named(code, INDIC_SIDES, INDIC_SIDE_NAMES).unwrap_or("Right");
        if side == "Left" { return Place::Front; }
        match self {
            DEVANAGARI => Place::AfterBelow,
            MALAYALAM => Place::AfterPost,
            TELUGU | KANNADA => if matches!(code, 0xc43 | 0xc44 | 0xc62 | 0xc63 | 0xcc3 | 0xcc4 | 0xcd5 | 0xcd6) { Place::AfterBelow } else { Place::BeforeBelow },
            _ => match side {
                "Top" if self == ODIA => Place::AfterMain,
                "Top" => Place::AfterBelow,
                "Bottom" if matches!(self, BENGALI | ODIA) => Place::AfterBelow,
                _ => Place::AfterPost,
            },
        }
    }
}

/// The forms of a consonant that a font can make together with a halant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Forms(u32);

impl Forms {
    /// Whether the rules of a font make one glyph of a consonant and a halant.
    /// Newer fonts have the halant in front for the forms after the main one.
    pub(crate) fn of(tables: &Tables, plan: &Plan, newer: bool, consonant: u16, halant: u16) -> Self {
        if consonant == 0 || halant == 0 { return Self::default(); }
        Self([(REPH, false), (HALF, false), (PRE, newer), (BELOW, newer), (POST, newer)].into_iter().filter(|&(bit, before)| {
            let mut run = vec![Slot::default(); 2];
            for (slot, glyph) in run.iter_mut().zip(if before { [halant, consonant] } else { [consonant, halant] }) {
                (slot.glyph, slot.features) = (glyph, LOCAL | bit);
            }
            tables.substitute(plan, &mut run, false, |_, _| {});
            run.len() == 1
        }).fold(0, |forms, (bit, _)| forms | bit))
    }
    fn has(self, bit: u32) -> bool { self.0 & bit != 0 }
}

/// The font as the first order needs it.
pub(crate) trait Font {
    fn glyph(&self, character: char) -> u16;
    fn forms(&self, consonant: char) -> Forms;
}

#[derive(Clone, Debug)]
struct Letter { slot: Slot, character: char, kind: Kind }

/// Put the glyphs of a run in the order in which the font takes them. Each has
/// its character in `text`, by the number of its cluster.
pub(crate) fn arrange(script: Script, newer: bool, run: &mut Vec<Slot>, text: &[char], ligatures: u32, font: &dyn Font) {
    let mut letters: Vec<Letter> = Vec::with_capacity(run.len() + 8);
    for slot in run.drain(..) { push(&mut letters, text[slot.cluster], slot, font); }
    let mut out: Vec<Letter> = Vec::with_capacity(letters.len() + 4);
    let invalid = crate::text_clusters::invalid(text);
    let cut = |at: usize| at > 0 && letters.get(at).is_some_and(|letter| letters[at - 1].slot.cluster != letter.slot.cluster && invalid.contains(&letter.slot.cluster));
    let (mut start, mut syllable) = (0, 0);
    while start < letters.len() {
        syllable += 1;
        let kinds: Vec<Kind> = letters[start..].iter().enumerate().take(MAX_SYLLABLE).take_while(|&(at, _)| at == 0 || !cut(start + at)).map(|(_, letter)| letter.kind).collect();
        let carrier = font.glyph('\u{25cc}');
        let lost = matches!(kinds[0], Kind::Nukta | Kind::Halant | Kind::Sign | Kind::Modifier | Kind::Accent);
        let circle = |letter: &Letter| {
            let mut slot = letter.slot.clone();
            (slot.glyph, slot.hidden) = (carrier, Hidden::No);
            Letter { slot, character: '\u{25cc}', kind: Kind::Carrier }
        };
        // A letter that must not follow the syllable before it has a circle
        // of its own in front.
        if carrier != 0 && !lost && cut(start) {
            let mut own = circle(&letters[start]);
            own.slot.part.syllable = syllable;
            own.slot.features = own.slot.features & (ligatures | !crate::font_shaping::LIGATURES) | LOCAL | BASIC | SHOWN;
            out.push(own);
            syllable += 1;
        }
        let first = out.len();
        if kinds[0] == Kind::Other {
            let count = letters[start..].iter().take_while(|letter| letter.kind == Kind::Other).count();
            out.extend_from_slice(&letters[start..start + count]);
            start += count;
        } else {
            if carrier != 0 && lost { out.push(circle(&letters[start])); }
            let end = start + end(&kinds, script.is_ra(letters[start].character));
            out.extend_from_slice(&letters[start..end]);
            let begins = start == 0 || letters[start - 1].kind == Kind::Other && !letters[start - 1].character.is_alphanumeric();
            order(script, newer, &mut out[first..], begins, font);
            start = end;
        }
        // The parts of a syllable change their places, so that all of its
        // glyphs stand for all of its characters.
        let cluster = out[first..].iter().map(|letter| letter.slot.cluster).min().unwrap_or(0);
        for letter in &mut out[first..] {
            letter.slot.cluster = cluster;
            letter.slot.part.syllable = syllable;
            letter.slot.features |= LOCAL | BASIC | SHOWN;
            letter.slot.features &= ligatures | !crate::font_shaping::LIGATURES;
        }
    }
    run.extend(out.into_iter().map(|letter| letter.slot));
}

/// Longer sequences are cut, so that damaged text stays fast.
const MAX_SYLLABLE: usize = 64;

/// Add a character, and the signs of a vowel with several ones apart.
fn push(letters: &mut Vec<Letter>, character: char, mut slot: Slot, font: &dyn Font) {
    if let Ok(at) = SPLIT_VOWELS.binary_search_by_key(&(character as u32), |split| split.0) {
        let parts = [SPLIT_VOWELS[at].1, SPLIT_VOWELS[at].2].map(|code| char::from_u32(code).unwrap_or_default());
        if parts.iter().all(|&part| font.glyph(part) != 0) {
            for part in parts {
                let mut own = slot.clone();
                own.glyph = font.glyph(part);
                push(letters, part, own, font);
            }
            return;
        }
    }
    let kind = kind(character);
    // Rules see the joiners. They only choose the forms.
    if matches!(kind, Kind::Joiner | Kind::NonJoiner) { slot.hidden = Hidden::Barrier; }
    letters.push(Letter { slot, character, kind });
}

/// How many characters from the start are one syllable.
fn end(kinds: &[Kind], ra: bool) -> usize {
    let is = |at: usize, wanted: &[Kind]| kinds.get(at).is_some_and(|kind| wanted.contains(kind));
    let joiner = [Kind::Joiner, Kind::NonJoiner];
    let mut at = usize::from(kinds[0] == Kind::Reph && kinds.len() > 1);
    let vowel = kinds[at] == Kind::Vowel;
    if is(at, &[Kind::Consonant, Kind::Vowel, Kind::Carrier]) {
        at += 1;
        loop {
            while is(at, &[Kind::Nukta]) { at += 1; }
            if vowel && is(at, &[Kind::Joiner]) && is(at + 1, &[Kind::Consonant]) { at += 2; continue; }
            let mut next = at + usize::from(is(at, &joiner) && is(at + 1, &[Kind::Halant]));
            if !is(next, &[Kind::Halant]) { break; }
            next += 1;
            while is(next, &[Kind::Nukta]) { next += 1; }
            if is(next, &joiner) { next += 1; }
            at = next;
            if !is(next, &[Kind::Consonant]) && !(ra && next == 2 && is(next, &[Kind::Vowel, Kind::Carrier])) { break; }
            at += 1;
        }
    }
    let signs = [Kind::Nukta, Kind::Halant, Kind::Sign, Kind::Modifier, Kind::Accent];
    loop {
        if is(at, &signs) { at += 1; }
        else if is(at, &joiner) { at += 1; }
        else { return at.max(1); }
    }
}

/// The first order of one syllable, with the features for its parts.
fn order(script: Script, newer: bool, letters: &mut [Letter], begins: bool, font: &dyn Font) {
    for at in 1..letters.len() {
        if letters[at].kind == Kind::Nukta && matches!(letters[at - 1].kind, Kind::Halant | Kind::Accent) { letters.swap(at - 1, at); }
    }
    let kinds: Vec<Kind> = letters.iter().map(|letter| letter.kind).collect();
    let kind = |at: usize| kinds.get(at).copied().unwrap_or(Kind::Other);
    let full = |at: usize| matches!(kind(at), Kind::Consonant | Kind::Vowel | Kind::Carrier);
    // In Telugu only a joiner asks for the form that is not used any longer:
    // https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-12/
    let asked = usize::from(script == TELUGU);
    let reph = if kind(0) == Kind::Reph { 1 }
        else if script.is_ra(letters[0].character) && kind(1) == Kind::Halant && (asked == 0 || kind(2) == Kind::Joiner) && full(2 + asked)
            && font.forms(letters[0].character).has(REPH) { 2 + asked }
        else { 0 };
    let mut places = vec![Place::None; letters.len()];
    let mut pre = None;
    let mut main = None;
    let mut below = false;
    let first = (reph..letters.len()).find(|&at| full(at));
    for at in (reph..letters.len()).rev().filter(|&at| full(at)) {
        let own = if Some(at) != first && kind(at) == Kind::Consonant && kind(at - 1) == Kind::Halant { font.forms(letters[at].character) } else { Forms::default() };
        let pulled = own.has(PRE) && pre.is_none();
        if own.has(BELOW) { below = true; places[at] = Place::Below; }
        else if !below && (own.has(POST) || pulled) { places[at] = Place::Post; }
        else { main = Some(at); break; }
        if pulled { pre = Some(at); }
    }
    let Some(main) = main else { return };
    places[main] = Place::Main;
    for at in 0..letters.len() {
        if places[at] != Place::None { continue; }
        places[at] = match kind(at) {
            _ if at < reph => Place::Reph,
            _ if at < main => Place::Before,
            // It makes the form of the consonant after it.
            Kind::Halant if places.get(at + 1).is_some_and(|next| matches!(next, Place::Below | Place::Post)) => places[at + 1],
            Kind::Sign => script.place(letters[at].character),
            Kind::Modifier if letters[at].character == '\u{b01}' => Place::BeforeBelow,
            Kind::Modifier => Place::Modifier,
            Kind::Accent => Place::Accent,
            _ => places[at - 1],
        };
    }
    for at in 0..letters.len() {
        let halted = |at: usize| (at..at + 3).find(|&next| kind(next) == Kind::Halant).map(|next| kind(next + 1));
        let after = if kind(at) == Kind::Halant { Some(kind(at + 1)) } else if kind(at) == Kind::Consonant { halted(at) } else { None };
        let mut features = match places[at] {
            Place::Reph => REPH,
            // A joiner asks for the half form, and the other one for the halant.
            Place::Before => (if after == Some(Kind::NonJoiner) { 0 } else { HALF }) | if matches!(script, TELUGU | KANNADA) { 0 } else { BELOW },
            Place::Main if after == Some(Kind::Joiner) => HALF,
            Place::Below => BELOW,
            Place::Post => POST,
            Place::Front if begins => START,
            _ => 0,
        };
        if pre.is_some_and(|pre| at == pre || at + 1 == pre) { features |= PRE; }
        let halant = kind(at) == Kind::Halant;
        letters[at].slot.features |= features;
        letters[at].slot.part = Part { place: places[at], halant, ..Part::default() };
    }
    if !newer {
        // Older fonts have the halant after each consonant.
        for at in 1..letters.len() {
            let [one, two] = [&letters[at - 1], &letters[at]];
            if one.kind == Kind::Halant && two.kind == Kind::Consonant && matches!(two.slot.part.place, Place::Below | Place::Post) { letters.swap(at - 1, at); }
        }
    }
    letters.sort_by_key(|letter| letter.slot.part.place);
}

/// The last order, for the glyphs that the font has made of the consonants.
pub(crate) fn finish(script: Script, run: &mut [Slot]) {
    let mut start = 0;
    while start < run.len() {
        let end = start + run[start..].iter().take_while(|slot| slot.part.syllable == run[start].part.syllable).count();
        settle(script, &mut run[start..end]);
        start = end;
    }
}

fn settle(script: Script, run: &mut [Slot]) {
    let Some(mut main) = run.iter().position(|slot| slot.part.place == Place::Main) else { return };
    // The place after the last halant that is still there before the main
    // consonant, and after its joiner.
    let behind = |run: &[Slot], first: usize, main: usize| (first..main).rev().find(|&at| run[at].part.halant).map(|at| {
        at + 1 + run[at + 1..main].iter().take_while(|slot| slot.hidden != Hidden::No).count()
    });
    if let Some(first) = run.iter().position(|slot| slot.part.place == Place::Front) {
        let count = run[first..].iter().take_while(|slot| slot.part.place == Place::Front).count();
        if first + count <= main {
            let to = if script.near() { main } else { behind(run, first + count, main).unwrap_or(first + count) };
            run[first..to].rotate_left(count);
        }
    }
    let reph = run.iter().take_while(|slot| slot.part.place == Place::Reph).count();
    if run[..reph].iter().filter(|slot| slot.hidden == Hidden::No).count() == 1 {
        let class = script.reph();
        let stop = if class == Place::AfterPost { None } else { behind(run, reph, main) };
        let to = stop.unwrap_or_else(|| (main + 1..run.len()).find(|&at| run[at].part.place > class).unwrap_or(run.len()));
        run[..to].rotate_left(reph);
        if to > main { main -= reph; }
    }
    // A consonant goes in front only if the font has a form for it here.
    let mut pulled = (main + 1..run.len()).filter(|&at| run[at].features & PRE != 0);
    if let (Some(at), None) = (pulled.next(), pulled.next()) {
        let to = behind(run, 0, main).unwrap_or(main);
        run[to..=at].rotate_right(1);
    }
}

#[cfg(test)]
#[path = "text_indic_tests.rs"]
mod tests;
