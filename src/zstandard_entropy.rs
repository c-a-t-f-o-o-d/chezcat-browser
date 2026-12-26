#![allow(dead_code)] // Not connected to the HTTP connection yet.

use super::{buffer, take, Error, Result};

// Fields start at their least significant bit, even when visited in reverse.
fn bits(data: &[u8], start: usize, count: usize) -> usize {
    let mut n = 0;
    for i in 0..count {
        let p = start + i;
        n |= usize::from((data[p / 8] >> (p % 8)) & 1) << i;
    }
    n
}

pub(super) struct Reverse<'a> {
    data: &'a [u8],
    left: usize,
}

impl<'a> Reverse<'a> {
    pub(super) fn new(data: &'a [u8]) -> Result<Self> {
        let last = *data.last().ok_or(Error::Bitstream)?;
        if last == 0 {
            return Err(Error::Bitstream);
        }
        Ok(Self { data, left: data.len() * 8 - 1 - last.leading_zeros() as usize })
    }

    pub(super) fn read(&mut self, n: usize) -> Result<usize> {
        self.left = self.left.checked_sub(n).ok_or(Error::Bitstream)?;
        Ok(bits(self.data, self.left, n))
    }

    pub(super) fn finish(self) -> Result<()> {
        if self.left == 0 { Ok(()) } else { Err(Error::Bitstream) }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Cell {
    pub symbol: usize,
    width: usize,
    base: usize,
}

impl Cell {
    pub(super) fn advance(self, stream: &mut Reverse<'_>) -> Result<usize> {
        Ok(self.base + stream.read(self.width)?)
    }
}

#[derive(Default)]
pub(super) struct Table {
    pub log: usize,
    pub cells: Vec<Cell>,
}

impl Table {
    pub(super) fn single(symbol: usize) -> Result<Self> {
        let mut cells = buffer(1)?;
        cells.push(Cell { symbol, ..Cell::default() });
        Ok(Self { log: 0, cells })
    }

    pub(super) fn build(log: usize, counts: &[i16]) -> Result<Self> {
        let size = 1usize << log;
        if counts.iter().filter(|&&x| x != 0).count() < 2
            || counts.iter().map(|x| x.unsigned_abs() as usize).sum::<usize>() != size
        {
            return Err(Error::Distribution);
        }
        let mut cells = buffer(size)?;
        cells.resize(size, Cell::default());
        let mut high = size;
        let mut ranks = [0usize; 256];
        for (symbol, &n) in counts.iter().enumerate() {
            ranks[symbol] = n.unsigned_abs() as usize;
            if n == -1 {
                high -= 1;
                cells[high].symbol = symbol;
            }
        }
        let stride = size / 2 + size / 8 + 3;
        let mut pos = 0;
        for (symbol, &n) in counts.iter().enumerate() {
            for _ in 0..n {
                cells[pos].symbol = symbol;
                // The odd stride visits each position of this power-of-two table.
                loop {
                    pos = (pos + stride) & (size - 1);
                    if pos < high {
                        break;
                    }
                }
            }
        }
        for cell in &mut cells {
            let rank = &mut ranks[cell.symbol];
            cell.width = log - rank.ilog2() as usize;
            cell.base = (*rank << cell.width) - size;
            *rank += 1;
        }
        Ok(Self { log, cells })
    }

    pub(super) fn read(input: &mut &[u8], max_log: usize, max_symbol: usize) -> Result<Self> {
        let mut cursor = 0;
        let mut read = |n: usize| {
            let start = cursor;
            cursor += n;
            if cursor > input.len() * 8 {
                return Err(Error::Distribution);
            }
            Ok(bits(input, start, n))
        };
        let log = 5 + read(4)?;
        if log > max_log {
            return Err(Error::Distribution);
        }
        let mut left = 1usize << log;
        let mut counts = [0i16; 256];
        let mut i = 0;
        while left > 0 {
            if i > max_symbol {
                return Err(Error::Distribution);
            }
            // Short codes occupy the unused portion of the next power of two.
            let width = (left + 1).ilog2() as usize;
            let short = (2 << width) - (left + 2);
            let mut value = read(width)?;
            if value >= short && read(1)? != 0 {
                value += (1 << width) - short;
            }
            let count = value as i16 - 1;
            counts[i] = count;
            left = left.checked_sub(count.unsigned_abs() as usize).ok_or(Error::Distribution)?;
            i += 1;
            if count == 0 {
                loop {
                    let run = read(2)?;
                    i += run;
                    if i > max_symbol {
                        return Err(Error::Distribution);
                    }
                    if run < 3 {
                        break;
                    }
                }
            }
        }
        take(input, cursor.div_ceil(8))?;
        Self::build(log, &counts[..i])
    }
}

fn weights(input: &mut &[u8]) -> Result<Vec<usize>> {
    let header = take(input, 1)?[0] as usize;
    let mut result = buffer(256)?;
    if header >= 128 {
        let count = header - 127;
        for &byte in take(input, count.div_ceil(2))? {
            result.push((byte >> 4) as usize);
            if result.len() < count {
                result.push((byte & 15) as usize);
            }
        }
    } else {
        let mut data = take(input, header)?;
        let table = Table::read(&mut data, 6, 11)?;
        let mut stream = Reverse::new(data)?;
        let mut states = [stream.read(table.log)?, stream.read(table.log)?];
        loop {
            let which = result.len() % 2;
            let cell = table.cells[states[which]];
            result.push(cell.symbol);
            if result.len() >= 255 {
                return Err(Error::Huffman);
            }
            if cell.width > stream.left {
                result.push(table.cells[states[1 - which]].symbol);
                break;
            }
            states[which] = cell.advance(&mut stream)?;
        }
    }
    let mut sum = 0usize;
    for &w in &result {
        if w > 11 {
            return Err(Error::Huffman);
        }
        if w > 0 {
            sum += 1 << (w - 1);
        }
    }
    if sum == 0 || sum >= 2048 {
        return Err(Error::Huffman);
    }
    let remainder = (sum + 1).next_power_of_two() - sum;
    if !remainder.is_power_of_two() {
        return Err(Error::Huffman);
    }
    result.push(remainder.ilog2() as usize + 1);
    if result.iter().filter(|&&w| w == 1).count() < 2 {
        return Err(Error::Huffman);
    }
    Ok(result)
}

pub(super) struct Huffman {
    width: usize,
    lookup: Vec<(u8, usize)>,
}

impl Huffman {
    pub(super) fn read(input: &mut &[u8]) -> Result<Self> {
        let weights = weights(input)?;
        let size = weights.iter().filter(|&&w| w != 0).map(|&w| 1usize << (w - 1)).sum::<usize>();
        let width = size.ilog2() as usize;
        let mut lookup = buffer(size)?;
        for w in 1..=width {
            for (symbol, &weight) in weights.iter().enumerate() {
                if weight == w {
                    let end = lookup.len() + (1 << (w - 1));
                    lookup.resize(end, (symbol as u8, width + 1 - w));
                }
            }
        }
        if lookup.len() != size {
            return Err(Error::Huffman);
        }
        Ok(Self { width, lookup })
    }

    pub(super) fn expand(&self, data: &[u8], count: usize, out: &mut Vec<u8>,
        stop: &mut impl FnMut() -> bool) -> Result<()>
    {
        let mut stream = Reverse::new(data)?;
        for i in 0..count {
            if i % 4096 == 0 && stop() {
                return Err(Error::Stopped);
            }
            let n = self.width.min(stream.left);
            let prefix = bits(data, stream.left - n, n) << (self.width - n);
            let (symbol, used) = self.lookup[prefix];
            stream.left = stream.left.checked_sub(used).ok_or(Error::Bitstream)?;
            out.push(symbol);
        }
        stream.finish()
    }
}
