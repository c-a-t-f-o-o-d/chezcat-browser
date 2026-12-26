//! The words that every Brotli stream can refer to, and their forms.
//! https://www.rfc-editor.org/rfc/rfc7932#section-8
//!
//! The words and the list of forms are data of RFC 7932, Appendix A and B.
//! See data/brotli/README.md and notices/IETF-RFC-7932-LICENSE.txt.
use super::Result;

static WORDS: &[u8; 122_784] = include_bytes!("../data/brotli/dictionary.bin");
/// How many bits the number of a word of each length has.
const BITS: [u8; 25] = [0, 0, 0, 0, 10, 10, 11, 11, 10, 10, 10, 10, 10, 9, 9, 8, 7, 7, 8, 7, 7, 6, 6, 5, 5];
/// Where the words of each length start.
const STARTS: [usize; 25] = {
    let mut starts = [0; 25];
    let mut length = 4;
    while length < 24 {
        starts[length + 1] = starts[length] + (length << BITS[length]);
        length += 1;
    }
    starts
};

#[derive(Clone, Copy, Debug)]
enum Form {
    Whole,
    /// With capitals for so many characters.
    Raised(usize),
    /// Without so many bytes at the start.
    Later(usize),
    /// Without so many bytes at the end.
    Earlier(usize),
}
use Form::*;

/// What stands before a word, its form, and what stands after it.
static FORMS: [(&[u8], Form, &[u8]); 121] = [
    (b"", Whole, b""), (b"", Whole, b" "), (b" ", Whole, b" "), (b"", Later(1), b""), (b"", Raised(1), b" "), (b"", Whole, b" the "), (b" ", Whole, b""),
    (b"s ", Whole, b" "), (b"", Whole, b" of "), (b"", Raised(1), b""), (b"", Whole, b" and "), (b"", Later(2), b""), (b"", Earlier(1), b""),
    (b", ", Whole, b" "), (b"", Whole, b", "), (b" ", Raised(1), b" "), (b"", Whole, b" in "), (b"", Whole, b" to "), (b"e ", Whole, b" "),
    (b"", Whole, b"\""), (b"", Whole, b"."), (b"", Whole, b"\">"), (b"", Whole, b"\n"), (b"", Earlier(3), b""), (b"", Whole, b"]"),
    (b"", Whole, b" for "), (b"", Later(3), b""), (b"", Earlier(2), b""), (b"", Whole, b" a "), (b"", Whole, b" that "), (b" ", Raised(1), b""),
    (b"", Whole, b". "), (b".", Whole, b""), (b" ", Whole, b", "), (b"", Later(4), b""), (b"", Whole, b" with "), (b"", Whole, b"'"),
    (b"", Whole, b" from "), (b"", Whole, b" by "), (b"", Later(5), b""), (b"", Later(6), b""), (b" the ", Whole, b""), (b"", Earlier(4), b""),
    (b"", Whole, b". The "), (b"", Raised(usize::MAX), b""), (b"", Whole, b" on "), (b"", Whole, b" as "), (b"", Whole, b" is "), (b"", Earlier(7), b""),
    (b"", Earlier(1), b"ing "), (b"", Whole, b"\n\t"), (b"", Whole, b":"), (b" ", Whole, b". "), (b"", Whole, b"ed "), (b"", Later(9), b""),
    (b"", Later(7), b""), (b"", Earlier(6), b""), (b"", Whole, b"("), (b"", Raised(1), b", "), (b"", Earlier(8), b""), (b"", Whole, b" at "),
    (b"", Whole, b"ly "), (b" the ", Whole, b" of "), (b"", Earlier(5), b""), (b"", Earlier(9), b""), (b" ", Raised(1), b", "), (b"", Raised(1), b"\""),
    (b".", Whole, b"("), (b"", Raised(usize::MAX), b" "), (b"", Raised(1), b"\">"), (b"", Whole, b"=\""), (b" ", Whole, b"."), (b".com/", Whole, b""),
    (b" the ", Whole, b" of the "), (b"", Raised(1), b"'"), (b"", Whole, b". This "), (b"", Whole, b","), (b".", Whole, b" "), (b"", Raised(1), b"("),
    (b"", Raised(1), b"."), (b"", Whole, b" not "), (b" ", Whole, b"=\""), (b"", Whole, b"er "), (b" ", Raised(usize::MAX), b" "), (b"", Whole, b"al "),
    (b" ", Raised(usize::MAX), b""), (b"", Whole, b"='"), (b"", Raised(usize::MAX), b"\""), (b"", Raised(1), b". "), (b" ", Whole, b"("),
    (b"", Whole, b"ful "), (b" ", Raised(1), b". "), (b"", Whole, b"ive "), (b"", Whole, b"less "), (b"", Raised(usize::MAX), b"'"),
    (b"", Whole, b"est "), (b" ", Raised(1), b"."), (b"", Raised(usize::MAX), b"\">"), (b" ", Whole, b"='"), (b"", Raised(1), b","),
    (b"", Whole, b"ize "), (b"", Raised(usize::MAX), b"."), (b"\xc2\xa0", Whole, b""), (b" ", Whole, b","), (b"", Raised(1), b"=\""),
    (b"", Raised(usize::MAX), b"=\""), (b"", Whole, b"ous "), (b"", Raised(usize::MAX), b", "), (b"", Raised(1), b"='"), (b" ", Raised(1), b","),
    (b" ", Raised(usize::MAX), b"=\""), (b" ", Raised(usize::MAX), b", "), (b"", Raised(usize::MAX), b","), (b"", Raised(usize::MAX), b"("),
    (b"", Raised(usize::MAX), b". "), (b" ", Raised(usize::MAX), b"."), (b"", Raised(usize::MAX), b"='"), (b" ", Raised(usize::MAX), b". "),
    (b" ", Raised(1), b"=\""), (b" ", Raised(usize::MAX), b"='"), (b" ", Raised(1), b"='"),
];

