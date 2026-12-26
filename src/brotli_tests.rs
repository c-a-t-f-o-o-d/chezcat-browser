//! Streams that are written here bit by bit, without a compressor.
use super::*;

/// Bits from the low end of each byte.
#[derive(Clone, Default)]
struct Writer(Vec<bool>);

impl Writer {
    fn put(&mut self, value: usize, count: u32) -> &mut Self {
        self.0.extend((0..count).map(|at| value >> at & 1 != 0));
        self
    }
    /// The bits of a prefix code go in from its high end.
    fn symbol(&mut self, lengths: &[u8], symbol: usize) -> &mut Self {
        let length = lengths[symbol];
        let before = |at: usize| (lengths[at], at) < (length, symbol) && lengths[at] > 0;
        // Each code before this one takes its share of the code space.
        let code: usize = (0..lengths.len()).filter(|at| before(*at)).map(|at| 1 << (length - lengths[at])).sum();
        self.0.extend((0..length).rev().map(|at| code >> at & 1 != 0));
        self
    }
    /// A code of up to four symbols of equal or listed lengths. Section 3.4.
    fn simple(&mut self, symbols: &[usize], alphabet: usize) -> &mut Self {
        let width = usize::BITS - (alphabet - 1).leading_zeros();
        self.put(1, 2).put(symbols.len() - 1, 2);
        for &symbol in symbols { self.put(symbol, width); }
        if symbols.len() == 4 { self.put(0, 1); }
        self
    }
    /// A code by its lengths, with no repeats. Section 3.5.
    fn complex(&mut self, lengths: &[usize]) -> &mut Self {
        self.lengths();
        for &length in lengths { self.symbol(&LENGTH_CODE, length); }
        self
    }
    /// The code for code lengths: four bits, or five for the last four.
    fn lengths(&mut self) -> &mut Self {
        self.put(0, 2);
        for symbol in [1, 2, 3, 4, 0, 5, 17, 6, 16, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
            if LENGTH_CODE[symbol] == 4 { self.put(1, 2); } else { self.put(3, 2).put(3, 2); }
        }
        self
    }
    fn bytes(&self) -> Vec<u8> {
        self.0.chunks(8).map(|bits| bits.iter().enumerate().map(|(at, bit)| u8::from(*bit) << at).sum()).collect()
    }
}

const LENGTH_CODE: [u8; 18] = [4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 4, 4];

/// A stream with a window of 64 KiB and the start of one last block.
fn last(size: usize) -> Writer {
    let mut out = Writer::default();
    out.put(0, 1).put(1, 1).put(0, 1).put(0, 2).put(size - 1, 16);
    out
}
/// One type for each kind of symbol, no direct distances, one literal mode
/// and one tree of each kind.
fn plain(out: &mut Writer) -> &mut Writer { out.put(0, 3).put(0, 6).put(0, 2).put(0, 2) }

/// A last block that starts on a byte after so many bytes of data. It has the
/// letter "a" and the word "down".
pub(crate) fn ending(before: usize) -> Vec<u8> {
    let mut out = Writer::default();
    out.put(1, 1).put(0, 1).put(0, 2).put(4, 16);
    // The second word, after all of the data and the letter.
    let value = before + 1 + 2 - 1 + 4;
    let width = usize::BITS - 2 - value.leading_zeros();
    let high = value >> width & 1;
    let symbol = 16 + 2 * (width as usize - 1) + high;
    plain(&mut out).simple(&[97], 256).simple(&[128 + 8 + 2], 704).simple(&[symbol], 64);
    out.put(value & ((1 << width) - 1), width);
    out.bytes()
}

fn read(data: &[u8], size: usize) -> Result<Vec<u8>> { decode(data, size, &|| Ok(())) }

