//! Clusters of the scripts that share one general model.
//! https://learn.microsoft.com/en-us/typography/script-development/use
use crate::font::layout::{Feature, Hidden, Slot, Tag};
use crate::text_cluster_data::{CLUSTER_KINDS, CLUSTER_KIND_NAMES, CLUSTER_SIDES, CLUSTER_SIDE_NAMES, INVALID_CLUSTERS};
use crate::text_unicode_data::{INDIC_KINDS, INDIC_KIND_NAMES, INDIC_SIDES, INDIC_SIDE_NAMES, SPLIT_VOWELS};
use Class::*;

/// What a character does in a cluster. The order from `MedialFront` to
/// `FinalSign` is the order of the signs after the consonants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Class {
    Base, Placeholder, Single, Number, Symbol, Repha, Stacker, Subjoined,
    Halant, NumberJoiner, Killer, Selector, ModifierAbove, ModifierBelow,
    MedialFront, MedialAbove, MedialBelow, MedialAfter,
    VowelFront, VowelAbove, VowelBelow, VowelAfter,
    ToneFront, ToneAbove, ToneBelow, ToneAfter,
    FinalAbove, FinalBelow, FinalAfter, FinalSign,
    GraphemeJoiner, Joiner, NonJoiner,
    Hieroglyph, Mirror, Damage, PartJoiner, Open, Close,
}

const MAX_CLUSTER: usize = 31;
/// The bit of the features for a form that only the start of a cluster takes.
const START: u32 = 64;
/// The first stage of rules after the last change of the order.
pub(crate) const ORDERED: usize = 5;

/// Whether a script has this model. The list is the published one.
pub(crate) fn covers(script: Option<Tag>) -> bool {
    script.is_some_and(|script| [
        b"adlm", b"ahom", b"bali", b"batk", b"berf", b"bhks", b"brah", b"bugi", b"buhd", b"cakm", b"cham", b"chrs", b"cpmn", b"diak", b"dogr", b"dupl",
        b"egyp", b"elym", b"gara", b"gong", b"gonm", b"gran", b"gukh", b"hano", b"hmng", b"hmnp", b"java", b"jurc", b"kali", b"kawi", b"khar", b"khoj",
        b"kits", b"krai", b"kthi", b"lana", b"lepc", b"limb", b"mahj", b"maka", b"mand", b"mani", b"marc", b"medf", b"modi", b"mong", b"mtei", b"mult",
        b"nagm", b"nand", b"newa", b"nkoo", b"onao", b"ougr", b"pcun", b"phag", b"phlp", b"plrd", b"rjng", b"rohg", b"saur", b"seal", b"shrd", b"sidd",
        b"sidt", b"sind", b"sinh", b"sogd", b"sogo", b"soyo", b"sund", b"sunu", b"sylo", b"tagb", b"takr", b"tale", b"tavt", b"tayo", b"tfng", b"tglg",
        b"tibt", b"tirh", b"tnsa", b"todr", b"tols", b"toto", b"tutg", b"vith", b"wcho", b"yezi", b"zanb",
    ].contains(&&script))
}

