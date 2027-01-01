//! Where a line can end.
//! https://www.unicode.org/reports/tr14/tr14-57.html
use crate::css::{LineBreak, WordBreak};
use crate::text_unicode_data::{LINE_CLASSES, WIDE_AFFIXES};
use Line::*;

/// Line_Break after LB1. Opening and closing quotation marks are apart from
/// the others, and so are the marks of the scripts that need a dictionary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line { AL, BK, CR, LF, NL, SP, ZW, WJ, GL, CM, ZWJ, OP, CL, CP, EX, SY, IS, QU, QI, QF, NS, CJ, B2, BA, HH, HY, BB, HL, IN, NU, PR, PO, ID, EB, EM, CB, RI, AK, AP, AS, VF, VI, JL, JV, JT, H2, H3, SA, SM }

const LINES: [Line; 49] = [AL, BK, CR, LF, NL, SP, ZW, WJ, GL, CM, ZWJ, OP, CL, CP, EX, SY, IS, QU, QI, QF, NS, CJ, B2, BA, HH, HY, BB, HL, IN, NU, PR, PO, ID, EB, EM, CB, RI, AK, AP, AS, VF, VI, JL, JV, JT, H2, H3, SA, SM];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Break {
    Never,
    /// Between letters that stand for one letter of the text, which no line
    /// divides, not even one that is too short for a word.
    Inside,
    Allowed,
    /// Behind a soft hyphen, which shows if the line ends here.
    /// https://www.w3.org/TR/css-text-4/#hyphens-property
    Hyphen,
    Forced,
}