#[test]
fn stored_and_empty_streams_have_their_exact_size() {
    let stored = [&[0x0b, 5, 0x80][..], b"hello world", &[3]].concat();
    assert_eq!(read(&stored, 11).unwrap(), b"hello world");
    assert_eq!(read(&[6], 0).unwrap(), b"");
    for size in [0, 10, 12] { assert!(read(&stored, size).unwrap_err().contains("expected size"), "{size}"); }
    for length in 0..stored.len() { assert!(read(&stored[..length], 11).unwrap_err().contains("Truncated"), "{length}"); }
    let calls = std::cell::Cell::new(0);
    let stop = || { calls.set(calls.get() + 1); if calls.get() == 2 { Err("stopped".into()) } else { Ok(()) } };
    assert_eq!(decode(&stored, 11, &stop).unwrap_err(), "stopped");
}

#[test]
fn metadata_and_padding_follow_their_rules() {
    let metadata = |length: usize, width: usize, padding: usize| {
        let mut out = Writer::default();
        out.put(0, 1).put(0, 1).put(3, 2).put(0, 1).put(width, 2).put(length.saturating_sub(1), 8 * width as u32);
        let left = (8 - out.0.len() % 8) % 8;
        out.put(padding, left as u32);
        for at in 0..length { out.put(at, 8); }
        out.put(3, 2);
        out.bytes()
    };
    for (length, width) in [(0, 0), (1, 1), (256, 1), (257, 2)] { assert_eq!(read(&metadata(length, width, 0), 0).unwrap(), b"", "{length}"); }
    assert!(read(&metadata(3, 2, 0), 0).unwrap_err().contains("metadata length"));
    assert!(read(&metadata(3, 1, 1), 0).unwrap_err().contains("padding"));
    assert!(read(&[0b1000_0110], 0).unwrap_err().contains("padding"));
    // A window size that no stream may have, and a length with a zero digit.
    assert!(read(&[0x11], 0).unwrap_err().contains("window"));
    let mut long = Writer::default();
    long.put(0, 1).put(1, 1).put(0, 1).put(1, 2).put(9, 20);
    assert!(read(&long.bytes(), 10).unwrap_err().contains("block length"));
}

#[test]
fn literals_use_codes_of_every_length() {
    // The lengths 1 to 15 with a second code of 15 bits fill the code space.
    let mut lengths = vec![0usize; 256];
    for at in 0..16 { lengths[usize::from(b'a') + at] = (at + 1).min(15); }
    let text = b"ponmlkjihgfedcba";
    let mut out = last(16);
    plain(&mut out).complex(&lengths[..=usize::from(b'p')]);
    // Sixteen literals and a copy that has no effect.
    out.simple(&[264], 704).simple(&[0], 64).put(2, 2);
    let codes = lengths.iter().map(|length| *length as u8).collect::<Vec<_>>();
    for &byte in text { out.symbol(&codes, byte.into()); }
    assert_eq!(read(&out.bytes(), 16).unwrap(), text);
    let data = out.bytes();
    for length in 0..data.len() { assert!(read(&data[..length], 16).is_err(), "{length}"); }
    // A code that leaves space or takes too much of it.
    for wrong in [0, 14] {
        let mut lengths = lengths.clone();
        lengths[usize::from(b'p')] = wrong;
        let mut out = last(16);
        plain(&mut out).complex(&lengths);
        assert!(read(&out.bytes(), 16).unwrap_err().contains("Incomplete"), "{wrong}");
    }
}