/// Append a word to the output, which has room for so many bytes more.
/// `distance` counts from the first one that is not in the output.
pub(super) fn append(length: usize, distance: usize, room: usize, output: &mut Vec<u8>) -> Result<()> {
    const UNKNOWN: &str = "Invalid Brotli distance.";
    let bits = BITS.get(length).copied().filter(|&bits| bits > 0).ok_or(UNKNOWN)?;
    let &(before, form, after) = FORMS.get(distance >> bits).ok_or(UNKNOWN)?;
    let start = STARTS[length] + (distance & ((1 << bits) - 1)) * length;
    let word = &WORDS[start..start + length];
    let part = match form {
        Whole | Raised(_) => word,
        Later(count) => &word[count.min(length)..],
        Earlier(count) => &word[..length.saturating_sub(count)],
    };
    if before.len() + part.len() + after.len() > room { return Err("Brotli copy exceeds its block.".into()); }
    output.extend_from_slice(before);
    let start = output.len();
    output.extend_from_slice(part);
    if let Raised(count) = form { raise(&mut output[start..], count); }
    output.extend_from_slice(after);
    Ok(())
}

/// Turn letters into capitals. The rule is right for ASCII, and for others it
/// is what the format says.
fn raise(word: &mut [u8], count: usize) {
    let mut at = 0;
    for _ in 0..count {
        let Some(&first) = word.get(at) else { return };
        let (place, change, size) = match first {
            b'a'..=b'z' => (at, 32, 1),
            0..=191 => (at, 0, 1),
            192..=223 => (at + 1, 32, 2),
            _ => (at + 2, 5, 3),
        };
        if let Some(byte) = word.get_mut(place) { *byte ^= change; }
        at += size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_forms_are_those_of_the_standard() {
        use crate::compression::crc32;
        assert_eq!(crc32(WORDS), 0x5136_cb04);
        assert_eq!(STARTS[24] + (24 << BITS[24]), WORDS.len());
        let mut all = Vec::new();
        for (before, form, after) in FORMS {
            let number = match form { Whole => 0, Raised(1) => 1, Raised(_) => 2, Later(count) => 2 + count, Earlier(count) => 11 + count };
            all.extend([before, &[0, number as u8], after, &[0]].concat());
        }
        assert_eq!((all.len(), crc32(&all)), (648, 0x3d96_5f81));
    }

    #[test]
    fn each_form_changes_a_word_in_its_way() {
        let word = |length: usize, number: usize, form: usize| {
            let mut output = b"<".to_vec();
            append(length, number | form << BITS[length], 100, &mut output).unwrap();
            String::from_utf8_lossy(&output[1..]).into_owned()
        };
        assert_eq!([0, 1, 2, 3].map(|number| word(4, number, 0)), ["time", "down", "life", "left"]);
        for (form, expected) in [(0, "time"), (2, " time "), (3, "ime"), (4, "Time "), (9, "Time"), (12, "tim"), (26, "e"), (34, ""), (39, ""), (42, ""), (44, "TIME"), (54, ""), (64, ""),
            (49, "timing "), (72, ".com/time"), (73, " the time of the "), (102, "\u{a0}time"), (120, " Time='")] {
            assert_eq!(word(4, 0, form), expected, "{form}");
        }
        // The last word of all, and capitals beyond ASCII.
        let last = word(24, 31, 0);
        assert_eq!(last.as_bytes(), &WORDS[WORDS.len() - 24..]);
        let raised = |text: &str, count| { let mut bytes = text.as_bytes().to_vec(); raise(&mut bytes, count); bytes };
        assert_eq!(raised("\u{e9}a\u{434}", usize::MAX), "\u{c9}A\u{414}".as_bytes());
        assert_eq!(raised("\u{e9}a", 1), "\u{c9}a".as_bytes());
        assert_eq!(raised("1a", 1), b"1a");
        assert_eq!(raised("\u{4e2d}", 1), [0xe4, 0xb8, 0xad ^ 5]);
        // A character that is cut off stays.
        for cut in [&[0xc3][..], &[0xe4, 0xb8]] { let mut word = cut.to_vec(); raise(&mut word, usize::MAX); assert_eq!(word, cut); }
    }

    #[test]
    fn places_outside_of_the_words_are_errors() {
        let mut output = Vec::new();
        for (length, distance) in [(0, 0), (3, 0), (25, 0), (usize::MAX, 0), (4, 121 << 10), (24, 121 << 5), (4, usize::MAX)] {
            assert!(append(length, distance, 100, &mut output).unwrap_err().contains("distance"), "{length} {distance}");
        }
        // " time " needs six bytes.
        assert!(append(4, 2 << 10, 5, &mut output).unwrap_err().contains("block"));
        assert!(output.is_empty());
        append(4, 2 << 10, 6, &mut output).unwrap();
        assert_eq!(output, b" time ");
    }
}
