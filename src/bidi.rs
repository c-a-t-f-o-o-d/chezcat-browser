//! The order of characters in lines with left-to-right and right-to-left
//! text. https://www.unicode.org/reports/tr9/
//!
//! Classes come from the block ranges below, which cover the scripts written
//! from right to left, digits, punctuation and symbols. Marks of scripts
//! written from left to right count as letters, which gives the same order.

/// Embedding levels end here, and pairs of brackets in one run as well.
const MAX_LEVEL: u8 = 125;
const MAX_BRACKETS: usize = 63;

/// Formatting characters that a caller can place around a part of the text.
pub(crate) mod control {
    pub(crate) const LRE: char = '\u{202a}';
    pub(crate) const RLE: char = '\u{202b}';
    pub(crate) const PDF: char = '\u{202c}';
    pub(crate) const LRO: char = '\u{202d}';
    pub(crate) const RLO: char = '\u{202e}';
    pub(crate) const LRI: char = '\u{2066}';
    pub(crate) const RLI: char = '\u{2067}';
    pub(crate) const FSI: char = '\u{2068}';
    pub(crate) const PDI: char = '\u{2069}';
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Left-to-right, right-to-left, and Arabic letters.
    L, R, AL,
    /// European and Arabic numbers, and what separates and ends them.
    EN, AN, ES, ET, CS,
    /// Marks belong to the character before them.
    NSM,
    /// Without effect.
    BN,
    /// Paragraph and segment separators, white space, other neutrals.
    B, S, WS, ON,
    LRE, RLE, LRO, RLO, PDF, LRI, RLI, FSI, PDI,
}
use Class::*;

fn within(code: u32, ranges: &[(u32, u32)]) -> bool {
    ranges[..ranges.partition_point(|range| range.0 <= code)].last().is_some_and(|range| code <= range.1)
}

