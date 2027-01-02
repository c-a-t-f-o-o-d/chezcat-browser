//! How the numbers of counters are written.
//! https://www.w3.org/TR/css-counter-styles-3/#counter-styles
//!
//! The predefined styles stand here in a form of our own. Their characters and
//! ranges follow CSS Counter Styles 3, 27 July 2021, sections 6 and 7.
use super::*;
use std::sync::{Arc, OnceLock};

/// A representation that would be longer comes from the fallback. Styles must
/// have at least 60 characters, and repeated symbols could have any number.
const LONGEST: usize = 250;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum System {
    Cyclic,
    Numeric,
    Alphabetic,
    Symbolic,
    Additive,
    Fixed(i32),
    /// The long Chinese numbers, and whether they are the short form of daily
    /// use.
    Chinese(bool),
    Ethiopic,
}

impl System {
    /// The numbers that a style of this system is for, unless it names others.
    fn range(&self) -> (i32, i32) {
        match self {
            Self::Cyclic | Self::Numeric | Self::Fixed(_) => (i32::MIN, i32::MAX),
            Self::Alphabetic | Self::Symbolic | Self::Ethiopic => (1, i32::MAX),
            Self::Additive => (0, i32::MAX),
            Self::Chinese(_) => (-9999, 9999),
        }
    }
    fn has_sign(&self) -> bool { !matches!(self, Self::Cyclic | Self::Fixed(_)) }
}

/// A style with all of its descriptors. Styles that extend each other share
/// what they have in common.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Definition {
    pub(super) system: System,
    pub(super) symbols: Arc<[Arc<str>]>,
    pub(super) additive: Arc<[(i32, Arc<str>)]>,
    pub(super) negative: (Arc<str>, Arc<str>),
    pub(super) prefix: Arc<str>,
    pub(super) suffix: Arc<str>,
    /// Missing for the range of the system.
    pub(super) range: Option<Arc<[(i32, i32)]>>,
    pub(super) pad: (i32, Arc<str>),
    pub(super) fallback: Arc<str>,
}

impl Definition {
    pub(super) fn new(system: System) -> Self {
        Self { system, symbols: Arc::default(), additive: Arc::default(), negative: ("-".into(), "".into()), prefix: "".into(), suffix: ". ".into(), range: None, pad: (0, "".into()), fallback: "decimal".into() }
    }

    /// The number without a fallback, or nothing if the style cannot write it.
    fn write(&self, value: i32) -> Option<String> {
        let inside = |range: &(i32, i32)| (range.0..=range.1).contains(&value);
        if !self.range.as_ref().map_or_else(|| inside(&self.system.range()), |ranges| ranges.iter().any(inside)) { return None; }
        let signed = value < 0 && self.system.has_sign();
        let number = if signed { i64::from(value).unsigned_abs() as i64 } else { i64::from(value) };
        let mut text = self.plain(number)?;
        let count = |text: &str| {
            let text: Vec<char> = text.chars().collect();
            crate::text_graphemes::starts(&text).count() as i64
        };
        if self.pad.0 > 0 {
            let sign = if signed { count(&self.negative.0) + count(&self.negative.1) } else { 0 };
            let missing = i64::from(self.pad.0) - count(&text) - sign;
            if missing > LONGEST as i64 { return None; }
            if missing > 0 { text.insert_str(0, &self.pad.1.repeat(missing as usize)); }
        }
        if signed { text = format!("{}{text}{}", self.negative.0, self.negative.1); }
        (text.chars().count() <= LONGEST).then_some(text)
    }

