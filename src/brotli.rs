//! Brotli decompression for data that names its decoded size, as in WOFF2.
//! https://www.rfc-editor.org/rfc/rfc7932
//!
//! The static dictionary of the format is not part of this program. A stream
//! that refers to it ends with an error of its own.

type Result<T> = std::result::Result<T, String>;

/// The error of a stream that needs a word of the static dictionary.
pub(crate) const DICTIONARY: &str = "Compressed data refers to the static Brotli dictionary, which is not included.";

/// Bits are taken from the low end of each byte.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u64,
    count: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0, hold: 0, count: 0 }
    }
    fn fill(&mut self) {
        while self.count <= 56 {
            let Some(&byte) = self.data.get(self.at) else { return };
            self.hold |= u64::from(byte) << self.count;
            self.count += 8;
            self.at += 1;
        }
    }
    /// The next bits without taking them. Zeros follow the end of the data.
    fn peek(&mut self, count: u32) -> usize {
        if self.count < count { self.fill(); }
        (self.hold & ((1 << count) - 1)) as usize
    }
    fn skip(&mut self, count: u32) -> Result<()> {
        if self.count < count { return Err("Truncated Brotli data.".into()); }
        self.hold >>= count;
        self.count -= count;
        Ok(())
    }
    /// Up to 24 bits as a number.
    fn take(&mut self, count: u32) -> Result<usize> {
        let value = self.peek(count);
        self.skip(count)?;
        Ok(value)
    }
    /// Move to the next byte. The bits before it must be zero.
    fn align(&mut self) -> Result<()> {
        if self.take(self.count % 8)? != 0 { return Err("Brotli padding is not zero.".into()); }
        Ok(())
    }
    /// Whole bytes after `align`.
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        let start = self.at - (self.count / 8) as usize;
        let bytes = start.checked_add(count).and_then(|end| self.data.get(start..end)).ok_or("Truncated Brotli data.")?;
        (self.at, self.hold, self.count) = (start + count, 0, 0);
        Ok(bytes)
    }
}

const FAST: u32 = 8;
const LONGEST: usize = 15;

/// A canonical prefix code. Section 3.
struct Code {
    /// The symbol and length of each short code by its next bits. A length of
    /// zero marks a longer code.
    fast: Vec<(u16, u8)>,
    counts: [u16; LONGEST + 1],
    symbols: Vec<u16>,
}

impl Code {
    /// A code with one symbol takes no bits.
    fn single(symbol: u16) -> Self {
        Self { fast: Vec::new(), counts: [0; LONGEST + 1], symbols: vec![symbol] }
    }