/// Marks of right-to-left scripts and marks that go with any script.
const MARKS: &[(u32, u32)] = &[
    (0x300, 0x36f), (0x483, 0x489), (0x591, 0x5bd), (0x5bf, 0x5bf), (0x5c1, 0x5c2), (0x5c4, 0x5c5), (0x5c7, 0x5c7), (0x610, 0x61a),
    (0x64b, 0x65f), (0x670, 0x670), (0x6d6, 0x6dc), (0x6df, 0x6e4), (0x6e7, 0x6e8), (0x6ea, 0x6ed), (0x711, 0x711), (0x730, 0x74a),
    (0x7a6, 0x7b0), (0x7eb, 0x7f3), (0x7fd, 0x7fd), (0x816, 0x819), (0x81b, 0x823), (0x825, 0x827), (0x829, 0x82d), (0x859, 0x85b),
    (0x897, 0x89f), (0x8ca, 0x8e1), (0x8e3, 0x902), (0x1ab0, 0x1aff), (0x1dc0, 0x1dff), (0x20d0, 0x20f0), (0x302a, 0x302d),
    (0x3099, 0x309a), (0xfb1e, 0xfb1e), (0xfe00, 0xfe0f), (0xfe20, 0xfe2f), (0x10a01, 0x10a0f), (0x10a38, 0x10a3f), (0x10ae5, 0x10ae6),
    (0x10d24, 0x10d27), (0x10eab, 0x10eac), (0x10f46, 0x10f50), (0x10f82, 0x10f85), (0x1e8d0, 0x1e8d6), (0x1e944, 0x1e94a), (0xe0100, 0xe01ef),
];
const ARABIC: &[(u32, u32)] = &[
    (0x600, 0x7bf), (0x860, 0x8ff), (0xfb50, 0xfdff), (0xfe70, 0xfefe), (0x10d00, 0x10d3f), (0x10ec0, 0x10eff), (0x10f30, 0x10f6f),
    (0x1ec70, 0x1ecbf), (0x1ed00, 0x1ed4f), (0x1ee00, 0x1eeff),
];
const RIGHT: &[(u32, u32)] = &[(0x590, 0x5ff), (0x7c0, 0x85f), (0xfb1d, 0xfb4f), (0x10800, 0x10fff), (0x1e800, 0x1efff)];
const EUROPEAN: &[(u32, u32)] = &[
    (0x30, 0x39), (0xb2, 0xb3), (0xb9, 0xb9), (0x6f0, 0x6f9), (0x2070, 0x2070), (0x2074, 0x2079), (0x2080, 0x2089), (0x2488, 0x249b),
    (0xff10, 0xff19), (0x1d7ce, 0x1d7ff), (0x1f100, 0x1f10a), (0x1fbf0, 0x1fbf9),
];
const ARABIC_NUMBERS: &[(u32, u32)] = &[(0x600, 0x605), (0x660, 0x669), (0x66b, 0x66c), (0x6dd, 0x6dd), (0x890, 0x891), (0x8e2, 0x8e2), (0x10d30, 0x10d39), (0x10e60, 0x10e7e)];
const SIGNS: &[(u32, u32)] = &[(0x2b, 0x2b), (0x2d, 0x2d), (0x207a, 0x207b), (0x208a, 0x208b), (0x2212, 0x2212), (0xfb29, 0xfb29), (0xfe62, 0xfe63), (0xff0b, 0xff0b), (0xff0d, 0xff0d)];
const TERMINATORS: &[(u32, u32)] = &[
    (0x23, 0x25), (0xa2, 0xa5), (0xb0, 0xb1), (0x58f, 0x58f), (0x609, 0x60a), (0x66a, 0x66a), (0x9f2, 0x9f3), (0x9fb, 0x9fb), (0xaf1, 0xaf1),
    (0xbf9, 0xbf9), (0xe3f, 0xe3f), (0x17db, 0x17db), (0x2030, 0x2034), (0x20a0, 0x20cf), (0x212e, 0x212e), (0x2213, 0x2213), (0xa838, 0xa839),
    (0xfe5f, 0xfe5f), (0xfe69, 0xfe6a), (0xff03, 0xff05), (0xffe0, 0xffe1), (0xffe5, 0xffe6),
];
const SEPARATORS: &[(u32, u32)] = &[
    (0x2c, 0x2c), (0x2e, 0x2f), (0x3a, 0x3a), (0xa0, 0xa0), (0x60c, 0x60c), (0x202f, 0x202f), (0x2044, 0x2044), (0xfe50, 0xfe50), (0xfe52, 0xfe52),
    (0xfe55, 0xfe55), (0xff0c, 0xff0c), (0xff0e, 0xff0f), (0xff1a, 0xff1a),
];
/// Letters among the symbol blocks below.
const LETTERLIKE: &[(u32, u32)] = &[
    (0x2102, 0x2102), (0x2107, 0x2107), (0x210a, 0x2113), (0x2115, 0x2115), (0x2119, 0x211d), (0x2124, 0x2124), (0x2126, 0x2126), (0x2128, 0x2128),
    (0x212a, 0x212d), (0x212f, 0x2139), (0x213c, 0x213f), (0x2145, 0x2149), (0x214e, 0x214f), (0x2160, 0x2188), (0x2336, 0x237a), (0x2395, 0x2395),
    (0x249c, 0x24e9), (0x26ac, 0x26ac), (0x2800, 0x28ff), (0x1f110, 0x1f169), (0x1f170, 0x1f1ac), (0x1f1e6, 0x1f202), (0x1f210, 0x1f23b),
    (0x1f240, 0x1f248), (0x1f250, 0x1f251),
];
const NEUTRAL: &[(u32, u32)] = &[
    (0x21, 0x22), (0x26, 0x2a), (0x3b, 0x40), (0x5b, 0x60), (0x7b, 0x7e), (0xa1, 0xa1), (0xa6, 0xa9), (0xab, 0xac), (0xae, 0xaf), (0xb4, 0xb4),
    (0xb6, 0xb8), (0xbb, 0xbf), (0xd7, 0xd7), (0xf7, 0xf7), (0x2b9, 0x2ba), (0x2c2, 0x2cf), (0x2d2, 0x2df), (0x2e5, 0x2ed), (0x2ef, 0x2ff),
    (0x374, 0x375), (0x37e, 0x37e), (0x384, 0x385), (0x387, 0x387), (0x3f6, 0x3f6), (0x58a, 0x58a), (0x58d, 0x58e), (0x606, 0x607), (0x60e, 0x60f),
    (0x6de, 0x6de), (0x6e9, 0x6e9), (0x7f6, 0x7f9), (0xf3a, 0xf3d), (0x1390, 0x1399), (0x1400, 0x1400), (0x169b, 0x169c), (0x1800, 0x180a),
    (0x2010, 0x2027), (0x2035, 0x2043), (0x2045, 0x205e), (0x207c, 0x207e), (0x208c, 0x208e), (0x2100, 0x2bff), (0x2ce5, 0x2cea), (0x2cf9, 0x2cff),
    (0x2e00, 0x2fff), (0x3001, 0x3004), (0x3008, 0x3020), (0x3030, 0x3030), (0x3036, 0x3037), (0x303d, 0x303f), (0x309b, 0x309c), (0x30a0, 0x30a0),
    (0x30fb, 0x30fb), (0x31c0, 0x31ef), (0x321d, 0x321e), (0x3250, 0x325f), (0x327c, 0x327e), (0x32b1, 0x32bf), (0x32cc, 0x32cf), (0x3377, 0x337a),
    (0x33de, 0x33df), (0x33ff, 0x33ff), (0x4dc0, 0x4dff), (0xa490, 0xa4c6), (0xa60d, 0xa60f), (0xa700, 0xa721), (0xa788, 0xa788), (0xa828, 0xa82b),
    (0xfd3e, 0xfd4f), (0xfdcf, 0xfdcf), (0xfdfd, 0xfdff), (0xfe10, 0xfe19), (0xfe30, 0xfe4f), (0xfe51, 0xfe51), (0xfe54, 0xfe5e), (0xfe60, 0xfe68),
    (0xfe6b, 0xfe6b), (0xff01, 0xff02), (0xff06, 0xff0a), (0xff1b, 0xff20), (0xff3b, 0xff40), (0xff5b, 0xff65), (0xffe2, 0xffe4), (0xffe8, 0xffee),
    (0xfff9, 0xfffd), (0x1f000, 0x1faff),
];