    /// The symbols alone. Only some systems get a number below zero.
    fn plain(&self, number: i64) -> Option<String> {
        let length = self.symbols.len() as i64;
        let symbol = |at: i64| self.symbols.get(usize::try_from(at).ok()?).map(|symbol| &**symbol);
        let digits = |mut number: i64, bijective: bool| {
            let mut places = Vec::new();
            while number != 0 {
                if bijective { number -= 1; }
                places.push(symbol(number % length)?);
                number /= length;
            }
            Some(places.iter().rev().copied().collect::<String>())
        };
        match &self.system {
            System::Cyclic => symbol((number - 1).rem_euclid(length.max(1))).map(Into::into),
            System::Fixed(first) => symbol(number - i64::from(*first)).map(Into::into),
            System::Symbolic => {
                let times = (number + length - 1) / length.max(1);
                if times > LONGEST as i64 { return None; }
                symbol((number - 1).rem_euclid(length.max(1))).map(|symbol| symbol.repeat(times as usize))
            }
            System::Numeric if number == 0 => symbol(0).map(Into::into),
            System::Numeric => digits(number, false),
            System::Alphabetic => digits(number, true),
            System::Additive => {
                let mut rest = number;
                if rest == 0 { return self.additive.iter().find(|(weight, _)| *weight == 0).map(|(_, symbol)| (&**symbol).into()); }
                let mut text = String::new();
                for (weight, symbol) in self.additive.iter() {
                    let weight = i64::from(*weight);
                    if weight == 0 || weight > rest { continue; }
                    let times = rest / weight;
                    if times > LONGEST as i64 { return None; }
                    text.push_str(&symbol.repeat(times as usize));
                    rest -= times * weight;
                    if rest == 0 { return Some(text); }
                }
                None
            }
            System::Chinese(short) => Some(chinese(number, &self.symbols, *short)),
            System::Ethiopic => Some(ethiopic(number)),
        }
    }
}

/// Digits with the names of their places. Zeros between other digits are
/// written once.
/// https://www.w3.org/TR/css-counter-styles-3/#limited-chinese
fn chinese(number: i64, symbols: &[Arc<str>], short: bool) -> String {
    if number == 0 { return symbols[0].to_string(); }
    let (mut text, mut gap) = (String::new(), false);
    for (place, unit) in [(3, 1000), (2, 100), (1, 10), (0, 1)] {
        let digit = number / unit % 10;
        if digit == 0 { gap = !text.is_empty(); continue; }
        if std::mem::take(&mut gap) { text.push_str(&symbols[0]); }
        if !(short && place == 1 && digit == 1 && number < 20) { text.push_str(&symbols[digit as usize]); }
        if place > 0 { text.push_str(&symbols[9 + place]); }
    }
    text
}

/// Groups of two digits with a sign for hundreds or ten thousands.
/// https://www.w3.org/TR/css-counter-styles-3/#ethiopic-numeric-counter-style
fn ethiopic(number: i64) -> String {
    if number == 1 { return "\u{1369}".into(); }
    let mut groups = Vec::new();
    let mut rest = number;
    while rest != 0 { groups.push(rest % 100); rest /= 100; }
    let mut text = String::new();
    for (at, &group) in groups.iter().enumerate().rev() {
        let hundreds = at % 2 == 1;
        if group != 0 && !(group == 1 && (hundreds || at + 1 == groups.len())) {
            let sign = |first: u32, digit: i64| (digit > 0).then(|| char::from_u32(first + digit as u32 - 1)).flatten();
            text.extend(sign(0x1372, group / 10));
            text.extend(sign(0x1369, group % 10));
        }
        if hundreds { if group != 0 { text.push('\u{137b}'); } } else if at > 0 { text.push('\u{137c}'); }
    }
    text
}

/// A style that a value has inside of itself.
/// https://www.w3.org/TR/css-counter-styles-3/#symbols-function
#[derive(Debug, PartialEq)]
pub struct Anonymous(Definition);

impl Anonymous {
    pub(super) fn read(inside: &str) -> Option<Self> {
        let mut items = counter_style_rules::items(inside)?.into_iter().peekable();
        let system = match items.next_if(|item| matches!(item, counter_style_rules::Item::Word(_))) {
            None => System::Symbolic,
            Some(counter_style_rules::Item::Word(word)) => match &*word.to_ascii_lowercase() {
                "cyclic" => System::Cyclic,
                "numeric" => System::Numeric,
                "alphabetic" => System::Alphabetic,
                "symbolic" => System::Symbolic,
                "fixed" => System::Fixed(1),
                _ => return None,
            },
            _ => return None,
        };
        let symbols = items.map(|item| match item { counter_style_rules::Item::Text(text) => Some(text), _ => None }).collect::<Option<Vec<_>>>()?;
        if symbols.len() < counter_style_rules::fewest(&system) { return None; }
        Some(Self(Definition { symbols: symbols.into(), suffix: " ".into(), ..Definition::new(system) }))
    }

