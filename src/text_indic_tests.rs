use super::*;
use crate::font::layout::tests::{ligatures, lookup, single, table};
use crate::font_shaping::LIGATURES;

/// Glyphs that only the rules make. All others have the number of their
/// character.
const REPH_GLYPH: u16 = 1;
const HALF_KA: u16 = 2;
const BELOW_RA: u16 = 3;
const KSSA: u16 = 4;
const PRE_RA: u16 = 5;
const POST_YA: u16 = 6;
const INITIAL: u16 = 7;
const JOINED: u16 = 8;

struct Made<'a> { tables: Tables<'a>, plan: &'a Plan, script: Script, newer: bool, missing: &'a [char] }
impl Font for Made<'_> {
    fn glyph(&self, character: char) -> u16 { if self.missing.contains(&character) { 0 } else { character as u16 } }
    fn forms(&self, consonant: char) -> Forms { Forms::of(&self.tables, self.plan, self.newer, self.glyph(consonant), self.glyph(self.script.halant())) }
}

/// One feature with a rule that makes one glyph of several, or of one.
type Form<'a> = (&'a Tag, &'a str, u16);

fn rules(name: &Tag, forms: &[Form]) -> Vec<u8> {
    let numbers: Vec<[u16; 1]> = (0..forms.len() as u16).map(|at| [at]).collect();
    // Features are found by their names, so that each has all of its rules.
    let mut features: Vec<(&Tag, Vec<u16>)> = Vec::new();
    for (form, number) in forms.iter().zip(&numbers) {
        match features.iter_mut().find(|feature| feature.0 == form.0) { Some(feature) => feature.1.push(number[0]), None => features.push((form.0, number.to_vec())) }
    }
    let features: Vec<(&Tag, &[u16])> = features.iter().map(|(tag, lookups)| (*tag, lookups.as_slice())).collect();
    table(name, &features, forms.iter().map(|(_, text, to)| {
        let glyphs: Vec<u16> = text.chars().map(|character| character as u16).collect();
        if glyphs.len() == 1 { lookup(1, 0, vec![single(&[(glyphs[0], *to)])]) } else { lookup(4, 0, vec![ligatures(&[(glyphs[0], &[(&glyphs[1..], *to)])])]) }
    }).collect())
}

fn slots(script: &Tag, newer: bool, forms: &[Form], missing: &[char], text: &str) -> Vec<Slot> {
    let script = Script::new(Some(*script)).unwrap();
    let data = rules(b"test", forms);
    let tables = Tables { substitution: Some(&data), ..Tables::default() };
    let (stages, last) = script.stages(LIGATURES);
    let plan = tables.plan(&[*b"test"], &[], &stages, &[], &[]);
    let font = Made { tables, plan: &plan, script, newer, missing };
    let text: Vec<char> = text.chars().collect();
    let mut run: Vec<Slot> = text.iter().enumerate().map(|(cluster, &character)| {
        let mut slot = Slot::default();
        (slot.glyph, slot.cluster, slot.features) = (font.glyph(character), cluster, LOCAL | LIGATURES);
        slot
    }).collect();
    arrange(script, newer, &mut run, &text, LIGATURES, &font);
    tables.substitute(&plan, &mut run, false, |stage, run| if stage == last { finish(script, run); });
    run
}

fn written(run: &[Slot]) -> String {
    run.iter().map(|slot| match slot.glyph {
        REPH_GLYPH => '^', HALF_KA => 'k', BELOW_RA => 'r', KSSA => 'K', PRE_RA => 'p', POST_YA => 'y', INITIAL => 'i', JOINED => '+',
        0x200d => '&', 0x200c => '|', other => char::from_u32(other.into()).unwrap(),
    }).collect()
}

fn check(script: &Tag, newer: bool, forms: &[Form], cases: &[(&str, &str)]) {
    for (text, wanted) in cases { assert_eq!(&written(&slots(script, newer, forms, &[], text)), wanted, "{text:?} {}", text.escape_unicode()); }
}