/// The class of a character by its syllabic and positional categories.
fn letter(character: char) -> Letter {
    let code = character as u32;
    let named = crate::text_indic::named;
    let kind = named(code, CLUSTER_KINDS, CLUSTER_KIND_NAMES).or_else(|| named(code, INDIC_KINDS, INDIC_KIND_NAMES)).unwrap_or("");
    let side = named(code, CLUSTER_SIDES, CLUSTER_SIDE_NAMES).or_else(|| named(code, INDIC_SIDES, INDIC_SIDE_NAMES)).filter(|side| *side != "NA");
    // Only the vowels of scripts in visual order have a side without being marks.
    let mark = side.is_some() && !matches!(code, 0xe00..=0xeff | 0x19b0..=0x19c9 | 0xaa80..=0xaadf) || crate::bidi::mark(character);
    // A vowel with several sides that Unicode does not split counts for the
    // first one.
    let sided = |front, above, below, after| match side.unwrap_or("") {
        "Left" | "Top_And_Left" | "Left_And_Right" | "Top_And_Left_And_Right" | "Bottom_And_Left" | "Top_And_Bottom_And_Left" => front,
        "Bottom" | "Bottom_And_Right" | "Overstruck" => below,
        "Right" => after,
        _ => above,
    };
    let class = match kind {
        _ if matches!(code, 0x2015 | 0x2022 | 0x25cc | 0x25fb..=0x25fe) => Placeholder,
        _ if matches!(code, 0xfe00..=0xfe0f) => Selector,
        "Avagraha" | "Bindu" | "Consonant_Final" | "Consonant_Medial" | "Consonant_Subjoined" | "Vowel" | "Vowel_Dependent" if !mark => Base,
        "Number" | "Consonant" | "Consonant_Head_Letter" | "Tone_Letter" | "Vowel_Independent" => Base,
        "Consonant_Placeholder" => Placeholder,
        "Brahmi_Joining_Number" => Number,
        "Number_Joiner" => NumberJoiner,
        "Hieroglyph" => Hieroglyph,
        "Hieroglyph_Joiner" => PartJoiner,
        "Hieroglyph_Mirror" => Mirror,
        "Hieroglyph_Modifier" => Damage,
        "Hieroglyph_Mark_Begin" | "Hieroglyph_Segment_Begin" => Open,
        "Hieroglyph_Mark_End" | "Hieroglyph_Segment_End" => Close,
        "Consonant_Preceding_Repha" | "Consonant_Prefixed" => Repha,
        "Consonant_With_Stacker" => Stacker,
        "Consonant_Subjoined" => Subjoined,
        "Virama" | "Invisible_Stacker" => Halant,
        "Reordering_Killer" => Killer,
        "Nukta" | "Gemination_Mark" | "Consonant_Killer" | "Symbol_Modifier" => sided(ModifierAbove, ModifierAbove, ModifierBelow, ModifierBelow),
        "Consonant_Medial" => sided(MedialFront, MedialAbove, MedialBelow, MedialAfter),
        "Vowel" | "Vowel_Dependent" | "Pure_Killer" => sided(VowelFront, VowelAbove, VowelBelow, VowelAfter),
        "Bindu" | "Tone_Mark" | "Cantillation_Mark" | "Register_Shifter" | "Visarga" => sided(ToneFront, ToneAbove, ToneBelow, ToneAfter),
        "Consonant_Final" | "Consonant_Succeeding_Repha" => sided(FinalAbove, FinalAbove, FinalBelow, FinalAfter),
        "Syllable_Modifier" | "Consonant_Final_Modifier" => FinalSign,
        "Consonant_Dead" | "Modifying_Letter" => Single,
        "Joiner" => Joiner,
        "Non_Joiner" => NonJoiner,
        // Marks that all scripts share have no place in the model.
        _ if mark || crate::text::unseen(character) => GraphemeJoiner,
        _ if crate::text_joining::is_letter(character) => Base,
        _ if matches!(code, 0x1b61..=0x1b6a | 0x1b74..=0x1b7c) => Symbol,
        _ => Single,
    };
    Letter { class, mark }
}

/// Whether a character belongs to the letter before it.
pub(crate) fn sign(character: char) -> bool { character as u32 >= 0x900 && letter(character).mark }

/// Whether a letter after this character is in the same cluster.
pub(crate) fn links(character: char) -> bool { character as u32 >= 0x900 && matches!(letter(character).class, Halant | Repha | Stacker | NumberJoiner) }

/// Whether this character is only there to write the next one below or beside
/// the one before it. Other signs of this kind stay visible without a common
/// picture. In Kannada every consonant can stand below another.
pub(crate) fn stacks(character: char) -> bool {
    let code = character as u32;
    code >= 0x900 && (code == 0xccd || crate::text_indic::named(code, INDIC_KINDS, INDIC_KIND_NAMES) == Some("Invisible_Stacker")
        || matches!(letter(character).class, Repha | Stacker | NumberJoiner | PartJoiner))
}

