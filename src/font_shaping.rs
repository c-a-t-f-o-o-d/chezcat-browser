//! Glyphs and places of words by the rules of their font: ligatures, other
//! forms by context, kerning, and marks on their letters.
//! https://learn.microsoft.com/en-us/typography/script-development/standard
use crate::font::layout::{Hidden, Plan, Slot, Tag};
use crate::font::Font;
use crate::text_indic::{self, Forms};
use crate::text_joining::{join, places, script_joins, Form, Place};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const ALWAYS: u32 = 1;
pub(crate) const LIGATURES: u32 = 2;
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
}

/// The rules for a script, if the font has some, and the words in it, apart by
/// ligatures and direction.
#[derive(Debug)]
struct Rules { script: Option<Tag>, plan: Option<Plan>, syllables: Option<Syllables>, words: [HashMap<Box<[char]>, Arc<Word>>; 4] }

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

/// How a word is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Manner { pub(crate) ligatures: bool, pub(crate) rtl: bool }

#[derive(Debug, Default)]
struct State { rules: Vec<Rules>, count: usize }

/// The rules and the words of one face.
#[derive(Debug, Default)]
pub(crate) struct Shaper {
    state: Mutex<State>,
    /// The ASCII characters that the face has, and those with rules.
    ascii: OnceLock<[u128; 2]>,
}

impl Shaper {
    /// Which ASCII characters the face has, and which of them have rules.
    pub(crate) fn ascii(&self, font: &Font, supports: impl Fn(char) -> bool) -> [u128; 2] {
        *self.ascii.get_or_init(|| (0..128u8).map(char::from).filter(|&character| supports(character)).fold([0; 2], |[has, rules], character| {
            let bit = 1 << character as u32;
            [has | bit, if self.active(font, script(character)) { rules | bit } else { rules }]
        }))
    }