const HINDI: [Form; 4] = [(b"rphf", "\u{930}\u{94d}", REPH_GLYPH), (b"half", "\u{915}\u{94d}", HALF_KA), (b"akhn", "\u{915}\u{94d}\u{937}", KSSA), (b"blwf", "\u{94d}\u{930}", BELOW_RA)];

#[test]
fn signs_reph_and_half_forms_have_their_places_in_devanagari() {
    check(b"deva", true, &HINDI, &[
        ("कि", "िक"), ("की", "की"), ("क्ति", "िkत"), ("क्षि", "िK"), ("क्र", "कr"), ("क्रि", "िकr"),
        // Reph goes behind the signs of its consonant, and before the marks.
        ("र्क", "क^"), ("र्कि", "िक^"), ("र्का", "का^"), ("र्कां", "का^ं"), ("र्क्षि", "िK^"), ("र्क॒ः", "क^ः॒"), ("र्अ", "अ^"),
        // A halant that stays divides the syllable.
        ("द्ति", "द्ित"), ("र्द्त", "द्^त"), ("र्द्क्ति", "द्^िkत"), ("क्", "क्"), ("र्", "र्"),
        // The nukta comes first.
        ("ग\u{94d}\u{93c}त", "ग़्त"), ("ग\u{952}\u{93c}", "ग़\u{952}"),
        ("कत", "कत"), ("किकि", "िकिक"), ("क। कि", "क। िक"), ("१ि", "ि१"),
    ]);
    // Without a form for reph the consonant stays where it is.
    check(b"deva", true, &HINDI[1..], &[("र्कि", "र्िक"), ("र्क", "र्क")]);
}

#[test]
fn joiners_choose_the_forms() {
    check(b"deva", true, &HINDI, &[
        ("क्\u{200d}ष", "k&ष"), ("क्\u{200c}ष", "क्|ष"), ("क्\u{200d}", "k&"), ("क्\u{200c}ति", "क्|ित"), ("र्\u{200d}क", "र्&क"), ("र्\u{200c}क", "र्|क"),
    ]);
    // Telugu has reph only where a joiner asks for it.
    check(b"telu", true, &[(b"rphf", "\u{c30}\u{c4d}", REPH_GLYPH)], &[("ర్క", "ర్క"), ("ర్\u{200d}కు", "కు^&")]);
}

#[test]
fn vowels_with_several_signs_stand_around_the_consonant() {
    check(b"beng", true, &[], &[("কো", "েকা"), ("কৌ", "ে\u{995}\u{9d7}"), ("কে", "েক")]);
    check(b"taml", true, &[], &[("கொ", "ெகா"), ("கௌ", "ெக\u{bd7}")]);
    check(b"orya", true, &[], &[("କୈ", "େ\u{b15}\u{b56}"), ("କୋ", "େକା")]);
    check(b"knda", true, &[], &[("ಕೋ", "ಕ\u{cc6}\u{cc2}\u{cd5}")]);
    // A font without the parts keeps the whole sign.
    assert_eq!(written(&slots(b"beng", true, &[], &['\u{9be}'], "কো")), "\u{995}\u{9cb}");
}

#[test]
fn consonants_after_the_main_one_let_signs_through() {
    let bengali: [Form; 4] = [(b"rphf", "র্", REPH_GLYPH), (b"blwf", "্র", BELOW_RA), (b"pstf", "্য", POST_YA), (b"init", "ে", INITIAL)];
    check(b"beng", true, &bengali, &[
        ("ক্র", "কr"), ("ক্য", "কy"), ("ক্যু", "কুy"), ("ক্যা", "কyা"), ("ক্র্য", "কry"), ("র্ক্য", "ক^y"), ("র্য", "য^"), ("র\u{200d}্য", "র&y"), ("অ্যা", "অyা"),
        // The sign has another form at the start of a word.
        ("কেকে", "iকেক"), (" কে", " iক"),
    ]);
    // A form after the main consonant does not come before one below it.
    check(b"beng", true, &bengali, &[("ক্য্র", "\u{995}\u{9cd}\u{9af}r")]);
    check(b"knda", true, &[(b"blwf", "್ಕ", BELOW_RA)], &[("ಕ್ಕಿ", "ಕಿr"), ("ಕ್ಕೃ", "ಕrೃ")]);
}