fn class(character: char) -> Class {
    let code = character as u32;
    match code {
        0x61..=0x7a | 0x41..=0x5a => return L,
        0xa | 0xd | 0x1c..=0x1e | 0x85 | 0x2029 => return B,
        0x9 | 0xb | 0x1f => return S,
        0xc | 0x20 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x205f | 0x3000 => return WS,
        0x200e => return L,
        0x200f => return R,
        0x61c => return AL,
        0x202a => return LRE,
        0x202b => return RLE,
        0x202c => return PDF,
        0x202d => return LRO,
        0x202e => return RLO,
        0x2066 => return LRI,
        0x2067 => return RLI,
        0x2068 => return FSI,
        0x2069 => return PDI,
        _ if ignorable(character) && !mark(character) => return BN,
        _ => {}
    }
    // Exceptions come before the blocks that contain them.
    for (ranges, class) in [
        (MARKS, NSM), (EUROPEAN, EN), (ARABIC_NUMBERS, AN), (SIGNS, ES), (TERMINATORS, ET), (SEPARATORS, CS), (LETTERLIKE, L), (NEUTRAL, ON),
        (ARABIC, AL), (RIGHT, R),
    ] {
        if within(code, ranges) { return class; }
    }
    L
}

/// Characters that belong to the one before them.
pub(crate) fn mark(character: char) -> bool { within(character as u32, MARKS) }

/// Characters without a picture or a width of their own.
pub(crate) fn ignorable(character: char) -> bool {
    matches!(character as u32, 0..=0x8 | 0xe..=0x1b | 0x7f..=0x84 | 0x86..=0x9f | 0xad | 0x61c | 0x200b..=0x200f | 0x202a..=0x202e
        | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xfff0..=0xfff8 | 0xe0000..=0xe0fff)
}

/// Whether the characters need this algorithm in a left-to-right line.
pub(crate) fn needed(text: &[char]) -> bool {
    text.iter().any(|&c| c as u32 >= 0x590 && matches!(class(c), R | AL | AN | RLE | RLO | RLI | LRE | LRO | LRI | FSI))
}

