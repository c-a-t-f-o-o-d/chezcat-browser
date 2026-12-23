//! Packet framing: RFC 6716 section 3 and appendix B.
//! Parsing borrows from the input and allocates nothing for a single stream.

use super::OpusError;

const MAX_FRAME_BYTES: usize = 1275;
/// 120 ms of 2.5 ms frames.
const MAX_FRAMES: usize = 48;
/// 120 ms at 48 kHz.
const MAX_PACKET_SAMPLES: u32 = 5760;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Silk,
    Hybrid,
    Celt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bandwidth {
    Narrow,
    Medium,
    Wide,
    SuperWide,
    Full,
}

/// The table-of-contents byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toc(pub u8);

impl Toc {
    pub fn config(self) -> u8 {
        self.0 >> 3
    }

    pub fn is_stereo(self) -> bool {
        self.0 & 4 != 0
    }

    pub fn frame_count_code(self) -> u8 {
        self.0 & 3
    }

    pub fn mode(self) -> Mode {
        match self.config() {
            0..=11 => Mode::Silk,
            12..=15 => Mode::Hybrid,
            _ => Mode::Celt,
        }
    }

    pub fn bandwidth(self) -> Bandwidth {
        match self.config() {
            0..=3 | 16..=19 => Bandwidth::Narrow,
            4..=7 => Bandwidth::Medium,
            8..=11 | 20..=23 => Bandwidth::Wide,
            12..=13 | 24..=27 => Bandwidth::SuperWide,
            _ => Bandwidth::Full,
        }
    }

    /// Duration of each frame in samples per channel at 48 kHz.
    pub fn frame_samples(self) -> u32 {
        let c = usize::from(self.config());
        match self.mode() {
            Mode::Silk => [480, 960, 1920, 2880][c % 4],
            Mode::Hybrid => [480, 960][c % 2],
            Mode::Celt => [120, 240, 480, 960][c % 4],
        }
    }
}

/// One stream's packet, split into compressed frames. An empty frame marks
/// discontinuous transmission or a lost frame.
#[derive(Debug, Clone, Copy)]
pub struct Packet<'a> {
    pub toc: Toc,
    frames: [&'a [u8]; MAX_FRAMES],
    count: usize,
}

impl<'a> Packet<'a> {
    /// Parses a packet with ordinary (undelimited) framing.
    pub fn parse(data: &'a [u8]) -> Result<Self, OpusError> {
        parse(data, false).map(|(packet, _)| packet)
    }

    /// Parses a self-delimited packet and returns the bytes that follow it.
    pub fn parse_self_delimited(data: &'a [u8]) -> Result<(Self, &'a [u8]), OpusError> {
        parse(data, true)
    }

    pub fn frames(&self) -> &[&'a [u8]] {
        &self.frames[..self.count]
    }

    /// Samples per channel at 48 kHz.
    pub fn samples(&self) -> u32 {
        // `count` is at most 48, so this cannot overflow.
        self.toc.frame_samples() * self.count as u32
    }
}

/// Splits a multistream packet: all streams but the last are self-delimited,
/// and every stream must have the same duration.
pub fn split_multistream(data: &[u8], streams: u8) -> Result<Vec<Packet<'_>>, OpusError> {
    if streams == 0 {
        return Err(OpusError::StreamCount {
            streams,
            coupled: 0,
        });
    }
    let mut rest = data;
    let mut packets: Vec<Packet<'_>> = Vec::with_capacity(usize::from(streams));
    for i in 0..streams {
        let (packet, tail) = parse(rest, i + 1 < streams)?;
        if packets
            .first()
            .is_some_and(|p| p.samples() != packet.samples())
        {
            return Err(OpusError::StreamDuration);
        }
        packets.push(packet);
        rest = tail;
    }
    Ok(packets)
}

fn byte(data: &mut &[u8]) -> Result<u8, OpusError> {
    let (&first, rest) = data.split_first().ok_or(OpusError::Truncated)?;
    *data = rest;
    Ok(first)
}

/// One or two byte frame length (section 3.2.1). The maximum is 1275.
fn length(data: &mut &[u8]) -> Result<usize, OpusError> {
    let first = usize::from(byte(data)?);
    if first < 252 {
        Ok(first)
    } else {
        Ok(first + 4 * usize::from(byte(data)?))
    }
}