#[test]
fn a_consonant_goes_in_front_if_the_font_has_a_form_for_it() {
    let form: Form = (b"pref", "്ര", PRE_RA);
    check(b"mlym", true, &[form], &[("ക്ര", "pക"), ("ക്രെ", "െpക"), ("ക്രൊ", "െpകാ"), ("സ്ക്ര", "സ്pക")]);
    check(b"mlym", true, &[], &[("ക്രെ", "ക്െര")]);
    // The character for reph is one from the start.
    check(b"mlym", true, &[], &[("ൎകാ", "കൎാ")]);
}

#[test]
fn rules_for_forms_stay_within_one_syllable() {
    check(b"deva", true, &[(b"pres", "कत", JOINED), (b"liga", "।।", JOINED)], &[("कत", "कत"), ("।।", "+")]);
    check(b"deva", true, &[(b"pres", "िक", JOINED)], &[("कि", "+"), ("िक", "ि\u{25cc}क")]);
    // Tracked text has the forms of its script and no other ligatures.
    let run = slots(b"deva", true, &HINDI, &[], "र्क्षि");
    assert!(run.iter().all(|slot| slot.cluster == 0));
    assert_eq!(slots(b"deva", true, &HINDI, &[], "कर्कि").iter().map(|slot| slot.cluster).collect::<Vec<_>>(), [0, 1, 1, 1]);
}

#[test]
fn signs_without_a_letter_get_a_circle() {
    check(b"deva", true, &[], &[("ि", "ि\u{25cc}"), ("्", "\u{25cc}्"), ("।ा", "।\u{25cc}ा"), ("\u{a0}ि", "ि\u{a0}")]);
    assert_eq!(written(&slots(b"deva", true, &[], &['\u{25cc}'], "ि")), "ि");
}

#[test]
fn older_fonts_have_the_halant_after_the_consonant() {
    let older: [Form; 2] = [(b"rphf", "র্", REPH_GLYPH), (b"blwf", "র্", BELOW_RA)];
    check(b"beng", false, &older, &[("ক্র", "কr"), ("র্ক্রি", "িকr^")]);
    check(b"beng", true, &older, &[("ক্র", "ক্র")]);
}

#[test]
fn damaged_text_ends() {
    for text in ["क्", "र्", "ि", "क\u{200d}", "्\u{200c}", "क़्र्िंৌ॒"] {
        let text = text.repeat(3000);
        assert!(slots(b"deva", true, &HINDI, &[], &text).len() >= 3000);
    }
}

#[test]
fn characters_have_their_kinds() {
    for (character, wanted) in [('क', Kind::Consonant), ('अ', Kind::Vowel), ('ा', Kind::Sign), ('़', Kind::Nukta), ('्', Kind::Halant), ('ं', Kind::Modifier), ('॒', Kind::Accent),
        ('५', Kind::Carrier), ('\u{a0}', Kind::Carrier), ('\u{200d}', Kind::Joiner), ('।', Kind::Other), ('a', Kind::Other), ('\u{d4e}', Kind::Reph), ('\u{9fc}', Kind::Carrier)] {
        assert_eq!(kind(character), wanted, "{character:?}");
    }
    assert!(sign('ि') && sign('\u{c4d}') && !sign('क') && !sign('\u{200d}') && !sign('a') && links('\u{94d}') && !links('ि'));
    assert_eq!(["deva", "latn"].map(|name| Script::new(name.as_bytes().try_into().ok()).is_some()), [true, false]);
    assert!(SPLIT_VOWELS.is_sorted_by_key(|split| split.0));
}