    /// The lengths must describe a complete code.
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0u16; LONGEST + 1];
        for &length in lengths { counts[usize::from(length)] += 1; }
        counts[0] = 0;
        let mut starts = [0usize; LONGEST + 2];
        for length in 1..=LONGEST { starts[length + 1] = starts[length] + usize::from(counts[length]); }
        let mut symbols = vec![0; starts[LONGEST + 1]];
        for (symbol, &length) in lengths.iter().enumerate().filter(|(_, length)| **length > 0) {
            symbols[starts[usize::from(length)]] = symbol as u16;
            starts[usize::from(length)] += 1;
        }
        let mut fast = vec![(0, 0); 1 << FAST];
        let (mut code, mut index) = (0u32, 0);
        for length in 1..=FAST {
            for _ in 0..counts[length as usize] {
                let first = code.reverse_bits() >> (32 - length);
                for slot in (first..1 << FAST).step_by(1 << length) { fast[slot as usize] = (symbols[index], length as u8); }
                code += 1;
                index += 1;
            }
            code <<= 1;
        }
        Self { fast, counts, symbols }
    }

    fn read(&self, bits: &mut Bits<'_>) -> Result<usize> {
        if self.fast.is_empty() { return Ok(usize::from(self.symbols[0])); }
        let (symbol, length) = self.fast[bits.peek(FAST)];
        if length > 0 {
            bits.skip(u32::from(length))?;
            return Ok(usize::from(symbol));
        }
        let next = bits.peek(LONGEST as u32);
        let (mut code, mut first, mut index) = (0, 0, 0);
        for length in 1..=LONGEST {
            code |= next >> (length - 1) & 1;
            let count = usize::from(self.counts[length]);
            if code < first + count {
                bits.skip(length as u32)?;
                return Ok(usize::from(self.symbols[index + code - first]));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Invalid Brotli prefix code.".into())
    }

    /// Read the description of a code for an alphabet. Sections 3.4 and 3.5.
    fn parse(bits: &mut Bits<'_>, alphabet: usize) -> Result<Self> {
        let skipped = bits.take(2)?;
        if skipped == 1 { return Self::simple(bits, alphabet); }
        const ORDER: [usize; 18] = [1, 2, 3, 4, 0, 5, 17, 6, 16, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let mut lengths = [0u8; 18];
        let (mut space, mut used) = (32i32, 0);
        for &symbol in &ORDER[skipped..] {
            let length = match bits.take(2)? {
                0 => 0,
                1 => 4,
                2 => 3,
                _ if bits.take(1)? == 0 => 2,
                _ if bits.take(1)? == 0 => 1,
                _ => 5,
            };
            if length == 0 { continue; }
            lengths[symbol] = length;
            space -= 32 >> length;
            used += 1;
            if space <= 0 { break; }
        }
        if space != 0 && used != 1 { return Err("Invalid Brotli code lengths.".into()); }
        let code = if used == 1 { Self::single(lengths.iter().position(|&length| length > 0).unwrap() as u16) } else { Self::new(&lengths) };
        Self::complex(bits, alphabet, &code)
    }

    fn simple(bits: &mut Bits<'_>, alphabet: usize) -> Result<Self> {
        let count = bits.take(2)? + 1;
        let width = usize::BITS - (alphabet - 1).leading_zeros();
        let mut symbols = [0; 4];
        for at in 0..count {
            let symbol = bits.take(width)?;
            if symbol >= alphabet || symbols[..at].contains(&symbol) { return Err("Invalid symbol in a Brotli code.".into()); }
            symbols[at] = symbol;
        }
        let depths: &[u8] = match count {
            1 => return Ok(Self::single(symbols[0] as u16)),
            2 => &[1, 1],
            3 => &[1, 2, 2],
            _ if bits.take(1)? == 0 => &[2, 2, 2, 2],
            _ => &[1, 2, 3, 3],
        };
        let mut lengths = vec![0; alphabet];
        for (&symbol, &depth) in symbols.iter().zip(depths) { lengths[symbol] = depth; }
        Ok(Self::new(&lengths))
    }

    fn complex(bits: &mut Bits<'_>, alphabet: usize, code: &Self) -> Result<Self> {
        let mut lengths = Vec::with_capacity(alphabet);
        let mut space = 32768i32;
        let mut previous = 8;
        // The repeat code before this one and how often it has repeated.
        let (mut last, mut repeated) = (0, 0);
        while space > 0 && lengths.len() < alphabet {
            let symbol = code.read(bits)?;
            if symbol < 16 {
                (last, repeated) = (0, 0);
                lengths.push(symbol as u8);
                if symbol > 0 {
                    previous = symbol as u8;
                    space -= 32768 >> symbol;
                }
                continue;
            }
            let width = if symbol == 16 { 2 } else { 3 };
            let before = if last == symbol { repeated } else { 0 };
            let base = if before > 0 { (before - 2) << width } else { 0 };
            repeated = base + bits.take(width)? + 3;
            last = symbol;
            let more = repeated - before;
            if more > alphabet - lengths.len() { return Err("Brotli code lengths exceed their alphabet.".into()); }
            let length = if symbol == 16 { previous } else { 0 };
            lengths.resize(lengths.len() + more, length);
            if length > 0 { space -= more as i32 * (32768 >> length); }
        }
        // A complete code has at least two symbols.
        if space != 0 { return Err("Incomplete Brotli prefix code.".into()); }
        lengths.resize(alphabet, 0);
        Ok(Self::new(&lengths))
    }
}

/// A count from 1 to 256. Section 9.2.
fn count(bits: &mut Bits<'_>) -> Result<usize> {
    if bits.take(1)? == 0 { return Ok(1); }
    let width = bits.take(3)?;
    Ok(1 + (1 << width) + bits.take(width as u32)?)
}

fn context_map(bits: &mut Bits<'_>, size: usize, trees: usize) -> Result<Vec<u8>> {
    let mut map = Vec::with_capacity(size);
    if trees < 2 {
        map.resize(size, 0);
        return Ok(map);
    }
    let runs = if bits.take(1)? == 0 { 0 } else { bits.take(4)? + 1 };
    let code = Code::parse(bits, trees + runs)?;
    while map.len() < size {
        let symbol = code.read(bits)?;
        if symbol == 0 || symbol > runs {
            map.push(symbol.saturating_sub(runs) as u8);
        } else {
            let zeros = (1 << symbol) + bits.take(symbol as u32)?;
            if zeros > size - map.len() { return Err("Brotli context map is too long.".into()); }
            map.resize(map.len() + zeros, 0);
        }
    }
    if bits.take(1)? == 1 {
        let mut order: [u8; 256] = std::array::from_fn(|at| at as u8);
        for value in &mut map {
            let at = usize::from(*value);
            *value = order[at];
            order[..=at].rotate_right(1);
        }
    }
    Ok(map)
}

/// The class of a byte for the context of text. Section 7.1, Lut0 and Lut1.
const fn text_class(byte: u8) -> (u8, u8) {
    let recent = match byte {
        b'\t' | b'\n' | b'\r' => 4,
        b' ' => 8,
        b'"' | b'\'' => 16,
        b'%' => 20,
        b'(' | b'<' | b'[' | b'{' => 24,
        b')' | b'>' | b']' | b'}' => 28,
        b',' | b':' | b';' => 32,
        b'.' => 36,
        b'=' => 40,
        b'0'..=b'9' => 44,
        b'A' | b'E' | b'I' | b'O' | b'U' => 48,
        b'A'..=b'Z' => 52,
        b'a' | b'e' | b'i' | b'o' | b'u' => 56,
        b'a'..=b'z' => 60,
        0..=31 | 127 => 0,
        33..=126 => 12,
        128..=191 => byte & 1,
        192..=255 => 2 + (byte & 1),
    };
    let earlier = match byte {
        b'a'..=b'z' => 3,
        b'0'..=b'9' | b'A'..=b'Z' | 224..=255 => 2,
        33..=126 => 1,
        _ => 0,
    };
    (recent, earlier)
}

/// The size of a byte as a signed number. Section 7.1, Lut2.
const fn magnitude(byte: u8) -> u8 {
    match byte { 0 => 0, 1..=15 => 1, 16..=63 => 2, 64..=127 => 3, 128..=191 => 4, 192..=239 => 5, 240..=254 => 6, 255 => 7 }
}

const RECENT: [[u8; 256]; 2] = tables(true);
const EARLIER: [[u8; 256]; 2] = tables(false);
/// For the text and the signed mode, the part that one of two bytes adds.
const fn tables(recent: bool) -> [[u8; 256]; 2] {
    let mut out = [[0; 256]; 2];
    let mut at = 0;
    while at < 256 {
        let (first, second) = text_class(at as u8);
        let size = magnitude(at as u8);
        out[0][at] = if recent { first } else { second };
        out[1][at] = if recent { size << 3 } else { size };
        at += 1;
    }
    out
}

fn literal_context(mode: u8, output: &[u8]) -> usize {
    let byte = |back: usize| output.len().checked_sub(back).map_or(0, |at| output[at]);
    let recent = byte(1);
    usize::from(match mode {
        0 => recent & 63,
        1 => recent >> 2,
        _ => RECENT[usize::from(mode - 2)][usize::from(recent)] | EARLIER[usize::from(mode - 2)][usize::from(byte(2))],
    })
}

/// The block types of one kind of symbol. Section 6.
struct Blocks {
    types: usize,
    codes: Option<(Code, Code)>,
    current: usize,
    previous: usize,
    left: usize,
}

impl Blocks {
    fn parse(bits: &mut Bits<'_>) -> Result<Self> {
        let types = count(bits)?;
        let mut out = Self { types, codes: None, current: 0, previous: 1, left: usize::MAX };
        if types > 1 {
            let codes = (Code::parse(bits, types + 2)?, Code::parse(bits, 26)?);
            out.left = Self::length(bits, &codes.1)?;
            out.codes = Some(codes);
        }
        Ok(out)
    }

    fn length(bits: &mut Bits<'_>, code: &Code) -> Result<usize> {
        const LENGTHS: [(u32, u32); 26] = [(2, 1), (2, 5), (2, 9), (2, 13), (3, 17), (3, 25), (3, 33), (3, 41), (4, 49), (4, 65), (4, 81),
            (4, 97), (5, 113), (5, 145), (5, 177), (5, 209), (6, 241), (6, 305), (7, 369), (8, 497), (9, 753), (10, 1265), (11, 2289),
            (12, 4337), (13, 8433), (24, 16625)];
        let (width, base) = LENGTHS[code.read(bits)?];
        Ok(base as usize + bits.take(width)?)
    }

    /// The block type of the next symbol.
    fn next(&mut self, bits: &mut Bits<'_>) -> Result<usize> {
        if self.left == 0 {
            let (types, lengths) = self.codes.as_ref().ok_or("Brotli block is too long.")?;
            let next = match types.read(bits)? {
                0 => self.previous,
                1 => (self.current + 1) % self.types,
                symbol => symbol - 2,
            };
            (self.previous, self.current) = (self.current, next);
            self.left = Self::length(bits, lengths)?;
        }
        self.left -= 1;
        Ok(self.current)
    }
}

const INSERT: [(u32, u32); 24] = [(0, 0), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (1, 6), (1, 8), (2, 10), (2, 14), (3, 18), (3, 26), (4, 34),
    (4, 50), (5, 66), (5, 98), (6, 130), (7, 194), (8, 322), (9, 578), (10, 1090), (12, 2114), (14, 6210), (24, 22594)];
const COPY: [(u32, u32); 24] = [(0, 2), (0, 3), (0, 4), (0, 5), (0, 6), (0, 7), (0, 8), (0, 9), (1, 10), (1, 12), (2, 14), (2, 18), (3, 22),
    (3, 30), (4, 38), (4, 54), (5, 70), (5, 102), (6, 134), (7, 198), (8, 326), (9, 582), (10, 1094), (24, 2118)];
/// The first insert and copy code of each group of 64 commands.
const GROUPS: [(usize, usize); 11] = [(0, 0), (0, 8), (0, 0), (0, 8), (8, 0), (8, 8), (0, 16), (16, 0), (8, 16), (16, 8), (16, 16)];

/// The last four distances, the latest one first.
struct Distances([usize; 4]);

impl Distances {
    /// The distance of a symbol below 16, which refers to an earlier one.
    fn earlier(&self, symbol: usize) -> Result<usize> {
        const STEPS: [isize; 6] = [-1, 1, -2, 2, -3, 3];
        if symbol < 4 { return Ok(self.0[symbol]); }
        let (from, step) = if symbol < 10 { (self.0[0], STEPS[symbol - 4]) } else { (self.0[1], STEPS[symbol - 10]) };
        from.checked_add_signed(step).filter(|distance| *distance > 0).ok_or_else(|| "Invalid Brotli distance.".into())
    }
    fn push(&mut self, distance: usize) {
        self.0.rotate_right(1);
        self.0[0] = distance;
    }
}

/// Decode one stream that must have exactly this many bytes. The size is the
/// limit of the memory that a stream can ask for.
pub(crate) fn decode(data: &[u8], size: usize, check: &dyn Fn() -> Result<()>) -> Result<Vec<u8>> {
    check()?;
    let bits = &mut Bits::new(data);
    let window = if bits.take(1)? == 0 { 16 } else {
        match bits.take(3)? {
            0 => match bits.take(3)? { 0 => 17, 1 => return Err("Invalid Brotli window size.".into()), width => 8 + width },
            width => 17 + width,
        }
    };
    let window = (1usize << window) - 16;
    let mut distances = Distances([4, 11, 15, 16]);
    let mut output = Vec::new();
    loop {
        check()?;
        let last = bits.take(1)? == 1;
        if last && bits.take(1)? == 1 { break; }
        let nibbles = match bits.take(2)? { 3 => 0, more => 4 + more as u32 };
        if nibbles == 0 {
            // Data that is not part of the output.
            if last || bits.take(1)? != 0 { return Err("Invalid Brotli metadata.".into()); }
            let width = bits.take(2)? as u32;
            let length = if width == 0 { 0 } else { bits.take(8 * width)? + 1 };
            if width > 1 && (length - 1) >> (8 * (width - 1)) == 0 { return Err("Invalid Brotli metadata length.".into()); }
            bits.align()?;
            bits.bytes(length)?;
            continue;
        }
        let length = bits.take(4 * nibbles)?;
        if nibbles > 4 && length >> (4 * (nibbles - 1)) == 0 { return Err("Invalid Brotli block length.".into()); }
        let length = length + 1;
        if length > size - output.len() { return Err("Brotli data exceeds its expected size.".into()); }
        output.try_reserve(length).map_err(|_| "Cannot allocate decoded Brotli data.")?;
        if !last && bits.take(1)? == 1 {
            bits.align()?;
            output.extend_from_slice(bits.bytes(length)?);
        } else {
            block(bits, &mut output, length, window, &mut distances, check)?;
        }
        if last { break; }
    }
    bits.align()?;
    if output.len() != size { return Err("Brotli data is shorter than its expected size.".into()); }
    Ok(output)
}

/// One compressed block. Sections 9.2 and 9.3.
fn block(bits: &mut Bits<'_>, output: &mut Vec<u8>, length: usize, window: usize, distances: &mut Distances, check: &dyn Fn() -> Result<()>) -> Result<()> {
    let end = output.len() + length;
    let mut literal = Blocks::parse(bits)?;
    let mut command = Blocks::parse(bits)?;
    let mut distance = Blocks::parse(bits)?;
    let postfix = bits.take(2)? as u32;
    let direct = bits.take(4)? << postfix;
    let modes = (0..literal.types).map(|_| bits.take(2).map(|mode| mode as u8)).collect::<Result<Vec<_>>>()?;
    let literal_trees = count(bits)?;
    let literal_map = context_map(bits, 64 * literal.types, literal_trees)?;
    let distance_trees = count(bits)?;
    let distance_map = context_map(bits, 4 * distance.types, distance_trees)?;
    let mut codes = |count: usize, alphabet: usize| (0..count).map(|_| Code::parse(bits, alphabet)).collect::<Result<Vec<_>>>();
    let literal_codes = codes(literal_trees, 256)?;
    let command_codes = codes(command.types, 704)?;
    let distance_codes = codes(distance_trees, 16 + direct + (48 << postfix))?;
    let mut next_check = output.len();
    while output.len() < end {
        if output.len() >= next_check {
            check()?;
            next_check = output.len() + 65_536;
        }
        let symbol = command_codes[command.next(bits)?].read(bits)?;
        let (insert, copy) = GROUPS[symbol >> 6];
        let ((insert_bits, insert), (copy_bits, copy)) = (INSERT[insert + (symbol >> 3 & 7)], COPY[copy + (symbol & 7)]);
        let insert = insert as usize + bits.take(insert_bits)?;
        let copy = copy as usize + bits.take(copy_bits)?;
        if insert > end - output.len() { return Err("Brotli literals exceed their block.".into()); }
        for _ in 0..insert {
            let kind = literal.next(bits)?;
            let context = literal_context(modes[kind], output);
            output.push(literal_codes[usize::from(literal_map[64 * kind + context])].read(bits)? as u8);
        }
        // The copy of the last command has no effect.
        if output.len() == end { break; }
        let symbol = if symbol < 128 { 0 } else {
            let kind = distance.next(bits)?;
            distance_codes[usize::from(distance_map[4 * kind + (copy - 2).min(3)])].read(bits)?
        };
        let back = if symbol < 16 {
            distances.earlier(symbol)?
        } else if symbol < 16 + direct {
            symbol - 15
        } else {
            let code = symbol - direct - 16;
            let width = 1 + (code >> (postfix + 1)) as u32;
            let (high, low) = (code >> postfix, code & ((1 << postfix) - 1));
            let offset = ((2 + (high & 1)) << width) - 4;
            ((offset + bits.take(width)?) << postfix) + low + direct + 1
        };
        if back > window.min(output.len()) {
            return Err(if (4..=24).contains(&copy) { DICTIONARY } else { "Invalid Brotli distance." }.into());
        }
        if copy > end - output.len() { return Err("Brotli copy exceeds its block.".into()); }
        if symbol > 0 { distances.push(back); }
        let start = output.len() - back;
        if back >= copy {
            output.extend_from_within(start..start + copy);
        } else {
            for at in start..start + copy { output.push(output[at]); }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "brotli_tests.rs"]
mod tests;