fn parse(mut data: &[u8], delimited: bool) -> Result<(Packet<'_>, &[u8]), OpusError> {
    let toc = Toc(byte(&mut data).map_err(|_| OpusError::EmptyPacket)?);
    let mut lengths = [0usize; MAX_FRAMES];
    let mut padding = 0usize;
    let (count, vbr) = match toc.frame_count_code() {
        0 => (1, false),
        1 => (2, false),
        2 => (2, true),
        _ => {
            let info = byte(&mut data)?;
            let count = info & 0x3f;
            if count == 0 || toc.frame_samples() * u32::from(count) > MAX_PACKET_SAMPLES {
                return Err(OpusError::FrameCount(count));
            }
            if info & 0x40 != 0 {
                loop {
                    let n = byte(&mut data)?;
                    let add = if n == 255 { 254 } else { usize::from(n) };
                    padding = padding.checked_add(add).ok_or(OpusError::Padding)?;
                    if n != 255 {
                        break;
                    }
                }
            }
            (usize::from(count), info & 0x80 != 0)
        }
    };

    // VBR codes every length but the last.
    if vbr {
        for len in &mut lengths[..count - 1] {
            *len = length(&mut data)?;
        }
    }
    // Self-delimiting framing adds one more: the last (VBR) or shared (CBR) length.
    let extra = if delimited {
        Some(length(&mut data)?)
    } else {
        None
    };

    let available = data.len().checked_sub(padding).ok_or(OpusError::Padding)?;
    if vbr {
        let used: usize = lengths[..count - 1].iter().sum();
        lengths[count - 1] = match extra {
            Some(n) => n,
            None => available.checked_sub(used).ok_or(OpusError::FrameLength)?,
        };
    } else {
        let each = match extra {
            Some(n) => n,
            None if available % count == 0 => available / count,
            None => return Err(OpusError::FrameLength),
        };
        lengths[..count].fill(each);
    }

    let empty: &[u8] = &[];
    let mut frames = [empty; MAX_FRAMES];
    for (frame, &len) in frames.iter_mut().zip(&lengths[..count]) {
        if len > MAX_FRAME_BYTES {
            return Err(OpusError::FrameTooLarge(len));
        }
        if len > data.len() {
            return Err(OpusError::FrameLength);
        }
        (*frame, data) = data.split_at(len);
    }
    if padding > data.len() {
        return Err(OpusError::Padding);
    }
    let rest = &data[padding..];
    debug_assert!(delimited || rest.is_empty());
    Ok((Packet { toc, frames, count }, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens(p: &Packet<'_>) -> Vec<usize> {
        p.frames().iter().map(|f| f.len()).collect()
    }

    #[test]
    fn toc_table() {
        let toc = |config: u8| Toc(config << 3);
        assert_eq!((toc(3).mode(), toc(3).frame_samples()), (Mode::Silk, 2880));
        assert_eq!(
            (toc(13).mode(), toc(13).frame_samples()),
            (Mode::Hybrid, 960)
        );
        assert_eq!((toc(16).mode(), toc(16).frame_samples()), (Mode::Celt, 120));
        assert_eq!(toc(31).bandwidth(), Bandwidth::Full);
        assert_eq!(toc(20).bandwidth(), Bandwidth::Wide);
        assert!(Toc(4).is_stereo());
    }

    #[test]
    fn codes_zero_to_two() {
        assert_eq!(lens(&Packet::parse(&[0, 1, 2, 3]).unwrap()), [3]);
        assert_eq!(lens(&Packet::parse(&[0]).unwrap()), [0]);
        assert_eq!(lens(&Packet::parse(&[1, 1, 2, 3, 4]).unwrap()), [2, 2]);
        let p = Packet::parse(&[2, 1, 9, 8, 7]).unwrap();
        assert_eq!(p.frames(), [&[9][..], &[8, 7][..]]);
        assert!(Packet::parse(&[1, 1]).is_err());
        assert!(Packet::parse(&[2, 5, 1]).is_err());
    }

    #[test]
    fn two_byte_lengths_and_size_limit() {
        let mut v = vec![2, 252, 0];
        v.extend([0; 253]);
        assert_eq!(lens(&Packet::parse(&v).unwrap()), [252, 1]);
        let mut big = vec![0; 1276];
        assert_eq!(lens(&Packet::parse(&big).unwrap()), [1275]);
        big.push(0);
        assert_eq!(
            Packet::parse(&big).unwrap_err(),
            OpusError::FrameTooLarge(1276)
        );
    }

    #[test]
    fn code_three_cbr_vbr_and_padding() {
        let p = Packet::parse(&[3, 3, 1, 2, 3]).unwrap();
        assert_eq!((lens(&p), p.samples()), (vec![1, 1, 1], 1440));
        let p = Packet::parse(&[3, 0x83, 1, 2, 10, 20, 21, 30]).unwrap();
        assert_eq!(lens(&p), [1, 2, 1]);
        let p = Packet::parse(&[3, 0x41, 2, 7, 0, 0]).unwrap();
        assert_eq!(p.frames(), [&[7][..]]);
        let mut long = vec![3, 0x41, 255, 1, 7];
        long.extend([0; 255]);
        assert_eq!(lens(&Packet::parse(&long).unwrap()), [1]);
    }

    #[test]
    fn code_three_errors() {
        assert_eq!(
            Packet::parse(&[3, 0]).unwrap_err(),
            OpusError::FrameCount(0)
        );
        // Seven 20 ms frames exceed 120 ms.
        assert_eq!(
            Packet::parse(&[0x0b, 7]).unwrap_err(),
            OpusError::FrameCount(7)
        );
        assert_eq!(
            Packet::parse(&[3, 2, 1]).unwrap_err(),
            OpusError::FrameLength
        );
        assert_eq!(
            Packet::parse(&[3, 0x41, 5, 0]).unwrap_err(),
            OpusError::Padding
        );
        assert_eq!(Packet::parse(&[]).unwrap_err(), OpusError::EmptyPacket);
    }

    #[test]
    fn self_delimited_every_code() {
        let cases: [(&[u8], &[usize]); 6] = [
            (&[0, 1, 5], &[1]),
            (&[1, 1, 5, 6], &[1, 1]),
            (&[2, 1, 2, 5, 6, 7], &[1, 2]),
            (&[3, 2, 1, 5, 6], &[1, 1]),
            (&[3, 0x82, 1, 2, 5, 6, 7], &[1, 2]),
            (&[3, 0x41, 1, 1, 5, 0], &[1]),
        ];
        for (bytes, expected) in cases {
            let mut v = bytes.to_vec();
            v.push(0xee);
            let (p, rest) = Packet::parse_self_delimited(&v).unwrap();
            assert_eq!(lens(&p), expected, "{bytes:?}");
            assert_eq!(rest, [0xee], "{bytes:?}");
        }
    }

    #[test]
    fn multistream() {
        let data = [0, 1, 5, 0, 6, 7];
        let p = split_multistream(&data, 2).unwrap();
        assert_eq!(p[1].frames(), [&[6, 7][..]]);
        assert_eq!(
            split_multistream(&[0, 0, 0x08], 2).unwrap_err(),
            OpusError::StreamDuration
        );
        assert!(split_multistream(&data, 0).is_err());
    }

    #[test]
    fn arbitrary_input_never_panics() {
        // Deterministic xorshift input, biased towards short packets.
        let mut x = 0x9e37_79b9u32;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for _ in 0..200_000 {
            let n = next() as usize % 40;
            let data: Vec<u8> = (0..n).map(|_| next() as u8).collect();
            for delimited in [false, true] {
                if let Ok((p, rest)) = parse(&data, delimited) {
                    assert!(p.samples() <= MAX_PACKET_SAMPLES);
                    let used: usize = p.frames().iter().map(|f| f.len()).sum();
                    assert!(used + rest.len() < data.len());
                }
            }
            let _ = split_multistream(&data, next() as u8);
            let mut head = b"OpusHead".to_vec();
            head.extend(&data);
            let _ = super::super::OpusHead::parse(&head);
        }
    }

    #[test]
    fn toc_all_256_values() {
        // RFC 6716, Table 2. Durations use the 48 kHz sample clock.
        for c in 0..=31 {
            for low in 0..=7 {
                let t = Toc(c << 3 | low);
                let dur = [
                    480, 960, 1920, 2880, 480, 960, 1920, 2880, 480, 960, 1920, 2880, 480, 960,
                    480, 960, 120, 240, 480, 960, 120, 240, 480, 960, 120, 240, 480, 960, 120, 240,
                    480, 960,
                ][c as usize];
                let band = match c {
                    0..=3 | 16..=19 => Bandwidth::Narrow,
                    4..=7 => Bandwidth::Medium,
                    8..=11 | 20..=23 => Bandwidth::Wide,
                    12..=13 | 24..=27 => Bandwidth::SuperWide,
                    _ => Bandwidth::Full,
                };
                let mode = if c <= 11 {
                    Mode::Silk
                } else if c < 16 {
                    Mode::Hybrid
                } else {
                    Mode::Celt
                };
                assert_eq!(
                    (
                        t.frame_samples(),
                        t.bandwidth(),
                        t.mode(),
                        t.is_stereo(),
                        t.frame_count_code()
                    ),
                    (dur, band, mode, low >= 4, low % 4)
                );
            }
        }
    }

    #[test]
    fn accepts_48_short_frames_but_not_49() {
        let p = Packet::parse(&[0x83, 48]).unwrap();
        assert_eq!(p.samples(), 5760);
        assert_eq!(p.frames().len(), 48);
        assert!(Packet::parse(&[0x83, 49]).is_err());
    }

    #[test]
    fn multistream_equal_duration_different_frame_counts() {
        let bytes = [8, 1, 11, 1, 22, 33];
        let p = split_multistream(&bytes, 2).unwrap();
        assert_eq!(p[0].frames(), [&[11][..]]);
        assert_eq!(p[1].frames(), [&[22][..], &[33][..]]);
        assert_eq!(p[0].samples(), 960);
        assert_eq!(p[1].samples(), 960);
    }

    #[test]
    fn self_delimited_max_vbr_frame_with_padding_and_tail() {
        let mut v = vec![3, 0xc2, 255, 0, 255, 255, 1];
        v.extend([13; 1275]);
        v.push(14);
        v.extend([0; 254]);
        v.extend([8, 42]);
        let (p, rest) = Packet::parse_self_delimited(&v).unwrap();
        assert_eq!(p.frames()[0], &[13; 1275]);
        assert_eq!(p.frames()[1], &[14]);
        assert_eq!(rest, [8, 42]);
    }
}