#[test]
fn the_features_follow_each_other_as_each_script_wants_them() {
    let order = |script: Script| {
        let (stages, last) = script.stages(LIGATURES);
        assert_eq!((last, &stages[1]), (stages.len() - 1, &vec![(*b"locl", LOCAL), (*b"ccmp", LOCAL)]));
        assert!([b"pres", b"abvs", b"blws", b"psts", b"haln", b"calt"].iter().all(|tag| stages[last].iter().any(|feature| feature.0 == **tag)));
        stages[2..last].iter().map(|stage| String::from_utf8(stage[0].0.to_vec()).unwrap()).collect::<Vec<_>>().join(" ")
    };
    for script in [DEVANAGARI, GUJARATI] { assert_eq!(order(script), "nukt akhn rphf rkrf blwf half vatu cjct"); }
    for script in [BENGALI, GURMUKHI] { assert_eq!(order(script), "nukt akhn rphf blwf half pstf vatu cjct"); }
    for script in [TELUGU, KANNADA, MALAYALAM] { assert_eq!(order(script), "nukt akhn rphf pref blwf half pstf cjct"); }
    assert_eq!((order(ODIA).as_str(), order(TAMIL).as_str()), ("nukt akhn rphf blwf pstf cjct", "nukt akhn rphf pref half"));
    // What an earlier stage has made is what the next one sees, and the last
    // ones see the last order.
    check(b"deva", true, &[(b"half", "\u{915}\u{94d}", HALF_KA), (b"nukt", "\u{915}\u{93c}", 0x915), (b"cjct", "\u{2}त", JOINED)], &[("क़्त", "+"), ("क़्ति", "ि+")]);
    check(b"deva", true, &[(b"pres", "िक", JOINED), (b"akhn", "िक", KSSA)], &[("कि", "K")]);
}

#[test]
fn only_a_rule_for_two_glyphs_makes_a_form() {
    // Three glyphs are needed here, so that ra is not a form below ka.
    let longer: [Form; 1] = [(b"blwf", "्रा", BELOW_RA)];
    check(b"deva", true, &longer, &[("क्रि", "क्िर")]);
    check(b"deva", true, &[(b"blwf", "्र", BELOW_RA)], &[("क्रि", "िकr")]);
}

#[test]
fn a_vowel_with_a_sign_that_looks_like_another_one_has_a_circle() {
    check(b"deva", true, &HINDI, &[
        ("\u{905}\u{93e}", "\u{905}\u{25cc}\u{93e}"), ("\u{906}", "\u{906}"), ("\u{915}\u{93e}", "\u{915}\u{93e}"),
        ("\u{915}\u{905}\u{93e}\u{902}\u{915}", "\u{915}\u{905}\u{25cc}\u{93e}\u{902}\u{915}"),
        // The letter I after RA with a halant looks like II.
        ("\u{930}\u{94d}\u{907}", "\u{930}\u{94d}\u{25cc}\u{907}"), ("\u{930}\u{94d}\u{915}", "\u{915}^"),
    ]);
    // Three characters, whose first two are listed too. The sign above has its
    // place before the one behind.
    check(b"gujr", true, &[], &[("\u{a85}\u{abe}\u{ac5}", "\u{a85}\u{25cc}\u{ac5}\u{abe}"), ("\u{a85}\u{ac5}", "\u{a85}\u{25cc}\u{ac5}")]);
    // A font without a circle still has two syllables.
    let run = slots(b"deva", true, &HINDI, &['\u{25cc}'], "\u{905}\u{93e}");
    assert_eq!((written(&run).as_str(), run[0].cluster, run[1].cluster), ("\u{905}\u{93e}", 0, 1));
}

#[test]
fn one_consonant_can_have_forms_both_in_front_and_below() {
    let script = Script::new(Some(*b"mlym")).unwrap();
    let pair = "\u{d4d}\u{d30}";
    let data = rules(b"test", &[(b"pref", pair, PRE_RA), (b"blwf", pair, BELOW_RA)]);
    let tables = Tables { substitution: Some(&data), ..Tables::default() };
    let (stages, _) = script.stages(LIGATURES);
    let plan = tables.plan(&[*b"test"], &[], &stages, &[], &[]);
    let forms = Forms::of(&tables, &plan, true, 0xd30, 0xd4d);
    assert!(forms.has(PRE) && forms.has(BELOW));
    assert!(!forms.has(POST) && !forms.has(HALF));
    let older = Forms::of(&tables, &plan, false, 0xd30, 0xd4d);
    assert!(!older.has(PRE) && !older.has(BELOW));
}