/// The features in their stages. `forms` are those of joining letters, and
/// `always` and `ligatures` the bits of the glyphs that take part.
pub(crate) fn stages(forms: &[Feature], always: u32, ligatures: u32) -> Vec<Vec<Feature>> {
    let every = |tags: &[&Tag]| tags.iter().map(|tag| (**tag, always)).collect::<Vec<_>>();
    let mut stages = vec![
        every(&[b"rvrn"]), every(&[b"locl", b"ccmp", b"nukt", b"akhn"]), vec![(*b"rphf", START)], every(&[b"pref"]),
        every(&[b"rkrf", b"abvf", b"blwf", b"half", b"pstf", b"vatu", b"cjct"]),
    ];
    stages.extend(forms.iter().map(|form| vec![*form]));
    stages.push(every(&[b"abvs", b"blws", b"calt", b"haln", b"pres", b"psts", b"rclt", b"rlig"]).into_iter().chain([(*b"liga", ligatures), (*b"clig", ligatures)]).collect());
    stages
}

/// The characters of a text that must not go on with the cluster before them:
/// a vowel and a sign that look like another vowel together.
/// https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-12/
pub(crate) fn invalid(text: &[char]) -> Vec<usize> {
    let mut found = Vec::new();
    for at in 1..text.len() {
        let last = text[at] as u32;
        let from = INVALID_CLUSTERS.partition_point(|own| own.0 < last);
        let fits = |&&(_, before, first): &&(u32, u32, u32)| before == text[at - 1] as u32
            && (first == 0 || at > 1 && first == text[at - 2] as u32 && found.last() != Some(&(at - 1)));
        if INVALID_CLUSTERS[from..].iter().take_while(|own| own.0 == last).any(|own| fits(&own)) { found.push(at); }
    }
    found
}

/// Divide a run into its clusters. Each glyph has its character in `text`, by
/// the number of its cluster.
pub(crate) fn arrange(run: &mut Vec<Slot>, text: &[char], glyph: &dyn Fn(char) -> u16) {
    let mut letters = Vec::with_capacity(run.len() + 8);
    for slot in run.drain(..) { push(&mut letters, text[slot.cluster], slot, glyph); }
    let classes: Vec<Letter> = letters.iter().map(|letter| letter.1).collect();
    let owners: Vec<usize> = letters.iter().map(|letter| letter.0.cluster).collect();
    let invalid = invalid(text);
    let cuts: Vec<usize> = (1..owners.len()).filter(|&at| owners[at] != owners[at - 1] && invalid.contains(&owners[at])).collect();
    let mut letters = letters.into_iter().map(|letter| letter.0);
    let (mut start, mut number) = (0, 0);
    while start < classes.len() {
        let end = cuts.iter().copied().find(|&cut| cut > start).unwrap_or(classes.len());
        let (mut length, broken) = cluster(&classes[start..end]);
        // The parts of one sign stand on the same circle.
        while broken && start + length < end && owners[start + length] == owners[start + length - 1] { length += 1; }
        let first = run.len();
        run.extend(letters.by_ref().take(length));
        let circle = if broken || cuts.contains(&start) { glyph('\u{25cc}') } else { 0 };
        if circle != 0 {
            let mut slot = run[first].clone();
            (slot.glyph, slot.hidden, slot.mark, slot.part.role) = (circle, Hidden::No, false, Role::Other);
            run.insert(first, slot);
        }
        number += 1;
        // Glyphs change their places, so that all of them stand for all of
        // the characters.
        let cluster = run[first..].iter().map(|slot| slot.cluster).min().unwrap_or(0);
        for slot in &mut run[first..] { (slot.cluster, slot.part.syllable) = (cluster, number); }
        start += length;
    }
}

/// The two parts of a vowel that has some.
fn parts(vowel: char) -> Option<[char; 2]> {
    let split = SPLIT_VOWELS[SPLIT_VOWELS.binary_search_by_key(&(vowel as u32), |split| split.0).ok()?];
    Some([char::from_u32(split.1)?, char::from_u32(split.2)?])
}

/// Whether the font has a character or all of its last parts.
fn drawn(character: char, glyph: &dyn Fn(char) -> u16) -> bool { parts(character).map_or_else(|| glyph(character) != 0, |parts| parts.iter().all(|&part| drawn(part, glyph))) }