/// Pairs that open and close, and change their picture with the direction.
const BRACKETS: &str = "()[]{}༺༻༼༽᚛᚜⁅⁆⁽⁾₍₎⌈⌉⌊⌋❨❩❪❫❬❭❮❯❰❱❲❳❴❵⟅⟆⟦⟧⟨⟩⟪⟫⟬⟭⟮⟯⦃⦄⦅⦆⦇⦈⦉⦊⦋⦌⦑⦒⦓⦔⦕⦖⦗⦘⧘⧙⧚⧛⧼⧽⸢⸣⸤⸥⸦⸧⸨⸩〈〉《》「」『』【】〔〕〖〗〘〙〚〛﹙﹚﹛﹜﹝﹞（）［］｛｝｟｠｢｣";
/// Other pairs of pictures that mirror each other.
const MIRRORED: &str = "<>«»‹›≤≥≪≫≺≻≼≽≾≿⊂⊃⊆⊇⊊⊋∈∋∉∌∼∽⊢⊣⊰⊱⊲⊳⊴⊵⋉⋊⋋⋌⋐⋑⋖⋗⋘⋙⋚⋛⋜⋝⋞⋟⩽⩾⪯⪰＜＞";

fn partner(pairs: &str, character: char) -> Option<(char, bool)> {
    let mut pairs = pairs.chars();
    while let (Some(open), Some(close)) = (pairs.next(), pairs.next()) {
        if character == open { return Some((close, true)); }
        if character == close { return Some((open, false)); }
    }
    None
}

/// The picture of a character in right-to-left text.
pub(crate) fn mirrored(character: char) -> char {
    partner(BRACKETS, character).or_else(|| partner(MIRRORED, character)).map_or(character, |(other, _)| other)
}

/// Both kinds of angle brackets count as the same pair.
fn bracket(character: char) -> Option<(char, bool)> {
    let character = match character { '\u{2329}' => '〈', '\u{232a}' => '〉', other => other };
    // The opening character identifies the pair.
    partner(BRACKETS, character).map(|(other, opens)| (if opens { character } else { other }, opens))
}

fn initiator(class: Class) -> bool { matches!(class, LRI | RLI | FSI) }
fn removed(class: Class) -> bool { matches!(class, LRE | RLE | LRO | RLO | PDF | BN) }
fn strong(level: u8) -> Class { if level.is_multiple_of(2) { L } else { R } }

/// The first strong character, without the content of isolates.
fn first_strong(classes: &[Class]) -> Option<Class> {
    let mut depth = 0usize;
    for &class in classes {
        match class {
            LRI | RLI | FSI => depth += 1,
            PDI if depth == 0 => return None,
            PDI => depth -= 1,
            L | R | AL if depth == 0 => return Some(class),
            _ => {}
        }
    }
    None
}