    pub(super) fn text(&self) -> String {
        let system = match self.0.system {
            System::Cyclic => "cyclic ",
            System::Numeric => "numeric ",
            System::Alphabetic => "alphabetic ",
            System::Fixed(_) => "fixed ",
            _ => "",
        };
        format!("symbols({system}{})", self.0.symbols.iter().map(|symbol| text_emphasis::written(symbol)).collect::<Vec<_>>().join(" "))
    }
}

/// Digits from zero to nine that follow each other in Unicode.
const DIGITS: [(&str, u32); 19] = [("arabic-indic", 0x660), ("bengali", 0x9e6), ("cambodian", 0x17e0), ("khmer", 0x17e0), ("devanagari", 0x966), ("gujarati", 0xae6), ("gurmukhi", 0xa66),
    ("kannada", 0xce6), ("lao", 0xed0), ("malayalam", 0xd66), ("mongolian", 0x1810), ("myanmar", 0x1040), ("oriya", 0xb66), ("persian", 0x6f0), ("tamil", 0xbe6), ("telugu", 0xc66),
    ("thai", 0xe50), ("tibetan", 0xf20), ("decimal", 0x30)];

/// Letters that are used as digits without a zero, and what stands behind them
/// in a marker.
const LETTERS: [(&str, &str, &str); 9] = [
    ("lower-alpha", "abcdefghijklmnopqrstuvwxyz", ". "), ("lower-latin", "abcdefghijklmnopqrstuvwxyz", ". "),
    ("upper-alpha", "ABCDEFGHIJKLMNOPQRSTUVWXYZ", ". "), ("upper-latin", "ABCDEFGHIJKLMNOPQRSTUVWXYZ", ". "),
    ("lower-greek", "αβγδεζηθικλμνξοπρστυφχψω", ". "),
    ("hiragana", "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをん", "、"),
    ("hiragana-iroha", "いろはにほへとちりぬるをわかよたれそつねならむうゐのおくやまけふこえてあさきゆめみしゑひもせす", "、"),
    ("katakana", "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヰヱヲン", "、"),
    ("katakana-iroha", "イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス", "、"),
];

/// Letters for the units, the tens, the hundreds and so on, from one to nine,
/// up to the largest number.
const ADDED: [(&str, &str, i32); 4] = [
    ("armenian", "ԱԲԳԴԵԶԷԸԹԺԻԼԽԾԿՀՁՂՃՄՅՆՇՈՉՊՋՌՍՎՏՐՑՒՓՔ", 9999), ("upper-armenian", "ԱԲԳԴԵԶԷԸԹԺԻԼԽԾԿՀՁՂՃՄՅՆՇՈՉՊՋՌՍՎՏՐՑՒՓՔ", 9999),
    ("lower-armenian", "աբգդեզէըթժիլխծկհձղճմյնշոչպջռսվտրցւփք", 9999),
    ("georgian", "აბგდევზჱთიკლმნჲოპჟრსტჳფქღყშჩცძწჭხჴჯჰჵ", 19999),
];

/// The digits from zero to nine, the names of the places of tens, hundreds and
/// thousands, the sign for numbers below zero and the end of the marker. The
/// first three leave out a one before the name of a place.
const PLACES: [(&str, bool, &str, &str, &str, &str); 9] = [
    ("japanese-informal", true, "〇一二三四五六七八九", "十百千", "マイナス", "、"),
    ("korean-hanja-informal", true, "零一二三四五六七八九", "十百千", "마이너스 ", ", "),
    ("japanese-formal", false, "零壱弐参四伍六七八九", "拾百阡", "マイナス", "、"),
    ("korean-hangul-formal", false, "영일이삼사오육칠팔구", "십백천", "마이너스 ", ", "),
    ("korean-hanja-formal", false, "零壹貳參四五六七八九", "拾百仟", "마이너스 ", ", "),
    ("simp-chinese-informal", true, "零一二三四五六七八九", "十百千", "负", "、"),
    ("simp-chinese-formal", false, "零壹贰叁肆伍陆柒捌玖", "拾佰仟", "负", "、"),
    ("trad-chinese-informal", true, "零一二三四五六七八九", "十百千", "負", "、"),
    ("trad-chinese-formal", false, "零壹貳參肆伍陸柒捌玖", "拾佰仟", "負", "、"),
];

