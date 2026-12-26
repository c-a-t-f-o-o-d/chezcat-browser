#![allow(dead_code)] // Not connected to the HTTP connection yet.

use super::entropy::{Huffman, Reverse, Table};
use super::{buffer, little, take, Error, Result};
use std::collections::VecDeque;

// RFC 8878 section 3.1.1.3.2.2, in symbol order.
const LITERALS: &[i16] = &[
    4,3,2,2,2,2,2,2,2,2,2,2,2,1,1,1,2,2,2,2,2,2,2,2,2,3,2,1,1,1,1,1,-1,-1,-1,-1,
];
const OFFSETS: &[i16] = &[1,1,1,1,1,1,2,2,2,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,-1,-1,-1,-1,-1];
const MATCHES: &[i16] = &[
    1,4,3,2,2,2,2,2,2,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,1,1,1,1,1,1,-1,-1,-1,-1,-1,-1,-1,
];

pub(super) struct Context {
    tree: Option<Huffman>,
    tables: [Table; 3],
    recent: [usize; 3],
}

impl Default for Context {
    fn default() -> Self {
        Self { tree: None, tables: Default::default(), recent: [1, 4, 8] }
    }
}

impl Context {
    fn literals(&mut self, input: &mut &[u8], limit: usize, stop: &mut impl FnMut() -> bool)
        -> Result<Vec<u8>>
    {
        let first = *input.first().ok_or(Error::Literals)?;
        let kind = first & 3;
        let format = (first >> 2) & 3;
        if kind < 2 {
            let size = match format {
                1 => little(take(input, 2)?) >> 4,
                3 => little(take(input, 3)?) >> 4,
                _ => little(take(input, 1)?) >> 3,
            } as usize;
            if size > limit {
                return Err(Error::BlockSize);
            }
            let mut bytes = buffer(size)?;
            if kind == 0 {
                bytes.extend_from_slice(take(input, size)?);
            } else {
                bytes.resize(size, take(input, 1)?[0]);
            }
            return Ok(bytes);
        }

        let width = [10, 10, 14, 18][format as usize];
        let header = little(take(input, (width * 2 + 4) / 8)?) >> 4;
        let size = (header & ((1 << width) - 1)) as usize;
        let stored = (header >> width) as usize;
        if size > limit {
            return Err(Error::BlockSize);
        }
        let mut streams = take(input, stored)?;
        if kind == 2 {
            self.tree = Some(Huffman::read(&mut streams)?);
        }
        let tree = self.tree.as_ref().ok_or(Error::MissingTree)?;
        let mut out = buffer(size)?;
        if format == 0 {
            tree.expand(streams, size, &mut out, stop)?;
        } else {
            let jump = take(&mut streams, 6)?;
            let chunk = size.div_ceil(4);
            let last = size.checked_sub(3 * chunk).ok_or(Error::Literals)?;
            for pair in jump.chunks_exact(2) {
                let bytes = take(&mut streams, little(pair) as usize)?;
                tree.expand(bytes, chunk, &mut out, stop)?;
            }
            tree.expand(streams, last, &mut out, stop)?;
        }
        Ok(out)
    }