/// The level of each character of one paragraph. Without a base, the first
/// strong character decides.
pub(crate) fn levels(text: &[char], base: Option<bool>) -> Vec<u8> {
    let classes: Vec<Class> = text.iter().map(|&c| class(c)).collect();
    let base = u8::from(base.unwrap_or_else(|| matches!(first_strong(&classes), Some(R | AL))));
    // Which isolate initiator belongs to which end.
    let mut ends = vec![None; text.len()];
    let mut open = Vec::new();
    for (at, &class) in classes.iter().enumerate() {
        if initiator(class) { open.push(at); }
        else if class == PDI { if let Some(begin) = open.pop() { ends[begin] = Some(at); } }
        else if class == B { open.clear(); }
    }
    let mut types = classes.clone();
    let mut levels = vec![base; text.len()];
    // Explicit embeddings, overrides and isolates.
    let mut stack: Vec<(u8, Option<Class>, bool)> = vec![(base, None, false)];
    let (mut lost_isolates, mut lost_embeddings, mut isolates) = (0usize, 0usize, 0usize);
    for at in 0..text.len() {
        let (level, force, _) = stack[stack.len() - 1];
        let next = |right: bool| if right { (level + 1) | 1 } else { (level + 2) & !1 };
        levels[at] = level;
        match classes[at] {
            class @ (LRE | RLE | LRO | RLO) => {
                let right = matches!(class, RLE | RLO);
                let next = next(right);
                if next <= MAX_LEVEL && lost_isolates == 0 && lost_embeddings == 0 {
                    stack.push((next, matches!(class, LRO | RLO).then_some(if right { R } else { L }), false));
                } else if lost_isolates == 0 { lost_embeddings += 1; }
            }
            class @ (LRI | RLI | FSI) => {
                if let Some(force) = force { types[at] = force; }
                // Below the last level nothing depends on the content.
                let right = class == RLI || class == FSI && lost_isolates == 0 && matches!(first_strong(&classes[at + 1..ends[at].unwrap_or(text.len())]), Some(R | AL));
                let next = next(right);
                if next <= MAX_LEVEL && lost_isolates == 0 && lost_embeddings == 0 {
                    isolates += 1;
                    stack.push((next, None, true));
                } else { lost_isolates += 1; }
            }
            PDI => {
                if lost_isolates > 0 { lost_isolates -= 1; }
                else if isolates > 0 {
                    lost_embeddings = 0;
                    while stack.pop().is_some_and(|entry| !entry.2) {}
                    isolates -= 1;
                }
                let (level, force, _) = stack[stack.len() - 1];
                levels[at] = level;
                if let Some(force) = force { types[at] = force; }
            }
            PDF => {
                if lost_isolates > 0 {}
                else if lost_embeddings > 0 { lost_embeddings -= 1; }
                else if stack.len() > 1 && !stack[stack.len() - 1].2 { stack.pop(); }
            }
            B => {
                levels[at] = base;
                stack.truncate(1);
                (lost_isolates, lost_embeddings, isolates) = (0, 0, 0);
            }
            BN => {}
            _ => if let Some(force) = force { types[at] = force; }
        }
    }
    // Runs of one level, then sequences of runs that an isolate interrupts.
    let kept: Vec<usize> = (0..text.len()).filter(|&at| !removed(classes[at])).collect();
    let mut runs: Vec<&[usize]> = Vec::new();
    let mut run_of = vec![usize::MAX; text.len()];
    for run in kept.chunk_by(|&a, &b| levels[a] == levels[b]) {
        for &at in run { run_of[at] = runs.len(); }
        runs.push(run);
    }
    let mut continues = vec![false; runs.len()];
    let follower = |run: &[usize]| {
        let last = run[run.len() - 1];
        ends[last].filter(|_| initiator(classes[last])).map(|end| run_of[end])
    };
    for run in &runs { if let Some(next) = follower(run) { continues[next] = true; } }
    let mut place = vec![0; text.len()];
    for (index, &at) in kept.iter().enumerate() { place[at] = index; }
    for first in (0..runs.len()).filter(|&run| !continues[run]) {
        let mut sequence = runs[first].to_vec();
        let mut run = first;
        while let Some(next) = follower(runs[run]) { sequence.extend_from_slice(runs[next]); run = next; }
        let (begin, end) = (sequence[0], sequence[sequence.len() - 1]);
        let level = levels[begin];
        let before = place[begin].checked_sub(1).map_or(base, |index| levels[kept[index]]);
        let after = kept.get(place[end] + 1).filter(|_| !initiator(classes[end])).map_or(base, |&at| levels[at]);
        resolve(text, &classes, &sequence, &mut types, level, strong(level.max(before)), strong(level.max(after)));
        for &at in &sequence {
            levels[at] += match (level % 2, types[at]) { (0, R) => 1, (0, AN | EN) => 2, (1, L | EN | AN) => 1, _ => 0 };
        }
    }
    // Separators and white space at the end belong to the paragraph.
    let mut trailing = true;
    for at in (0..text.len()).rev() {
        match classes[at] {
            B | S => { levels[at] = base; trailing = true; }
            WS | LRI | RLI | FSI | PDI if trailing => levels[at] = base,
            class if removed(class) => if trailing { levels[at] = base; },
            _ => trailing = false,
        }
    }
    for at in 1..text.len() { if removed(classes[at]) && levels[at] != base { levels[at] = levels[at - 1]; } }
    levels
}

