#![allow(dead_code)] // Not connected to the HTTP connection yet.

#[path = "zstandard_block.rs"]
mod block;
#[path = "zstandard_checksum.rs"]
mod checksum;
#[path = "zstandard_entropy.rs"]
mod entropy;

use std::collections::VecDeque;

pub const MAX_WINDOW: usize = 8 * 1024 * 1024;
const MAX_BLOCK: usize = 128 * 1024;
const MAGIC: u32 = 0xfd2fb528;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    Magic, Reserved, Dictionary, Window, Allocation, Truncated, BlockType, BlockSize,
    ContentSize, Checksum, Literals, SequenceCount, SequenceMode, Offset,
    MissingTree, MissingTable, Huffman, Distribution, Bitstream, Stopped, Output, Closed,
}

pub type Result<T> = std::result::Result<T, Error>;

fn buffer<T>(size: usize) -> Result<Vec<T>> {
    let mut result = Vec::new();
    result.try_reserve_exact(size).map_err(|_| Error::Allocation)?;
    Ok(result)
}

fn little(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |n, &b| (n << 8) | u64::from(b))
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (part, rest) = input.split_at_checked(n).ok_or(Error::Truncated)?;
    *input = rest;
    Ok(part)
}

#[derive(Default)]
struct Frame {
    window: usize,
    expected: Option<u64>,
    produced: u64,
    checksum: Option<checksum::Checksum>,
    history: VecDeque<u8>,
    context: block::Context,
    compressed: Vec<u8>,
    last: bool,
}

fn header_size(tag: u8) -> usize {
    let single = tag & 32 != 0;
    let dictionary = [0, 1, 2, 4][(tag & 3) as usize];
    let content = [usize::from(single), 2, 4, 8][(tag >> 6) as usize];
    1 + usize::from(!single) + dictionary + content
}

impl Frame {
    fn parse(mut bytes: &[u8]) -> Result<Self> {
        let tag = take(&mut bytes, 1)?[0];
        if tag & 8 != 0 {
            return Err(Error::Reserved);
        }
        let single = tag & 32 != 0;
        let descriptor = if single { 0 } else { take(&mut bytes, 1)?[0] };
        // Without a dictionary source, decline any explicit ID field.
        if tag & 3 != 0 {
            return Err(Error::Dictionary);
        }
        let expected = match bytes.len() {
            0 => None,
            2 => Some(little(bytes) + 256),
            _ => Some(little(bytes)),
        };
        let size = if single {
            expected.ok_or(Error::ContentSize)?
        } else {
            let base = 1u64 << (10 + (descriptor >> 3));
            base + (base / 8) * u64::from(descriptor & 7)
        };
        if size > MAX_WINDOW as u64 {
            return Err(Error::Window);
        }
        Ok(Self {
            window: size as usize, expected,
            checksum: (tag & 4 != 0).then(checksum::Checksum::default),
            ..Self::default()
        })
    }

