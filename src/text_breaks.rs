//! Where a line can end.
//! https://www.unicode.org/reports/tr14/tr14-57.html
use crate::text_unicode_data::LINE_CLASSES;
use Line::*;

/// Line_Break after LB1. Opening and closing quotation marks are apart from
/// the others, and so are the marks of the scripts that need a dictionary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line { AL, BK, CR, LF, NL, SP, ZW, WJ, GL, CM, ZWJ, OP, CL, CP, EX, SY, IS, QU, QI, QF, NS, CJ, B2, BA, HH, HY, BB, HL, IN, NU, PR, PO, ID, EB, EM, CB, RI, AK, AP, AS, VF, VI, JL, JV, JT, H2, H3, SA, SM }

const LINES: [Line; 49] = [AL, BK, CR, LF, NL, SP, ZW, WJ, GL, CM, ZWJ, OP, CL, CP, EX, SY, IS, QU, QI, QF, NS, CJ, B2, BA, HH, HY, BB, HL, IN, NU, PR, PO, ID, EB, EM, CB, RI, AK, AP, AS, VF, VI, JL, JV, JT, H2, H3, SA, SM];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Break { Never, Allowed, Forced }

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
        Self { character, class, wide: value & 64 != 0, reserved: value & 128 != 0, dictionary: found == SA, joiner: class == ZWJ }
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
        // As in `!important`, `23/Jan/2024` and `a|b`.
        if matches!(last, '!' | '/' | '|') && next.character.is_alphabetic() { return Some(Break::Never); }
        // As in `1234-5678`, but not in `-13`.
        if last == '-' && next.class == NU {
            return Some(if self.second.is_some_and(|second| second.character.is_alphanumeric()) { Break::Allowed } else { Break::Never });
        }
        None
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

/// Whether a line can or has to end before each character. The first has none.
pub(crate) fn breaks(text: &[char]) -> Vec<Break> {
    // LB9 and LB10: marks belong to what stands before them.
    let mut units: Vec<(usize, Unit)> = Vec::new();
    for (at, &character) in text.iter().enumerate() {
        let mut unit = Unit::of(character);
        if matches!(unit.class, CM | ZWJ) {
            if let Some((_, last)) = units.last_mut().filter(|(_, last)| !last.hard() && !matches!(last.class, SP | ZW)) {
                last.joiner = unit.joiner;
                continue;
            }
            (unit.class, unit.wide) = (AL, false);
        }
        units.push((at, unit));
    }
    let mut whole = vec![false; text.len()];
    for at in crate::text_graphemes::starts(text) { whole[at] = true; }
    let mut breaks = vec![Break::Never; text.len()];
    let mut before = Before::default();
    for (index, &(at, unit)) in units.iter().enumerate() {
        let found = before.rule(unit, &mut units[index + 1..].iter().map(|unit| unit.1));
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
        breaks(&text).into_iter().zip(text).fold(String::new(), |mut all, (at, character)| {
            match at { Break::Never => {} Break::Allowed => all.push('|'), Break::Forced => all.push('!') }
            all.push(character);
            all
        })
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
        assert!(breaks(&[]).is_empty());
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
        let places = |text: &str| breaks(&text.chars().collect::<Vec<_>>()).iter().map(|&at| at == Break::Allowed).collect::<Vec<_>>();
        assert_eq!(places("a|b"), [false; 3]);
        check(&["23/Jan/|2024", "ABCD-|1234", "1234-|5678", "a |-13", "a! |b", "a/ |b"]);
        // They do not undo what the rules require.
        assert_eq!(show("a/\n"), "a/\n");
        assert_eq!(show("a-\u{2060}1"), "a-\u{2060}1");
        assert_eq!(show("a/\u{200b}b"), "a/\u{200b}|b");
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
            assert_eq!(breaks(&text).len(), text.len());
        }
    }
}