fn symbols(letters: &str) -> Arc<[Arc<str>]> { letters.chars().map(|letter| letter.to_string().into()).collect() }

fn predefined() -> &'static HashMap<&'static str, Arc<Definition>> {
    static STYLES: OnceLock<HashMap<&'static str, Arc<Definition>>> = OnceLock::new();
    STYLES.get_or_init(|| {
        let mut styles = HashMap::new();
        let mut add = |name, style| { styles.insert(name, Arc::new(style)); };
        for (name, zero) in DIGITS {
            add(name, Definition { symbols: (0..10).filter_map(|digit| char::from_u32(zero + digit)).map(|digit| digit.to_string().into()).collect(), ..Definition::new(System::Numeric) });
        }
        add("decimal-leading-zero", Definition { symbols: symbols("0123456789"), pad: (2, "0".into()), ..Definition::new(System::Numeric) });
        add("cjk-decimal", Definition { symbols: symbols("〇一二三四五六七八九"), range: Some([(0, i32::MAX)].into()), suffix: "、".into(), ..Definition::new(System::Numeric) });
        for (name, letters, suffix) in LETTERS { add(name, Definition { symbols: symbols(letters), suffix: suffix.into(), ..Definition::new(System::Alphabetic) }); }
        for (name, letters, last) in ADDED {
            let mut additive: Vec<(i32, Arc<str>)> = letters.chars().enumerate().map(|(at, letter)| ((at as i32 % 9 + 1) * 10i32.pow(at as u32 / 9), letter.to_string().into())).collect();
            additive.reverse();
            add(name, Definition { additive: additive.into(), range: Some([(1, last)].into()), ..Definition::new(System::Additive) });
        }
        for (name, signs) in [("lower-roman", ["m", "cm", "d", "cd", "c", "xc", "l", "xl", "x", "ix", "v", "iv", "i"]), ("upper-roman", ["M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I"])] {
            let additive: Vec<(i32, Arc<str>)> = [1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1].into_iter().zip(signs.map(Into::into)).collect();
            add(name, Definition { additive: additive.into(), range: Some([(1, 3999)].into()), ..Definition::new(System::Additive) });
        }
        // Fifteen and sixteen are written in another way than other numbers.
        let units = ["א", "ב", "ג", "ד", "ה", "ו", "ז", "ח", "ט", "י"];
        let mut additive: Vec<(i32, Arc<str>)> = units.iter().enumerate().rev().map(|(at, unit)| ((at as i32 + 1) * 1000, format!("{unit}׳").into())).collect();
        additive.extend([(400, "ת"), (300, "ש"), (200, "ר"), (100, "ק"), (90, "צ"), (80, "פ"), (70, "ע"), (60, "ס"), (50, "נ"), (40, "מ"), (30, "ל"), (20, "כ"),
            (19, "יט"), (18, "יח"), (17, "יז"), (16, "טז"), (15, "טו")].map(|(weight, sign)| (weight, sign.into())));
        additive.extend(units.iter().enumerate().rev().map(|(at, unit)| (at as i32 + 1, (*unit).into())));
        add("hebrew", Definition { additive: additive.into(), range: Some([(1, 10999)].into()), ..Definition::new(System::Additive) });
        for (name, sign) in [("disc", "\u{2022}"), ("circle", "\u{25e6}"), ("square", "\u{25aa}"), ("disclosure-open", "\u{25be}"), ("disclosure-closed", "\u{25b8}")] {
            add(name, Definition { symbols: [sign.into()].into(), suffix: " ".into(), ..Definition::new(System::Cyclic) });
        }
        for (name, signs) in [("cjk-earthly-branch", "子丑寅卯辰巳午未申酉戌亥"), ("cjk-heavenly-stem", "甲乙丙丁戊己庚辛壬癸")] {
            add(name, Definition { symbols: symbols(signs), suffix: "、".into(), ..Definition::new(System::Fixed(1)) });
        }
        for (name, short, digits, places, negative, suffix) in PLACES {
            let style = if name.contains("chinese") {
                Definition { symbols: symbols(&format!("{digits}{places}")), ..Definition::new(System::Chinese(short)) }
            } else {
                let digits = symbols(digits);
                let mut additive: Vec<(i32, Arc<str>)> = vec![(0, digits[0].clone())];
                for (at, place) in std::iter::once(String::new()).chain(places.chars().map(String::from)).enumerate() {
                    for digit in 1..10 {
                        let one = if short && at > 0 && digit == 1 { "" } else { &*digits[digit] };
                        additive.push((digit as i32 * 10i32.pow(at as u32), format!("{one}{place}").into()));
                    }
                }
                additive.reverse();
                Definition { additive: additive.into(), range: Some([(-9999, 9999)].into()), ..Definition::new(System::Additive) }
            };
            let style = Definition { negative: (negative.into(), "".into()), suffix: suffix.into(), fallback: "cjk-decimal".into(), ..style };
            if name == "trad-chinese-informal" { add("cjk-ideographic", style.clone()); }
            add(name, style);
        }
        add("ethiopic-numeric", Definition { suffix: "/ ".into(), ..Definition::new(System::Ethiopic) });
        styles
    })
}

