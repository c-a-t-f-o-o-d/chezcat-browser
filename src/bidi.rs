//! The order of characters in lines with left-to-right and right-to-left
//! text. https://www.unicode.org/reports/tr9/
//!
//! The classes, brackets and mirrored characters are those of Unicode.
use crate::text_unicode_data::{BIDI_CLASSES, BRACKETS, MIRRORED};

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
/// The classes in the order of the generated table.
const CLASSES: [Class; 23] = [L, R, AL, EN, AN, ES, ET, CS, NSM, BN, B, S, WS, ON, LRE, RLE, LRO, RLO, PDF, LRI, RLI, FSI, PDI];

fn class(character: char) -> Class {
    if character.is_ascii_alphabetic() { return L; }
    let code = character as u32;
    let before = BIDI_CLASSES.partition_point(|range| range.0 <= code);
    BIDI_CLASSES[..before].last().filter(|range| code <= range.1).map_or(L, |range| CLASSES[usize::from(range.2)])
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

/// The direction that a letter has on its own: true from right to left.
pub(crate) fn strong_direction(character: char) -> Option<bool> {
    match class(character) { L => Some(false), R | AL => Some(true), _ => None }
}

/// The picture of a character in right-to-left text.
pub(crate) fn mirrored(character: char) -> char {
    let code = character as u32;
    MIRRORED.binary_search_by_key(&code, |pair| pair.0).ok().and_then(|at| char::from_u32(MIRRORED[at].1)).unwrap_or(character)
}

/// The opening bracket of a pair, and whether this is the one that opens.
/// Both kinds of angle brackets count as the same pair.
fn bracket(character: char) -> Option<(u32, bool)> {
    let same = |code| match code { 0x2329 => 0x3008, 0x232a => 0x3009, other => other };
    let code = same(character as u32);
    let (_, other, opens) = BRACKETS[BRACKETS.binary_search_by_key(&code, |bracket| bracket.0).ok()?];
    Some((if opens { code } else { other }, opens))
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
    // Other removed characters go with the one before them.
    // https://www.unicode.org/reports/tr9/#Retaining_Explicit_Formatting_Characters
    let mut follows = vec![false; text.len()];
    for at in (0..text.len()).rev() {
        match classes[at] {
            B | S => { levels[at] = base; trailing = true; }
            WS | LRI | RLI | FSI | PDI if trailing => levels[at] = base,
            class if removed(class) => if trailing { levels[at] = base; } else { follows[at] = true; },
            _ => trailing = false,
        }
    }
    for at in 1..text.len() { if follows[at] { levels[at] = levels[at - 1]; } }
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
    let mut open: Vec<(u32, usize)> = Vec::new();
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

/// Whether the first letter of a paragraph is one from right to left.
pub(crate) fn begins_right_to_left(text: &[char]) -> bool {
    let classes: Vec<Class> = text.iter().map(|&character| class(character)).collect();
    matches!(first_strong(&classes), Some(R | AL))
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