    fn modes(&mut self, input: &mut &[u8]) -> Result<()> {
        let modes = take(input, 1)?[0];
        if modes & 3 != 0 {
            return Err(Error::SequenceMode);
        }
        for (i, table) in self.tables.iter_mut().enumerate() {
            let (counts, log, max_log, max_symbol) =
                [(LITERALS, 6, 9, 35), (OFFSETS, 5, 8, 31), (MATCHES, 6, 9, 52)][i];
            match (modes >> (6 - 2 * i)) & 3 {
                0 => *table = Table::build(log, counts)?,
                1 => {
                    let symbol = take(input, 1)?[0] as usize;
                    if symbol > max_symbol {
                        return Err(Error::SequenceMode);
                    }
                    *table = Table::single(symbol)?;
                }
                2 => *table = Table::read(input, max_log, max_symbol)?,
                _ if table.cells.is_empty() => return Err(Error::MissingTable),
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn distance(&mut self, value: usize, no_literals: bool) -> Result<usize> {
        let [a, b, c] = self.recent;
        self.recent = match (value, no_literals) {
            (1, false) => [a, b, c],
            (2, false) | (1, true) => [b, a, c],
            (3, false) | (2, true) => [c, a, b],
            (3, true) if a > 1 => [a - 1, a, b],
            (4.., _) => [value - 3, a, b],
            _ => return Err(Error::Offset),
        };
        Ok(self.recent[0])
    }

    pub(super) fn decode(&mut self, mut input: &[u8], window: usize, history: &VecDeque<u8>,
        stop: &mut impl FnMut() -> bool) -> Result<Vec<u8>>
    {
        let limit = window.min(super::MAX_BLOCK);
        let literals = self.literals(&mut input, limit, stop)?;
        let mut unused = literals.as_slice();
        let count = match take(&mut input, 1)?[0] {
            0 if input.is_empty() => return Ok(literals),
            0 => return Err(Error::SequenceCount),
            n @ 1..=127 => n as usize,
            255 => little(take(&mut input, 2)?) as usize + 0x7f00,
            n => ((n as usize - 128) << 8) + take(&mut input, 1)?[0] as usize,
        };
        if count == 0 || count * 3 + unused.len() > limit {
            return Err(Error::SequenceCount);
        }
        self.modes(&mut input)?;
        let mut stream = Reverse::new(input)?;
        let mut ll = stream.read(self.tables[0].log)?;
        let mut of = stream.read(self.tables[1].log)?;
        let mut ml = stream.read(self.tables[2].log)?;
        let mut out = buffer(limit)?;
        for i in 0..count {
            if i % 256 == 0 && stop() {
                return Err(Error::Stopped);
            }
            let l = self.tables[0].cells[ll];
            let o = self.tables[1].cells[of];
            let m = self.tables[2].cells[ml];
            let offset = (1usize << o.symbol) + stream.read(o.symbol)?;
            let matched = match_length(m.symbol, &mut stream)?;
            let copied = literal_length(l.symbol, &mut stream)?;
            let distance = self.distance(offset, copied == 0)?;
            if out.len() + copied + matched > limit {
                return Err(Error::BlockSize);
            }
            out.extend_from_slice(take(&mut unused, copied)?);
            if distance >= window || distance > history.len() + out.len() {
                return Err(Error::Offset);
            }
            for j in 0..matched {
                if j % 4096 == 0 && stop() {
                    return Err(Error::Stopped);
                }
                let byte = if distance > out.len() {
                    history[history.len() + out.len() - distance]
                } else {
                    out[out.len() - distance]
                };
                out.push(byte);
            }
            if i + 1 < count {
                ll = l.advance(&mut stream)?;
                ml = m.advance(&mut stream)?;
                of = o.advance(&mut stream)?;
            }
        }
        stream.finish()?;
        if out.len() + unused.len() > limit {
            return Err(Error::BlockSize);
        }
        out.extend_from_slice(unused);
        Ok(out)
    }
}

fn literal_length(code: usize, stream: &mut Reverse<'_>) -> Result<usize> {
    let (base, n) = match code {
        0..=15 => (code, 0),
        16..=19 => (16 + 2 * (code - 16), 1),
        20..=21 => (24 + 4 * (code - 20), 2),
        22..=23 => (32 + 8 * (code - 22), 3),
        24 => (48, 4),
        _ => (1 << (code - 19), code - 19),
    };
    Ok(base + stream.read(n)?)
}

fn match_length(code: usize, stream: &mut Reverse<'_>) -> Result<usize> {
    let (base, n) = match code {
        0..=31 => (code, 0),
        32..=35 => (32 + 2 * (code - 32), 1),
        36..=37 => (40 + 4 * (code - 36), 2),
        38..=39 => (48 + 8 * (code - 38), 3),
        40..=41 => (64 + 16 * (code - 40), 4),
        42 => (96, 5),
        _ => (1 << (code - 36), code - 36),
    };
    Ok(3 + base + stream.read(n)?)
}