pub(super) fn is_predefined(name: &str) -> bool { predefined().contains_key(name) }

/// The styles that a page has: its own ones before those that every page has.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Styles { pub(super) own: HashMap<Arc<str>, Arc<Definition>> }

impl Styles {
    pub(super) fn find(&self, name: &str) -> Option<&Arc<Definition>> { self.own.get(name).or_else(|| predefined().get(name)) }

    fn of<'a>(&'a self, style: &'a ListStyle) -> &'a Definition {
        match style {
            ListStyle::Symbols(style) => &style.0,
            // A name that nobody has defined stands for plain numbers.
            _ => style.name().and_then(|name| self.find(name)).unwrap_or(&predefined()["decimal"]),
        }
    }

    /// The symbol or the number without what stands around it in a marker.
    pub(crate) fn representation(&self, style: &ListStyle, value: i32) -> String {
        match style {
            ListStyle::None => return String::new(),
            ListStyle::Text(text) => return text.to_string(),
            ListStyle::Decimal => return value.to_string(),
            _ => {}
        }
        let mut definition: &Definition = self.of(style);
        let mut seen = std::collections::HashSet::new();
        loop {
            if let Some(text) = definition.write(value) { return text; }
            // Plain numbers end a circle of fallbacks.
            let Some(next) = self.find(&definition.fallback).filter(|next| seen.insert(Arc::as_ptr(next))) else { return value.to_string() };
            definition = next;
        }
    }

    /// The text of the marker of an item. The triangles point to where its
    /// lines go on, and to where its blocks do.
    pub(crate) fn marker_of(&self, item: &Style, value: impl FnOnce() -> i32) -> Option<String> {
        let typographic = item.writing.mode.typographic() && item.writing.orientation != TextOrientation::Sideways;
        let sign = match (item.list_style.name(), typographic, item.spacing_rtl) {
            (Some("disclosure-closed"), false, true) => Some('\u{25c2}'),
            (Some("disclosure-closed"), true, false) => Some('\u{25be}'),
            (Some("disclosure-closed"), true, true) => Some('\u{25b4}'),
            (Some("disclosure-open"), true, _) => Some(if item.writing.mode == WritingMode::VerticalLr { '\u{25b8}' } else { '\u{25c2}' }),
            _ => None,
        };
        if let Some(sign) = sign { return Some(format!("{sign} ")); }
        let value = if item.list_style.is_fixed() { 1 } else { value() };
        self.marker(&item.list_style, value).filter(|text| !text.is_empty())
    }

    /// The text of a marker, with what the style puts around the number.
    pub(crate) fn marker(&self, style: &ListStyle, value: i32) -> Option<String> {
        if let ListStyle::None | ListStyle::Text(_) = style { return (*style != ListStyle::None).then(|| self.representation(style, value)); }
        let own = self.of(style);
        Some(format!("{}{}{}", own.prefix, self.representation(style, value), own.suffix))
    }
}

#[cfg(test)]
#[path = "css_counter_style_tests.rs"]
mod tests;