    fn deliver(&mut self, bytes: &[u8], output: &mut impl FnMut(&[u8]) -> Result<()>,
        stop: &mut impl FnMut() -> bool) -> Result<()>
    {
        for chunk in bytes.chunks(4096) {
            if stop() {
                return Err(Error::Stopped);
            }
            let next = self.produced.checked_add(chunk.len() as u64).ok_or(Error::ContentSize)?;
            if self.expected.is_some_and(|size| next > size) {
                return Err(Error::ContentSize);
            }
            let discard = (self.history.len() + chunk.len()).saturating_sub(self.window);
            self.history.drain(..discard);
            if self.history.capacity() < self.history.len() + chunk.len() {
                let target = (self.history.capacity() * 2).max(self.history.len() + chunk.len());
                self.history.try_reserve_exact(target.min(self.window) - self.history.len())
                    .map_err(|_| Error::Allocation)?;
            }
            self.history.extend(chunk);
            if let Some(sum) = &mut self.checksum {
                sum.update(chunk);
            }
            output(chunk)?;
            self.produced = next;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Magic,
    SkipSize,
    Skip(usize),
    Descriptor,
    Header(usize),
    Block,
    Raw(usize),
    Run(usize),
    Compressed(usize),
    Checksum,
    Closed,
}

/// Feed encoded bytes in order. A synchronous sink supplies backpressure.
/// Previously delivered bytes cannot be retracted if a later frame check fails.
#[derive(Default)]
pub struct Decoder {
    stage: Stage,
    header: [u8; 14],
    used: usize,
    complete: bool,
    frame: Frame,
}

impl Decoder {
    pub fn push(&mut self, mut input: &[u8], mut output: impl FnMut(&[u8]) -> Result<()>,
        mut stop: impl FnMut() -> bool) -> Result<()>
    {
        let result = self.consume(&mut input, &mut output, &mut stop);
        if result.is_err() {
            self.close();
        }
        result
    }

    pub fn finish(&mut self) -> Result<()> {
        let result = match self.stage {
            Stage::Closed => Err(Error::Closed),
            Stage::Magic if self.used == 0 && self.complete => Ok(()),
            _ => Err(Error::Truncated),
        };
        self.close();
        result
    }

    fn close(&mut self) {
        self.frame = Frame::default();
        self.stage = Stage::Closed;
    }

    fn complete_frame(&mut self) {
        self.frame = Frame::default();
        self.stage = Stage::Magic;
        self.complete = true;
    }

    fn end_block(&mut self) -> Result<()> {
        if !self.frame.last {
            self.stage = Stage::Block;
        } else if self.frame.expected.is_some_and(|n| n != self.frame.produced) {
            return Err(Error::ContentSize);
        } else if self.frame.checksum.is_some() {
            self.stage = Stage::Checksum;
        } else {
            self.complete_frame();
        }
        Ok(())
    }

    fn consume(&mut self, input: &mut &[u8], output: &mut impl FnMut(&[u8]) -> Result<()>,
        stop: &mut impl FnMut() -> bool) -> Result<()>
    {
        use Stage::*;
        if self.stage == Closed {
            return Err(Error::Closed);
        }
        loop {
            if stop() {
                return Err(Error::Stopped);
            }
            if input.is_empty() {
                return Ok(());
            }
            let needed = match self.stage {
                Magic | SkipSize | Checksum => 4,
                Descriptor => 1,
                Header(size) => size,
                Block => 3,
                Skip(left) => {
                    let n = left.min(input.len());
                    take(input, n)?;
                    if n == left {
                        self.complete_frame();
                    } else {
                        self.stage = Skip(left - n);
                    }
                    continue;
                }
                Raw(left) => {
                    let n = left.min(input.len());
                    self.frame.deliver(take(input, n)?, output, stop)?;
                    if n == left {
                        self.end_block()?;
                    } else {
                        self.stage = Raw(left - n);
                    }
                    continue;
                }
                Run(len) => {
                    let byte = take(input, 1)?[0];
                    let chunk = [byte; 4096];
                    let mut left = len;
                    while left != 0 {
                        let n = left.min(chunk.len());
                        self.frame.deliver(&chunk[..n], output, stop)?;
                        left -= n;
                    }
                    self.end_block()?;
                    continue;
                }
                Compressed(left) => {
                    let n = left.min(input.len());
                    let frame = &mut self.frame;
                    frame.compressed.extend_from_slice(take(input, n)?);
                    if n == left {
                        let decoded = frame.context.decode(&frame.compressed, frame.window,
                            &frame.history, stop)?;
                        frame.deliver(&decoded, output, stop)?;
                        self.end_block()?;
                    } else {
                        self.stage = Compressed(left - n);
                    }
                    continue;
                }
                Closed => return Err(Error::Closed),
            };

            let n = (needed - self.used).min(input.len());
            self.header[self.used..self.used + n].copy_from_slice(take(input, n)?);
            self.used += n;
            if self.used != needed {
                return Ok(());
            }
            self.used = 0;
            let bytes = &self.header[..needed];
            match self.stage {
                Magic => self.stage = match little(bytes) as u32 {
                    MAGIC => Descriptor,
                    0x184d2a50..=0x184d2a5f => SkipSize,
                    _ => return Err(Error::Magic),
                },
                SkipSize => {
                    let n = little(bytes) as usize;
                    if n == 0 {
                        self.complete_frame();
                    } else {
                        self.stage = Skip(n);
                    }
                }
                Descriptor => {
                    self.used = 1;
                    self.stage = Header(header_size(bytes[0]));
                }
                Header(_) => {
                    self.frame = Frame::parse(bytes)?;
                    self.stage = Block;
                }
                Block => {
                    let header = little(bytes) as usize;
                    self.frame.last = header & 1 != 0;
                    let len = header >> 3;
                    let limit = self.frame.window.min(MAX_BLOCK);
                    if len > limit {
                        return Err(Error::BlockSize);
                    }
                    match (header >> 1) & 3 {
                        0 if len == 0 => self.end_block()?,
                        0 => self.stage = Raw(len),
                        1 if limit == 0 => return Err(Error::BlockSize),
                        1 => self.stage = Run(len),
                        2 if len == 0 => return Err(Error::BlockSize),
                        2 => {
                            self.frame.compressed = buffer(len)?;
                            self.stage = Compressed(len);
                        }
                        _ => return Err(Error::BlockType),
                    }
                }
                Checksum => {
                    let hash = self.frame.checksum.as_ref().ok_or(Error::Checksum)?;
                    if hash.low() != little(bytes) as u32 {
                        return Err(Error::Checksum);
                    }
                    self.complete_frame();
                }
                _ => return Err(Error::Closed),
            }
        }
    }
}

#[cfg(test)]
#[path = "zstandard_tests.rs"]
mod tests;