/// Characters that end their line, whatever the page says about its spaces.
/// https://www.w3.org/TR/css-text-3/#line-break-details
pub(crate) const SEPARATORS: [char; 5] = ['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];

/// White space of a page. A form feed is none.
pub(crate) fn blank(character: char) -> bool { matches!(character, ' ' | '\t' | '\n' | '\r') }

/// The character that lets a word go on in the next line.
pub(crate) const SOFT_HYPHEN: char = '\u{ad}';

impl Break {
    /// Whether a line can end here if it is full.
    pub(crate) fn soft(self) -> bool { matches!(self, Self::Allowed | Self::Hyphen) }
}

/// What the page asks for the lines of a text.
/// https://www.w3.org/TR/css-text-4/#word-break-property
/// https://www.w3.org/TR/css-text-4/#line-break-property
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Manner {
    pub(crate) word: WordBreak,
    pub(crate) line: LineBreak,
    /// The text is Chinese or Japanese.
    pub(crate) east: bool,
    /// Words stay whole at soft hyphens.
    pub(crate) whole: bool,
}

impl Manner {
    /// Whether lines can also end between the letters of a word.
    pub(crate) fn divides(self) -> bool { self.word == WordBreak::BreakAll || self.line == LineBreak::Anywhere }

    /// Whether soft hyphens divide words. Where letters are divided anyway,
    /// no hyphen shows.
    pub(crate) fn hyphenates(self) -> bool {
        !self.whole && !matches!(self.word, WordBreak::BreakAll | WordBreak::AutoPhrase) && self.line != LineBreak::Anywhere
    }
}

/// A character with the marks on it.
#[derive(Clone, Copy, Debug)]
struct Unit {
    character: char,
    class: Line,
    wide: bool,
    reserved: bool,
    /// Of a script that needs a dictionary to find its words.
    dictionary: bool,
    joiner: bool,
    /// A letter, a number, or something that lines treat like one.
    word: bool,
    /// A sign before or after a number that is as wide as an ideograph.
    affix: bool,
    manner: Manner,
}

/// The classes of ASCII, which most text consists of.
const ASCII: [u8; 128] = {
    let mut classes = [0; 128];
    let mut at = 0;
    while LINE_CLASSES[at].0 < 128 {
        let (first, last, value) = LINE_CLASSES[at];
        let mut code = first;
        while code <= last && code < 128 {
            classes[code as usize] = value;
            code += 1;
        }
        at += 1;
    }
    classes
};

impl Unit {
    fn of(character: char) -> Self {
        let code = character as u32;
        let value = ASCII.get(code as usize).copied().unwrap_or_else(|| {
            let at = LINE_CLASSES.partition_point(|range| range.1 < code);
            LINE_CLASSES.get(at).filter(|range| range.0 <= code).map_or(0, |range| range.2)
        });
        let found = LINES[usize::from(value & 63)];
        let class = match found { SA => AL, SM => CM, CJ => NS, class => class };
        Self { character, class, wide: value & 64 != 0, reserved: value & 128 != 0, dictionary: found == SA, joiner: class == ZWJ,
            word: false, affix: false, manner: Manner::default() }
    }

    /// The same character as the page wants it treated.
    fn styled(mut self, manner: Manner) -> Self {
        self.manner = manner;
        if manner == Manner::default() { return self; }
        let code = self.character as u32;
        self.word = matches!(self.class, NU | AL | HL | ID | AK | AP | AS) || self.syllable() || self.character.is_alphanumeric();
        self.affix = matches!(self.class, PO | PR) && WIDE_AFFIXES.binary_search_by(|&(first, last)| if last < code { std::cmp::Ordering::Less } else if first > code { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }).is_ok();
        let loose = manner.line == LineBreak::Loose;
        let ideograph = match self.character {
            '\u{301c}' | '\u{30a0}' => manner.east && manner.line != LineBreak::Strict,
            '\u{3005}' | '\u{303b}' | '\u{309d}' | '\u{309e}' | '\u{30fd}' | '\u{30fe}' => loose,
            '\u{30fb}' | '\u{ff1a}' | '\u{ff1b}' | '\u{ff65}' | '\u{203c}' | '\u{2047}'..='\u{2049}' | '\u{ff01}' | '\u{ff1f}' => loose && manner.east,
            // Small kana and the mark of a long sound.
            _ => loose && self.class == NS && self.character.is_alphabetic(),
        };
        if manner.word == WordBreak::Manual { self.dictionary = false; }
        let divided = manner.word == WordBreak::BreakAll && (matches!(self.class, NU | AL | HL | AK | AP | AS) || self.syllable());
        if ideograph || divided { (self.class, self.dictionary) = (ID, false); }
        self
    }
    fn quote(self) -> bool { matches!(self.class, QU | QI | QF) }
    fn letter(self) -> bool { matches!(self.class, AL | HL) }
    fn picture(self) -> bool { matches!(self.class, ID | EB | EM) }
    fn syllable(self) -> bool { matches!(self.class, JL | JV | JT | H2 | H3) }
    fn circle(self) -> bool { self.character == '\u{25cc}' }
    fn brahmic(self) -> bool { self.circle() || matches!(self.class, AK | AS) }
    fn hard(self) -> bool { matches!(self.class, BK | CR | LF | NL) }
}

/// What stands before a place, as far as the rules ask for it.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    last: Option<Unit>,
    /// The two units before the last one.
    second: Option<Unit>,
    third: Option<Unit>,
    /// The last unit that is no space, and whether an opening quotation mark
    /// there begins something.
    solid: Option<Unit>,
    opens: bool,
    /// A number and only its signs behind it, and then also a closing bracket.
    number: bool,
    closed: bool,
    /// An odd number of regional letters.
    region: bool,
}

impl Before {
    fn pass(&mut self, unit: Unit) {
        let last = self.last.map(|last| last.class);
        self.closed = self.number && matches!(unit.class, CL | CP);
        self.number = unit.class == NU || self.number && matches!(unit.class, SY | IS);
        self.region = unit.class == RI && !(self.region && last == Some(RI));
        if unit.class != SP {
            self.opens = unit.class == QI && self.last.is_none_or(|last| last.hard() || last.quote() || matches!(last.class, OP | GL | SP | ZW));
            self.solid = Some(unit);
        }
        (self.third, self.second, self.last) = (self.second, self.last, Some(unit));
    }

    /// Where browsers agree on something else than the rules. None of it
    /// concerns a place that the rules require.
    /// https://www.w3.org/TR/css-text-3/#line-break-property
    fn custom(&self, next: Unit) -> Option<Break> {
        let last = self.last?.character;
        // Only a soft hyphen inside of a word divides it.
        if last == SOFT_HYPHEN && self.second.is_none_or(|second| second.hard() || matches!(second.class, SP | ZW)) { return Some(Break::Never); }
        // As in `!important`, `23/Jan/2024` and `a|b`.
        if matches!(last, '!' | '/' | '|') && next.character.is_alphabetic() { return Some(Break::Never); }
        // As in `1234-5678`, but not in `-13`.
        if last == '-' && next.class == NU {
            return Some(if self.second.is_some_and(|second| second.character.is_alphanumeric()) { Break::Allowed } else { Break::Never });
        }
        None
    }