/// Add a character, and the parts of a vowel with several ones apart.
fn push(letters: &mut Vec<(Slot, Letter)>, character: char, mut slot: Slot, glyph: &dyn Fn(char) -> u16) {
    if let Some(parts) = parts(character).filter(|parts| parts.iter().all(|&part| drawn(part, glyph))) {
        for part in parts {
            let mut own = slot.clone();
            (own.glyph, own.mark) = (glyph(part), crate::bidi::mark(part));
            push(letters, part, own, glyph);
        }
        return;
    }
    let mut letter = letter(character);
    // The last part of some vowels is a halant, which ends no cluster there:
    // https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-13/
    if letter.class == Halant && letters.last().is_some_and(|(_, before)| (VowelFront..=VowelAfter).contains(&before.class)) && SPLIT_VOWELS.iter().any(|split| split.2 == character as u32) {
        letter.class = VowelAfter;
    }
    // Rules see the joiners. They only choose the forms.
    if matches!(letter.class, Joiner | NonJoiner) { slot.hidden = Hidden::Barrier; }
    slot.part.role = match letter.class { Halant => Role::Halant, Repha => Role::Reph, VowelFront => Role::VowelFront, ToneFront => Role::ToneFront, _ => Role::Other };
    letters.push((slot, letter));
}

/// What happens ahead of each stage. `halants` are the glyphs of halants that
/// the font has not replaced.
pub(crate) fn between(stage: usize, run: &mut [Slot], halants: &[u16]) {
    let made = |run: &mut [Slot], role| for slot in run.iter_mut().filter(|slot| slot.changed) { slot.part.role = role; };
    match stage {
        2 => for cluster in run.chunk_by_mut(|a, b| a.part.syllable == b.part.syllable) {
            for slot in cluster.iter_mut().take(3) { slot.features |= START; }
        },
        3 => made(run, Role::Reph),
        4 => made(run, Role::Front),
        ORDERED => {
            for cluster in run.chunk_by_mut(|a, b| a.part.syllable == b.part.syllable) {
                order(cluster, |slot| match slot.part.role {
                    _ if slot.hidden != Hidden::No => Role::Unseen,
                    Role::Halant if !halants.contains(&slot.glyph) => Role::Other,
                    role => role,
                }, |slot| slot.mark);
            }
            // The other rules work across clusters.
            for slot in run.iter_mut() { slot.part.syllable = 0; }
        }
        _ => {}
    }
    for slot in run { slot.changed = false; }
}

/// The glyphs of the halants in a text.
pub(crate) fn halants(text: &[char], glyph: &dyn Fn(char) -> u16) -> Vec<u16> {
    text.iter().filter(|&&character| letter(character).class == Halant).map(|&character| glyph(character)).collect()
}

/// A character with its class, and whether it is a mark in Unicode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Letter { pub(crate) class: Class, pub(crate) mark: bool }

struct Reader<'a> { text: &'a [Letter], at: usize, end: usize }

