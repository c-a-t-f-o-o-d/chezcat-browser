//! Symbols that open a CELT frame (Table 56, section 4.3.7.1).

use super::super::{Icdf, OpusError, RangeDecoder};
use super::FrameConfig;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostFilter {
    /// Pitch period in samples, 15 to 1022.
    pub period: u16,
    pub gain: f32,
    pub tapset: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FramePrefix {
    /// When set, nothing else is read and the frame is silent.
    pub silence: bool,
    pub post_filter: Option<PostFilter>,
    pub transient: bool,
    pub intra: bool,
}

const TAPSET: [u8; 3] = [2, 1, 0];

impl FramePrefix {
    /// Reads silence through the intra flag. `frame_bytes` is the size of the
    /// whole Opus frame, including any SILK part.
    pub fn decode(
        dec: &mut RangeDecoder<'_>,
        config: &FrameConfig,
        frame_bytes: usize,
    ) -> Result<Self, OpusError> {
        if frame_bytes > 1275 {
            return Err(OpusError::FrameTooLarge(frame_bytes));
        }
        let total = frame_bytes as u32 * 8;
        let mut out = Self::default();

        let tell = dec.tell();
        out.silence = tell >= total || (tell == 1 && dec.bit_logp(15)?);
        if out.silence {
            return Ok(out);
        }

        // The budget test uses the position before the silence flag.
        if config.start == 0 && tell + 16 <= total && dec.bit_logp(1)? {
            let octave = dec.uint(6)?;
            let period = (16 << octave) + dec.raw_bits(4 + octave)? - 1;
            let gain = 3.0 * (dec.raw_bits(3)? + 1) as f32 / 32.0;
            let mut tapset = 0;
            if dec.tell() + 2 <= total {
                if let Some(table) = Icdf::new(&TAPSET, 2) {
                    tapset = dec.icdf(table) as u8;
                }
            }
            out.post_filter = Some(PostFilter {
                period: period as u16,
                gain,
                tapset,
            });
        }

        if config.size.lm() > 0 && dec.tell() + 3 <= total {
            out.transient = dec.bit_logp(3)?;
        }
        if dec.tell() + 3 <= total {
            out.intra = dec.bit_logp(3)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Toc;
    use super::super::test_encoder::Encoder;
    use super::*;

    fn config(toc: u8) -> FrameConfig {
        FrameConfig::from_toc(Toc(toc)).unwrap()
    }

    fn decode(data: &[u8], toc: u8) -> FramePrefix {
        FramePrefix::decode(&mut RangeDecoder::new(data), &config(toc), data.len()).unwrap()
    }

    #[test]
    fn every_post_filter_octave_and_tapset() {
        for octave in 0..6u32 {
            for tapset in 0..3u32 {
                let fine = (1 << (4 + octave)) - 1;
                let mut e = Encoder::new();
                e.encode(0, 32767, 32768); // not silent
                e.encode(1, 2, 2); // post-filter on
                e.uint(octave, 6);
                e.raw(fine, 4 + octave);
                e.raw(5, 3);
                let (low, high) = [(0, 2), (2, 3), (3, 4)][tapset as usize];
                e.encode(low, high, 4);
                e.encode(7, 8, 8); // transient
                e.encode(0, 7, 8); // not intra
                let p = decode(&e.finish(32), 31 << 3);
                let f = p.post_filter.unwrap();
                assert_eq!(u32::from(f.period), (16 << octave) + fine - 1);
                assert_eq!((f.gain, u32::from(f.tapset)), (0.5625, tapset));
                assert_eq!((p.silence, p.transient, p.intra), (false, true, false));
            }
        }
    }

    #[test]
    fn silence_stops_parsing() {
        let mut e = Encoder::new();
        e.encode(32767, 32768, 32768);
        let p = decode(&e.finish(16), 31 << 3);
        assert_eq!(
            p,
            FramePrefix {
                silence: true,
                ..Default::default()
            }
        );
        assert!(decode(&[], 31 << 3).silence);
    }

    #[test]
    fn hybrid_and_shortest_frames_skip_fields() {
        let mut e = Encoder::new();
        e.encode(0, 32767, 32768);
        e.encode(0, 1, 2); // no post-filter
        e.encode(7, 8, 8); // intra, no transient flag for 2.5 ms
        let p = decode(&e.finish(16), 28 << 3);
        assert_eq!((p.post_filter, p.transient, p.intra), (None, false, true));

        // Hybrid reuses the range decoder after SILK. Simulate that earlier
        // consumption with a uniform symbol, without claiming to encode SILK.
        let mut e = Encoder::new();
        e.uint(2, 4);
        e.encode(7, 8, 8); // transient, no silence or post-filter fields
        e.encode(7, 8, 8); // intra
        let data = e.finish(16);
        let mut dec = RangeDecoder::new(&data);
        assert_eq!(dec.uint(4), Ok(2));
        let p = FramePrefix::decode(&mut dec, &config(13 << 3), data.len()).unwrap();
        assert_eq!(
            (p.silence, p.post_filter, p.transient, p.intra),
            (false, None, true, true)
        );
    }
}