/// Weak and neutral types of one sequence of runs.
fn resolve(text: &[char], classes: &[Class], sequence: &[usize], types: &mut [Class], level: u8, start: Class, end: Class) {
    let mut list: Vec<Class> = sequence.iter().map(|&at| types[at]).collect();
    let count = list.len();
    let mut previous = start;
    for class in &mut list {
        if *class == NSM { *class = if initiator(previous) || previous == PDI { ON } else { previous }; }
        previous = *class;
    }
    let mut last = start;
    for class in &mut list {
        match *class {
            L | R | AL => last = *class,
            EN if last == AL => *class = AN,
            _ => {}
        }
        if *class == AL { *class = R; }
    }
    for at in 1..count.saturating_sub(1) {
        let (left, right) = (list[at - 1], list[at + 1]);
        if left == right && (left == EN && matches!(list[at], ES | CS) || left == AN && list[at] == CS) { list[at] = left; }
    }
    let mut at = 0;
    while at < count {
        let stop = at + list[at..].iter().take_while(|class| **class == ET).count();
        if stop > at && (at > 0 && list[at - 1] == EN || list.get(stop) == Some(&EN)) { list[at..stop].fill(EN); }
        at = stop.max(at + 1);
    }
    let mut last = start;
    for class in &mut list {
        match *class {
            ES | ET | CS => *class = ON,
            L | R => last = *class,
            EN if last == L => *class = L,
            _ => {}
        }
    }
    // Brackets take the direction of their content or surroundings.
    let direction = strong(level);
    let side = |class: Class| match class { L => Some(L), R | EN | AN => Some(R), _ => None };
    let mut open: Vec<(char, usize)> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for at in 0..count {
        if list[at] != ON { continue; }
        match bracket(text[sequence[at]]) {
            Some((name, true)) => {
                if open.len() == MAX_BRACKETS { pairs.clear(); break; }
                open.push((name, at));
            }
            Some((name, false)) => if let Some(found) = open.iter().rposition(|entry| entry.0 == name) {
                pairs.push((open[found].1, at));
                open.truncate(found);
            },
            None => {}
        }
    }
    pairs.sort_unstable();
    let (mut context, mut seen) = (start, 0);
    for (from, to) in pairs {
        while seen < from { context = side(list[seen]).unwrap_or(context); seen += 1; }
        let mut inside = list[from + 1..to].iter().filter_map(|class| side(*class)).peekable();
        if inside.peek().is_none() { continue; }
        let class = if inside.any(|class| class == direction) { direction } else { context };
        for at in [from, to] {
            list[at] = class;
            let marks = sequence[at + 1..].iter().take_while(|&&next| classes[next] == NSM).count();
            list[at + 1..at + 1 + marks].fill(class);
        }
    }
    let mut at = 0;
    while at < count {
        let stop = at + list[at..].iter().take_while(|class| matches!(class, B | S | WS | ON | LRI | RLI | FSI | PDI)).count();
        if stop > at {
            let left = if at == 0 { Some(start) } else { side(list[at - 1]) };
            let right = if stop == count { Some(end) } else { side(list[stop]) };
            list[at..stop].fill(left.filter(|_| left == right).unwrap_or(direction));
        }
        at = stop.max(at + 1);
    }
    for (&at, class) in sequence.iter().zip(list) { types[at] = class; }
}

/// The characters of a line from left to right.
pub(crate) fn order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let highest = levels.iter().copied().max().unwrap_or(0);
    let lowest = levels.iter().copied().filter(|level| level % 2 == 1).min().unwrap_or(u8::MAX);
    for level in (lowest..=highest).rev() {
        let mut at = 0;
        while at < order.len() {
            let stop = at + order[at..].iter().take_while(|&&index| levels[index] >= level).count();
            order[at..stop].reverse();
            at = stop.max(at + 1);
        }
    }
    order
}

#[cfg(test)]
#[path = "bidi_tests.rs"]
mod tests;