    /// What the page asks for a place. The character before the place decides,
    /// because the standard leaves it open between two elements.
    fn asked(&self, next: Unit) -> Option<Break> {
        let last = self.last?;
        let manner = last.manner;
        if manner.word == WordBreak::KeepAll && last.word && next.word && !(last.dictionary && next.dictionary) { return Some(Break::Never); }
        if manner.line != LineBreak::Loose { return None; }
        let (a, b) = (last.class, next.class);
        let allowed = a == IN && b == IN || last.picture() && matches!(next.character, '\u{2010}' | '\u{2013}')
            || manner.east && (b == PO && next.affix && !last.quote() || a == PR && last.affix && !next.quote() && !matches!(b, BA | HH | HY | NS | IN | PO));
        allowed.then_some(Break::Allowed)
    }

    /// Whether a line can end before `next`. `after` gives the units behind it.
    fn rule(&self, next: Unit, after: &mut dyn Iterator<Item = Unit>) -> Break {
        use Break::*;
        let (Some(last), Some(solid)) = (self.last, self.solid.or(self.last)) else { return Never };
        let (a, b) = (last.class, next.class);
        // LB4 to LB8a.
        if a == CR && b == LF { return Never; }
        if last.hard() { return Forced; }
        if next.hard() || matches!(b, SP | ZW) { return Never; }
        if solid.class == ZW { return Allowed; }
        if last.joiner { return Never; }
        // LB11 to LB12a.
        if b == WJ || a == WJ || a == GL || b == GL && !matches!(a, SP | HY | HH) { return Never; }
        // LB13 to LB17 look over spaces.
        if matches!(b, CL | CP | EX | SY) || solid.class == OP || self.opens { return Never; }
        let (one, two) = (after.next(), after.next());
        if b == QF && one.is_none_or(|one| one.hard() || one.quote() || matches!(one.class, SP | GL | WJ | CL | CP | EX | IS | SY | ZW)) { return Never; }
        if b == IS { return if a == SP && one.is_some_and(|one| one.class == NU) { Allowed } else { Never }; }
        if matches!(solid.class, CL | CP) && b == NS || solid.class == B2 && b == B2 { return Never; }
        if a == SP { return Allowed; }
        if let Some(found) = self.asked(next) { return found; }
        if let Some(found) = self.custom(next) { return found; }
        // LB19 and LB19a.
        if matches!(b, QU | QF) || matches!(a, QU | QI) { return Never; }
        if next.quote() && (!last.wide || one.is_none_or(|one| !one.wide)) { return Never; }
        if last.quote() && (!next.wide || self.second.is_none_or(|second| !second.wide)) { return Never; }
        // LB20 to LB22.
        if a == CB || b == CB { return Allowed; }
        let begins = self.second.is_none_or(|second| second.hard() || matches!(second.class, SP | ZW | CB | GL));
        if matches!(a, HY | HH) && begins && next.letter() { return Never; }
        if matches!(b, BA | HH | HY | NS | IN) || a == BB { return Never; }
        if matches!(a, HY | HH) && self.second.is_some_and(|second| second.class == HL) && b != HL { return Never; }
        if a == SY && b == HL { return Never; }
        // LB23 to LB25.
        if last.letter() && matches!(b, NU | PR | PO) || next.letter() && matches!(a, NU | PR | PO) { return Never; }
        if a == PR && next.picture() || last.picture() && b == PO { return Never; }
        if (self.number || self.closed) && matches!(b, PO | PR) || self.number && b == NU { return Never; }
        if matches!(a, PO | PR) && b == OP && one.is_some_and(|one| one.class == NU || one.class == IS && two.is_some_and(|two| two.class == NU)) { return Never; }
        if b == NU && matches!(a, PO | PR | HY | IS) { return Never; }
        // LB26 and LB27.
        if a == JL && matches!(b, JL | JV | H2 | H3) || matches!(a, JV | H2) && matches!(b, JV | JT) || matches!(a, JT | H3) && b == JT { return Never; }
        if last.syllable() && b == PO || a == PR && next.syllable() { return Never; }
        // LB28 to LB30b.
        // Without a dictionary, lines end between all letters of these scripts.
        // https://www.w3.org/TR/css-text-3/#line-break-details
        if last.dictionary && next.dictionary { return Allowed; }
        if last.letter() && next.letter() { return Never; }
        if a == AP && next.brahmic() || last.brahmic() && matches!(b, VF | VI) { return Never; }
        if a == VI && self.second.is_some_and(Unit::brahmic) && (b == AK || next.circle()) { return Never; }
        if last.brahmic() && next.brahmic() && one.is_some_and(|one| one.class == VF) { return Never; }
        if a == IS && next.letter() { return Never; }
        if b == OP && !next.wide && (last.letter() || a == NU) || a == CP && !last.wide && (next.letter() || b == NU) { return Never; }
        if a == RI && b == RI && self.region { return Never; }
        if b == EM && (a == EB || last.reserved) { return Never; }
        Allowed
    }
}

