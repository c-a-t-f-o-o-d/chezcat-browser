//! Which full-width signs give up their empty half next to other signs.
//! https://www.w3.org/TR/css-text-4/#fullwidth-collapsing

/// What a character is for the signs next to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Opening, Closing, Middle,
    /// A comma, full stop or colon. The font tells whether it stands in the
    /// middle or leaves its second half empty.
    Dot,
    Space,
    /// Brackets that are not as wide as an ideograph.
    Narrow { opens: bool },
    Other,
}

impl Kind {
    /// https://www.w3.org/TR/css-text-4/#text-spacing-classes
    fn of(character: char) -> Self {
        match character {
            '\u{2018}' | '\u{201c}' | '\u{3008}' | '\u{300a}' | '\u{300c}' | '\u{300e}' | '\u{3010}' | '\u{3014}' | '\u{3016}' | '\u{3018}' | '\u{301a}' | '\u{301d}'
            | '\u{ff08}' | '\u{ff3b}' | '\u{ff5b}' | '\u{ff5f}' => Self::Opening,
            '\u{2019}' | '\u{201d}' | '\u{3009}' | '\u{300b}' | '\u{300d}' | '\u{300f}' | '\u{3011}' | '\u{3015}' | '\u{3017}' | '\u{3019}' | '\u{301b}' | '\u{301e}' | '\u{301f}'
            | '\u{ff09}' | '\u{ff3d}' | '\u{ff5d}' | '\u{ff60}' => Self::Closing,
            '\u{b7}' | '\u{2027}' | '\u{30fb}' => Self::Middle,
            '\u{3001}' | '\u{3002}' | '\u{ff0c}' | '\u{ff0e}' | '\u{ff1a}' | '\u{ff1b}' => Self::Dot,
            '\u{3000}' => Self::Space,
            _ => crate::bidi::bracket(character).map_or(Self::Other, |(_, opens)| Self::Narrow { opens }),
        }
    }
}

/// Whether a character without a script is written with Chinese, Japanese and
/// Korean letters.
pub(crate) fn eastern(character: char) -> bool {
    matches!(character, '\u{3000}'..='\u{3004}' | '\u{3006}' | '\u{3008}'..='\u{3020}' | '\u{3030}'..='\u{3037}' | '\u{303c}'..='\u{303f}'
        | '\u{309b}' | '\u{309c}' | '\u{30a0}' | '\u{30fb}' | '\u{30fc}' | '\u{ff01}'..='\u{ff65}' | '\u{ffe0}'..='\u{ffe6}')
}

/// The signs of a text that are set in half of their width. `centered` tells
/// whether the font has a comma, full stop or colon in its middle.
pub(super) fn halved(text: &[char], centered: impl Fn(usize) -> bool) -> Vec<bool> {
    let kinds: Vec<_> = text.iter().enumerate().map(|(at, &character)| match Kind::of(character) {
        Kind::Dot => if centered(at) { Kind::Middle } else { Kind::Closing },
        kind => kind,
    }).collect();
    let seen = |at: &usize| !crate::text::unseen(text[*at]);
    (0..text.len()).map(|at| match kinds[at] {
        Kind::Opening => (0..at).rev().find(seen).is_some_and(|before| matches!(kinds[before], Kind::Opening | Kind::Middle | Kind::Space | Kind::Closing | Kind::Narrow { opens: true })),
        Kind::Closing => (at + 1..text.len()).find(seen).is_some_and(|next| matches!(kinds[next], Kind::Closing | Kind::Middle | Kind::Space | Kind::Narrow { opens: false })),
        _ => false,
    }).collect()
}