impl Reader<'_> {
    /// The next class of the model. Joiners stand anywhere without an effect
    /// on it, but a cluster ends after a non-joiner unless a mark follows, and
    /// between two joiners.
    fn peek(&self) -> Option<(usize, Class)> {
        let mut at = self.at;
        while at < self.end {
            let class = self.text[at].class;
            if !matches!(class, GraphemeJoiner | Joiner | NonJoiner) { return Some((at, class)); }
            let next = self.text.get(at + 1)?;
            if class == NonJoiner && !next.mark || class == Joiner && next.class == Joiner { return None; }
            at += 1;
        }
        None
    }

    fn take(&mut self, wanted: impl Fn(Class) -> bool) -> Option<Class> {
        let (at, class) = self.peek()?;
        wanted(class).then(|| { self.at = at + 1; class })
    }

    fn all(&mut self, wanted: Class) { while self.take(|class| class == wanted).is_some() {} }

    fn modifiers(&mut self) { self.all(ModifierAbove); self.all(ModifierBelow); }

    fn hieroglyphs(&mut self) {
        loop {
            self.all(Open);
            if self.take(|class| class == Hieroglyph).is_none() { return; }
            for part in [Selector, Mirror, Damage] { self.take(|class| class == part); }
            self.all(Close);
            if self.take(|class| class == PartJoiner).is_none() { return; }
        }
    }

    fn standard(&mut self) {
        self.take(|class| class == Selector);
        self.modifiers();
        loop {
            if self.take(|class| class == Subjoined).is_some() { self.modifiers(); continue; }
            match self.take(|class| matches!(class, Halant | Killer)) {
                Some(Halant) if self.take(|class| class == Base).is_some() => { self.take(|class| class == Selector); self.modifiers(); }
                Some(_) => return,
                None => break,
            }
        }
        let mut last = ModifierBelow;
        while let Some(class) = self.take(|class| (MedialFront..=FinalSign).contains(&class)
            && (class > last || class == last && !matches!(class, MedialFront | MedialAbove | MedialBelow | MedialAfter | FinalSign))) { last = class; }
    }
}

/// The end of the cluster at the start of a text, and whether it lacks a
/// letter, so that a circle stands for it.
pub(crate) fn cluster(text: &[Letter]) -> (usize, bool) {
    let Some(&first) = text.first() else { return (0, false) };
    let mut read = Reader { text, at: 1, end: text.len().min(MAX_CLUSTER) };
    match first.class {
        Base | Placeholder => read.standard(),
        // Without a letter behind them, these stand alone.
        Repha | Stacker => match read.take(|class| matches!(class, Base | Placeholder)) {
            Some(_) => read.standard(),
            None => return (read.finish(), first.mark),
        },
        Single => { read.take(|class| class == Selector); }
        Symbol => { read.take(|class| class == Selector); read.modifiers(); }
        Hieroglyph | Open => { read.at = 0; read.hieroglyphs(); read.at = read.at.max(1); }
        Number => loop {
            read.take(|class| class == Selector);
            if read.take(|class| class == NumberJoiner).is_none() || read.take(|class| class == Number).is_none() { break; }
        },
        _ => return (read.finish(), first.mark),
    }
    (read.finish(), false)
}

impl Reader<'_> {
    /// Joiners behind a cluster belong to it.
    fn finish(mut self) -> usize {
        while self.at < self.end && matches!(self.text[self.at].class, GraphemeJoiner | Joiner | NonJoiner) {
            if self.text[self.at].class == Joiner && self.text[self.at - 1].class == Joiner { break; }
            self.at += 1;
        }
        self.at
    }
}

/// What the late order needs to know of a glyph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Other,
    Unseen, Halant, Reph, Front, VowelFront, ToneFront,
}

/// Order the glyphs of a cluster after its basic forms. Nothing passes a
/// halant that the font has left. `mark` says whether a glyph has no room of
/// its own.
pub(crate) fn order<T>(run: &mut [T], role: impl Fn(&T) -> Role, mark: impl Fn(&T) -> bool) {
    // A reph stands behind the first full letter that follows.
    if run.first().is_some_and(|glyph| role(glyph) == Role::Reph) {
        let mut end = 1;
        while end < run.len() && (role(&run[end]) == Role::Unseen || mark(&run[end]) && role(&run[end]) == Role::Other) { end += 1; }
        if end < run.len() && role(&run[end]) != Role::Halant { run[..=end].rotate_left(1); }
    }
    for wanted in [Role::Front, Role::VowelFront, Role::ToneFront] {
        let mut start = 0;
        let mut moved = 0;
        for at in 0..run.len() {
            let own = role(&run[at]);
            // The joiner after a halant stays with it.
            if own == Role::Halant || own == Role::Unseen && start == at && at > 0 { start = at + 1; moved = 0; }
            if own != wanted || wanted == Role::Front && moved > 0 { continue; }
            // Several signs of one kind keep their order.
            run[start + moved..=at].rotate_right(1);
            moved += 1;
        }
    }
}

#[cfg(test)]
#[path = "text_clusters_tests.rs"]
mod tests;