/// Whether no line ends between a box and this character next to it.
/// https://www.w3.org/TR/css-text-3/#line-break-details
pub(crate) fn holds_boxes(character: char) -> bool { character != '\u{a0}' && matches!(Unit::of(character).class, GL | WJ | ZWJ) }

/// Whether this character is as wide as an ideograph in East Asian text.
pub(crate) fn wide(character: char) -> bool { character >= '\u{1100}' && Unit::of(character).wide }

/// Whether text in the script of this character goes on in the next line of its
/// source without a space: wide characters, other than Hangul and pictures.
pub(crate) fn unspaced(character: char) -> bool {
    if character < '\u{2e80}' || matches!(character, '\u{1f000}'..='\u{1faff}') { return false; }
    let hangul = matches!(character, '\u{302e}' | '\u{302f}' | '\u{3131}'..='\u{318e}' | '\u{3200}'..='\u{321e}' | '\u{3260}'..='\u{327e}'
        | '\u{a960}'..='\u{a97c}' | '\u{ac00}'..='\u{d7fb}' | '\u{ffa0}'..='\u{ffdc}');
    !hangul && character != '\u{3000}' && Unit::of(character).wide
}

/// Whether a line can or has to end before each character. The first has none.
/// `manners` holds what the page asks from each place on, in their order.
pub(crate) fn breaks(text: &[char], manners: &[(usize, Manner)]) -> Vec<Break> {
    let mut manner = Manner::default();
    let mut changes = manners.iter().peekable();
    // LB9 and LB10: marks belong to what stands before them.
    let mut units: Vec<(usize, Unit)> = Vec::new();
    for (at, &character) in text.iter().enumerate() {
        while let Some(change) = changes.next_if(|change| change.0 <= at) { manner = change.1; }
        let mut unit = Unit::of(character);
        // Without its hyphen it is as if it were not there.
        if character == SOFT_HYPHEN && !manner.hyphenates() { unit.class = CM; }
        if matches!(unit.class, CM | ZWJ) {
            if let Some((_, last)) = units.last_mut().filter(|(_, last)| !last.hard() && !matches!(last.class, SP | ZW)) {
                last.joiner = unit.joiner;
                continue;
            }
            (unit.class, unit.wide) = (AL, false);
        }
        units.push((at, unit.styled(manner)));
    }
    let mut whole = vec![false; text.len()];
    for at in crate::text_graphemes::starts(text) { whole[at] = true; }
    let mut breaks = vec![Break::Never; text.len()];
    let mut before = Before::default();
    for (index, &(at, unit)) in units.iter().enumerate() {
        let found = before.rule(unit, &mut units[index + 1..].iter().map(|unit| unit.1));
        let anywhere = before.last.is_some_and(|last| last.manner.line == LineBreak::Anywhere) && !unit.hard();
        let found = if anywhere && found == Break::Never { Break::Allowed } else { found };
        let hyphen = found == Break::Allowed && before.last.is_some_and(|last| last.character == SOFT_HYPHEN && last.manner.hyphenates());
        let found = if hyphen { Break::Hyphen } else { found };
        // No line divides a character of the reader.
        if found == Break::Forced || whole[at] { breaks[at] = found; }
        before.pass(unit);
    }
    breaks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with `|` where a line can end, and `!` where it has to.
    fn show(text: &str) -> String {
        let text: Vec<char> = text.chars().collect();
        breaks(&text, &[]).into_iter().zip(text).fold(String::new(), |mut all, (at, character)| {
            match at { Break::Never | Break::Inside => {} Break::Allowed | Break::Hyphen => all.push('|'), Break::Forced => all.push('!') }
            all.push(character);
            all
        })
    }
    fn check_as(manner: Manner, cases: &[&str]) {
        for &case in cases {
            let text: Vec<char> = case.chars().filter(|c| *c != '|').collect();
            let found = breaks(&text, &[(0, manner)]).into_iter().zip(&text).fold(String::new(), |mut all, (at, &character)| {
                if at.soft() { all.push('|'); }
                all.push(character);
                all
            });
            assert_eq!(found, case, "{manner:?}");
        }
    }
    fn check(cases: &[&str]) {
        for &case in cases {
            let text: String = case.chars().filter(|c| !matches!(c, '|' | '¦')).collect();
            assert_eq!(show(&text), case, "{case:?}");
        }
    }

    #[test]
    fn required_rules_hold() {
        assert_eq!(show("a\r\nb\nc\r\rd\u{85}e\u{b}f\u{2028}g"), "a\r\n!b\n!c\r!\r!d\u{85}!e\u{b}!f\u{2028}!g");
        check(&["a |b", "a  |b", "a\u{200b}|b", "a\u{200b} |)", "a\u{2060}b", "一\u{2060}二", "一\u{a0}二", "a \u{2060}b",
            "一\u{301}|二", "一\u{200d}二", "a \u{301}b", "a\u{301}b"]);
        assert!(breaks(&[], &[]).is_empty());
    }

    #[test]
    fn brackets_and_quotation_marks_stay_with_their_text() {
        check(&["一|(二)|三", "( 二", "一 )", "一|「二」|三", "一、|二。|三", "一|“二”|三", "a |“b” |c", "a“b”c", "« a |»b", "« a »", "a\"一", "一\"二\"三",
            "person(s)", "a|「b」|c", "」 々", "—|a", "一|——|二", "— —"]);
    }

    #[test]
    fn numbers_and_hyphens_stay_together() {
        check(&["$(12.35)", "2,1234", "(12)¢", "12.54¢", "-1/12", "a |.5", "a .b", "₹1,00,000.00", "well-|known", "a |-b", "a |--|b", "e.g.",
            "9...", "5€", "一|5%", "א-|ב", "א-a", "a‐|b", "a|—|b", "100%|一"]);
    }

    #[test]
    fn some_signs_follow_the_custom_of_browsers() {
        for text in ["!important", "23/Jan", "http://www.a/b/c", "and/or", "日/月", "-13", "(-13)", "=-13"] { assert_eq!(show(text), text); }
        let places = |text: &str| breaks(&text.chars().collect::<Vec<_>>(), &[]).iter().map(|&at| at == Break::Allowed).collect::<Vec<_>>();
        assert_eq!(places("a|b"), [false; 3]);
        check(&["23/Jan/|2024", "ABCD-|1234", "1234-|5678", "a |-13", "a! |b", "a/ |b"]);
        // They do not undo what the rules require.
        assert_eq!(show("a/\n"), "a/\n");
        assert_eq!(show("a-\u{2060}1"), "a-\u{2060}1");
        assert_eq!(show("a/\u{200b}b"), "a/\u{200b}|b");
    }

    #[test]
    fn word_break_changes_the_places_between_letters() {
        let word = |word| Manner { word, ..Manner::default() };
        check_as(word(WordBreak::BreakAll), &["a|b |c|d", "a|b, |c", "(a|b)", "!a|b", "e\u{301}|x", "ก|ข", "한|국", "א|ב", "日|a|1", "a\u{a0}b"]);
        check_as(word(WordBreak::KeepAll), &["日月、|火", "日月 |火水", "한국", "日1a", "カー日", "日々", "日-|月", "ก|ข", "日\u{200b}|月", "日|「月」|火"]);
        check_as(word(WordBreak::Manual), &["กขค", "ก\u{200b}|ข", "日|月"]);
        check_as(word(WordBreak::AutoPhrase), &["日|月", "ab |c"]);
    }

    #[test]
    fn soft_hyphens_divide_words() {
        check(&["in\u{ad}|ter\u{ad}|na", "a\u{ad} |b", "日\u{ad}|月", "a\u{ad}, |b", "a\u{ad}\u{2060}b", "a |\u{ad}b", "\u{ad}b", "a\u{ad}\u{ad}|b", "א\u{ad}|ב", "a\u{ad}"]);
        let places = |text: &str, manner: Manner| breaks(&text.chars().collect::<Vec<_>>(), &[(0, manner)]);
        assert_eq!(places("a\u{ad}b c", Manner::default()), [Break::Never, Break::Never, Break::Hyphen, Break::Never, Break::Allowed]);
        assert_eq!(places("a\u{ad}\nb", Manner::default()), [Break::Never, Break::Never, Break::Never, Break::Forced]);
        // The other values do without the hyphen, and without its place.
        for manner in [Manner { whole: true, ..Manner::default() }, Manner { word: WordBreak::AutoPhrase, ..Manner::default() }] {
            check_as(manner, &["in\u{ad}ter", "well-|known", "日\u{ad}|月", "a |\u{ad}b"]);
            assert_eq!(places("日\u{ad}月", manner)[2], Break::Allowed);
        }
        for manner in [Manner { word: WordBreak::BreakAll, ..Manner::default() }, Manner { line: LineBreak::Anywhere, ..Manner::default() }] {
            assert_eq!(places("a\u{ad}b", manner)[2], Break::Allowed, "{manner:?}");
        }
        assert_eq!(places("a\u{ad}b", Manner { word: WordBreak::BreakWord, ..Manner::default() })[2], Break::Hyphen);
    }

    #[test]
    fn line_break_changes_the_places_around_signs() {
        let line = |line, east| Manner { line, east, ..Manner::default() };
        check_as(line(LineBreak::Anywhere, false), &["a|\u{a0}|b|,|c", "a| |b", "a|\u{2060}|b", "(|a|)", "e\u{301}|e", "👩\u{200d}🚀|a"]);
        assert_eq!(breaks(&['a', '\n', 'b'], &[(0, line(LineBreak::Anywhere, false))]), [Break::Never, Break::Never, Break::Forced]);
        for value in [LineBreak::Auto, LineBreak::Normal] {
            check_as(line(value, true), &["日|〜|月", "カ|゠|カ", "きゃ", "カー", "日々", "……", "日‐|月", "日・|月", "日！"]);
            check_as(line(value, false), &["日〜|月"]);
        }
        check_as(line(LineBreak::Strict, true), &["日〜|月", "きゃ", "日々", "日・|月", "５％"]);
        check_as(line(LineBreak::Loose, false), &["き|ゃ", "カ|ー", "日|々", "日…|…", "日|‐|月", "日|–|月", "a‐|b", "日・|月", "日！", "５％", "日〜|月"]);
        check_as(line(LineBreak::Loose, true), &["日|・|月", "日|：|月", "日|！", "日|？", "５|％", "5|℃", "5%", "￥|５", "€|5", "$5", "（％）", "日、"]);
        check_as(Manner { word: WordBreak::BreakAll, ..line(LineBreak::Loose, false) }, &["a|‐|b"]);
        check_as(Manner { word: WordBreak::KeepAll, ..line(LineBreak::Loose, true) }, &["きゃ", "日々"]);
        check_as(Manner { word: WordBreak::KeepAll, ..line(LineBreak::Anywhere, false) }, &["日|月"]);
    }

    #[test]
    fn scripts_have_their_own_rules() {
        check(&["一|二|三", "あ|い", "きゃ", "ア|ー".replace('|', "").as_str(), "한|국", "\u{1100}\u{1161}\u{11a8}|\u{1100}", "ก|ข", "กำ|ข", "กa", "🇦🇧|🇨🇩", "👍🏽|👍", "👩\u{200d}🚀", "\u{1f8ff}|🏽".replace('|', "").as_str(),
            "\u{1b05}\u{1b44}\u{1b05}", "\u{1b05}|\u{1b05}"]);
    }

    #[test]
    fn long_runs_take_linear_time() {
        for part in [" ", "一", "\u{301}", "🇦", "1,", "“ "] {
            let text: Vec<char> = part.repeat(200_000).chars().collect();
            assert_eq!(breaks(&text, &[]).len(), text.len());
        }
    }
}