#[test]
fn repeated_code_lengths_extend_each_other() {
    // 97 zeros, then 32 symbols of length five.
    let mut out = last(16);
    plain(&mut out).lengths();
    // Zeros: 3 + 5, then (8 - 2) * 8 + 3 + 6 = 57, then 40 more.
    out.symbol(&LENGTH_CODE, 17).put(5, 3).symbol(&LENGTH_CODE, 17).put(6, 3);
    for _ in 0..40 { out.symbol(&LENGTH_CODE, 0); }
    // One length, 3 + 2 copies, (5 - 2) * 4 + 3 + 3 = 18, then 13 more.
    out.symbol(&LENGTH_CODE, 5).symbol(&LENGTH_CODE, 16).put(2, 2).symbol(&LENGTH_CODE, 16).put(3, 2);
    for _ in 0..13 { out.symbol(&LENGTH_CODE, 5); }
    out.simple(&[264], 704).simple(&[0], 64).put(2, 2);
    let mut lengths = vec![0; 256];
    lengths[97..129].fill(5);
    let text = b"zyxwabcdmnopqrst";
    for &byte in text { out.symbol(&lengths, byte.into()); }
    assert_eq!(read(&out.bytes(), 16).unwrap(), text);
    let mut out = last(16);
    plain(&mut out).lengths();
    for _ in 0..4 { out.symbol(&LENGTH_CODE, 17).put(7, 3); }
    assert!(read(&out.bytes(), 16).unwrap_err().contains("exceed their alphabet"));
}

#[test]
fn copies_use_direct_coded_and_earlier_distances() {
    // Two postfix bits and four direct distances.
    let distances = 16 + 4 + (48 << 2);
    let mut lengths = vec![0usize; distances];
    // Symbols: the second distance, last - 1, second + 1, direct 3, and coded.
    let used = [0, 1, 4, 11, 18, 20, 21, 25];
    for symbol in used { lengths[symbol] = 3; }
    let codes = lengths.iter().map(|length| *length as u8).collect::<Vec<_>>();
    let mut out = last(3 + 6 + 3 + 2 + 2 + 2 + 5 + 4);
    out.put(0, 3).put(2, 2).put(1, 4).put(0, 2).put(0, 2);
    out.simple(&[usize::from(b'a'), usize::from(b'b'), usize::from(b'c'), usize::from(b'd')], 256);
    let mut literals = vec![0; 256];
    literals[97..101].fill(2);
    // Commands: insert 3 copy 6, insert 1 copy 2 at the last distance,
    // insert 0 copy 2, insert 0 copy 5.
    out.simple(&[156, 8, 128, 131], 704).complex(&lengths[..=25]);
    let mut commands = vec![0; 704];
    for command in [156, 8, 128, 131] { commands[command] = 2; }
    let mut want = Vec::new();
    let copy = |want: &mut Vec<u8>, count: usize, back: usize| for _ in 0..count { want.push(want[want.len() - back]); };
    out.symbol(&commands, 156);
    for byte in *b"abc" { out.symbol(&literals, byte.into()); }
    out.symbol(&codes, 18); // Direct distance 3.
    want.extend(b"abc"); copy(&mut want, 6, 3);
    out.symbol(&commands, 8).symbol(&literals, 100);
    want.push(b'd'); copy(&mut want, 2, 3);
    out.symbol(&commands, 128).symbol(&codes, 1); // Second distance, 4.
    copy(&mut want, 2, 4);
    out.symbol(&commands, 128).symbol(&codes, 4); // One less, 3.
    copy(&mut want, 2, 3);
    out.symbol(&commands, 128).symbol(&codes, 11); // The one before and one more, 5.
    copy(&mut want, 2, 5);
    out.symbol(&commands, 131).symbol(&codes, 21).put(1, 1); // (0 + 1) * 4 + 1 + 4 + 1.
    copy(&mut want, 5, 10);
    out.symbol(&commands, 128).symbol(&codes, 25).put(0, 1); // (2 + 0) * 4 + 1 + 4 + 1.
    copy(&mut want, 2, 14);
    out.symbol(&commands, 128).symbol(&codes, 0);
    copy(&mut want, 2, 14);
    assert_eq!(read(&out.bytes(), want.len()).unwrap(), want);
}