    /// The place of the rules for a script in the list.
    fn rules(state: &mut State, font: &Font, script: Option<Tag>) -> usize {
        if let Some(at) = state.rules.iter().position(|rules| rules.script == script) { return at; }
        let every = |tags: &[&Tag]| tags.iter().map(|tag| (**tag, ALWAYS)).collect::<Vec<_>>();
        let late = [(*b"liga", LIGATURES), (*b"clig", LIGATURES)];
        let joining = script.is_some_and(|script| script_joins(&script));
        let mut stages = vec![every(&[b"rvrn"])];
        if joining {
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
        let mut plan = font.layout().plan(&names, &[], &stages, &every(&[b"kern", b"dist", b"mark", b"mkmk", b"abvm", b"blwm", b"curs"]), font.place());
        plan.wide_marks = syllables.is_some();
        state.rules.push(Rules { script, plan: (joining || syllables.is_some() || !plan.is_empty()).then_some(plan), syllables, words: Default::default() });
        state.rules.len() - 1
    }

    /// Whether the font has rules for text of this script.
    pub(crate) fn active(&self, font: &Font, script: Option<Tag>) -> bool { 
        (font.has_layout() || script.is_some_and(|script| script_joins(&script))) && self.state.lock().is_ok_and(|mut state| {
            let at = Self::rules(&mut state, font, script);
            state.rules[at].plan.is_some()
        })
    }

    /// Whether the font has the rules that the syllables of a script need.
    pub(crate) fn writes(&self, font: &Font, script: Option<Tag>) -> bool {
        text_indic::Script::new(script).is_none() || self.state.lock().is_ok_and(|mut state| {
            let at = Self::rules(&mut state, font, script);
            state.rules[at].syllables.is_some()
        })
    }

    /// The glyphs of a word that the font has pictures for.
    pub(crate) fn word(&self, font: &Font, script: Option<Tag>, text: &[char], manner: Manner) -> Option<Arc<Word>> {
        if !self.active(font, script) { return None; }
        let kind = usize::from(manner.ligatures) + 2 * usize::from(manner.rtl);
        let mut state = self.state.lock().ok()?;
        let at = Self::rules(&mut state, font, script);
        let own = &state.rules[at];
        if let Some(word) = own.words[kind].get(text) { return Some(word.clone()); }
        let word = Arc::new(shape(font, own.plan.as_ref()?, own.syllables.as_ref(), script, text, manner));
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

fn shape(font: &Font, plan: &Plan, syllables: Option<&Syllables>, script: Option<Tag>, text: &[char], manner: Manner) -> Word {
    let features = if manner.ligatures { ALWAYS | LIGATURES } else { ALWAYS };
    let rtl = manner.rtl;
    let joining = script.filter(script_joins);
    let places = joining.map(|_| places(text)).unwrap_or_default();
    // Older fonts have the joined forms of Arabic as characters.
    let old = joining.filter(|script| script == b"arab" && !(2..6).any(|stage| plan.uses(stage))).map(|_| join(text)).unwrap_or_default();
    let mut run: Vec<Slot> = Vec::with_capacity(text.len());
    let mut before = None;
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
        match old.get(cluster) {
            Some(Form::Joined(form)) if has(form) => shown = *form,
            // The letter before it has the picture of both.
            Some(Form::Merged) if run.last().is_some_and(|slot| slot.glyph != 0) => continue,
            _ => {}
        }
        let form = places.get(cluster).and_then(|place| FORMS.iter().find(|form| form.1 == *place)).map_or(0, |form| form.2);
        let hidden = if !unseen { Hidden::No } else if character == '\u{200c}' { Hidden::Barrier } else { Hidden::Clear };
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster, slot.features) = (font.glyph_index(shown), cluster, features | form);
        (slot.hidden, slot.mark) = (hidden, crate::bidi::mark(character));
        run.push(slot);
    }
    let tables = font.layout();
    if let Some(own) = syllables { text_indic::arrange(own.script, own.newer, &mut run, text, features & LIGATURES, &Asked { font, plan, own }); }
    tables.substitute(plan, &mut run, rtl, |stage, run| {
        if let Some(own) = syllables.filter(|own| own.last == stage) { text_indic::finish(own.script, run); }
    });
    for slot in run.iter_mut().filter(|slot| slot.hidden == Hidden::No) { slot.advance = font.advance_units(slot.glyph); }
    if !plan.kerning {
        let mut left: Option<usize> = None;
        for at in 0..run.len() {
            if run[at].mark || run[at].hidden != Hidden::No { continue; }
            if let Some(before) = left {
                // The table has the glyph on the left first. The space is the
                // one in front of the later glyph.
                if rtl { run[at].advance += font.kerning_units(run[at].glyph, run[before].glyph); }
                else { run[before].advance += font.kerning_units(run[before].glyph, run[at].glyph); }
            }
            left = Some(at);
        }
    }
    tables.position(plan, &mut run, rtl);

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
            word.glyphs.push(Placed { glyph: slot.glyph, x: left + slot.x / units, y: slot.y / units, first, count });
            pen += slot.advance / units;
            if slot.advance != 0.0 { own += font.advance_units(slot.glyph) / units; }
        }
        // Damaged fonts cannot move the text back or very far.
        let width = (pen - start).clamp(0.0, 16.0 * count as f32);
        let letters = |text: &[char]| text.iter().filter(|&&character| !crate::bidi::mark(character) && !text_indic::sign(character) && !crate::text::unseen(character)).count();
        let all = letters(&text[first..end]).max(1) as f32;
        for at in first..end {
            let part = letters(&text[first..=at]).max(1) as f32 / all;
            word.edges.push(start + width * part);
            word.free.push(start + if part < 1.0 { width * part } else { own });
        }
        start += width;
    }
    word.edges.resize(text.len(), start);
    word.free.resize(text.len(), start);
    word
}

/// The script of a character by its code in ISO 15924. Characters that many
/// scripts have in common are in none.
pub(crate) fn script(character: char) -> Option<Tag> {
    static SCRIPTS: OnceLock<Vec<(u32, u32, Tag)>> = OnceLock::new();
    if character.is_ascii() { return character.is_ascii_alphabetic().then_some(*b"latn"); }
    let scripts = SCRIPTS.get_or_init(|| {
        let mut all: Vec<_> = crate::javascript::regexp::scripts()
            .filter_map(|(name, ranges)| Some((<Tag>::try_from(name.to_ascii_lowercase().as_bytes()).ok()?, ranges)))
            .filter(|(tag, _)| ![b"zyyy", b"zinh", b"zzzz", b"qaai", b"qaac", b"hrkt"].contains(&tag))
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
            ('\u{915}', "deva"), ('\u{e01}', "thai"), ('\u{4e00}', "hani"), ('\u{3042}', "hira"), ('\u{30a2}', "kana"), ('\u{ac00}', "hang"), ('\u{10330}', "goth")] {
            assert_eq!(own(character).as_deref(), Some(tag), "{character:?}");
        }
        for common in ['1', ' ', '-', '\u{301}', '\u{200d}', '\u{3001}', '\u{1f600}', '\u{378}'] { assert_eq!(own(common), None, "{common:?}"); }
        assert_eq!(tags(script('\u{915}')), [*b"dev2", *b"deva"]);
        assert_eq!((tags(script('\u{3042}')), tags(script('\u{e81}')), tags(None)), (vec![*b"kana"], vec![*b"lao "], vec![]));
    }
}