#[test]
fn block_types_select_trees_through_a_context_map() {
    let mut out = last(12);
    // Three literal types. Types: 1 is the next one, 0 the one before, 4 the
    // third. Lengths: 1 and two bits.
    out.put(1, 1).put(1, 3).put(0, 1).simple(&[1, 0, 4], 5).simple(&[0], 26).put(1, 2);
    let types = [2, 1, 0, 0, 2];
    out.put(0, 2).put(0, 6);
    for mode in [2, 0, 3] { out.put(mode, 2); }
    // Three trees. The map is 64 times each, written as runs of zeros after
    // the move to the front.
    out.put(1, 1).put(1, 3).put(0, 1).put(1, 1).put(5, 4).simple(&[5, 6, 7, 8], 9);
    let map = [0, 0, 0, 0, 0, 2, 2, 2, 2];
    out.symbol(&map, 6).put(0, 6);
    for tree in [7, 8] { out.symbol(&map, tree).symbol(&map, 5).put(31, 5); }
    out.put(1, 1).put(0, 1);
    for byte in *b"abc" { out.simple(&[byte.into()], 256); }
    // Twelve literals: ten and two bits.
    out.simple(&[256], 704).simple(&[0], 64).put(2, 2);
    // 2 of type 0, 3 of type 1, 1 of type 2, 2 of type 1, 4 of type 2.
    for (kind, length) in [(1, 3), (1, 1), (0, 2), (4, 4)] { out.symbol(&types, kind).put(length - 1, 2); }
    assert_eq!(read(&out.bytes(), 12).unwrap(), b"aabbbcbbcccc");
}

#[test]
fn literal_contexts_have_the_tables_of_the_standard() {
    let table = |part: fn(u8) -> u8| crate::compression::crc32(&(0..=255).map(part).collect::<Vec<_>>());
    assert_eq!(table(|byte| text_class(byte).0), 0x8e91_efb7);
    assert_eq!(table(|byte| text_class(byte).1), 0xd01a_32f4);
    assert_eq!(table(magnitude), 0x0dd7_a0d6);
    assert_eq!([0, 1, 2, 3].map(|mode| literal_context(mode, &[b'x', 200])), [8, 50, 2 | 3, 5 << 3 | 3]);
    assert_eq!([0, 1, 2, 3].map(|mode| literal_context(mode, &[])), [0; 4]);
}

#[test]
fn distances_before_the_data_name_words() {
    let stream = |size: usize, command: usize, distances: &[usize], more: &[(usize, u32)]| {
        let mut out = last(size);
        plain(&mut out).simple(&[97], 256).simple(&[command], 704).simple(distances, 64);
        for &(value, count) in more { out.put(value, count); }
        out.put(0, 32);
        out.bytes()
    };
    // One literal, then a copy of four from further back.
    assert_eq!(read(&stream(5, 128 + 8 + 2, &[17], &[]), 5).unwrap(), b"adown");
    // The first command may use the initial last distance, which is 4.
    assert_eq!(read(&stream(5, 8 + 2, &[0], &[]), 5).unwrap(), b"alife");
    // The distance of a word does not count as the last one. The second copy
    // has the initial distance.
    assert_eq!(read(&stream(10, 128 + 8 + 2, &[0, 17], &[(1, 1), (0, 1), (0, 1)]), 10).unwrap(), b"adownaowna");
    let long = [&[0x0b, 5, 0x80][..], b"hello world", &ending(11)].concat();
    assert_eq!(read(&long, 16).unwrap(), b"hello worldadown");
    // No word has two letters, and one must fit into its block.
    assert!(read(&stream(40, 128 + 8, &[17], &[]), 40).unwrap_err().contains("distance"));
    assert!(read(&stream(4, 128 + 8 + 2, &[17], &[]), 4).unwrap_err().contains("block"));
}

#[test]
fn damaged_streams_end_with_an_error() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut decoded = 0;
    for _ in 0..20_000 {
        let mut data = last(16).bytes();
        data.extend((0..random() % 60).map(|_| random() as u8));
        if random() % 2 == 0 { data[0] = random() as u8; }
        if let Ok(out) = read(&data, 16) { assert_eq!(out.len(), 16); decoded += 1; }
    }
    assert!(decoded < 20_000);
}
