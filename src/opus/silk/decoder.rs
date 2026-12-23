//! The SILK part of one Opus frame (sections 4.2.2 to 4.2.8).

use super::super::{OpusError, RangeDecoder};
use super::indices::{Context, Indices, Previous};
use super::synthesis::Channel;
use super::tables::*;
use super::Rate;

/// Mid and side history and prediction weights for unmixing.
#[derive(Debug, Clone, Default)]
struct Stereo {
    weights: [i32; 2],
    mid: [f32; 2],
    side: f32,
}

/// Decoder state across Opus frames.
#[derive(Debug, Clone, Default)]
pub struct SilkDecoder {
    rate: Option<Rate>,
    /// Coded channels of the last frame.
    channels: usize,
    mid: Channel,
    side: Channel,
    stereo: Stereo,
}

/// Flags of one channel, bit `i` for SILK frame `i`.
#[derive(Clone, Copy, Default)]
struct Flags {
    active: usize,
    redundant: usize,
}

impl Flags {
    /// Header bits and LBRR flags of each channel (sections 4.2.3 and 4.2.4).
    fn decode(
        dec: &mut RangeDecoder<'_>,
        frames: usize,
        channels: usize,
    ) -> Result<[Self; 2], OpusError> {
        let mut flags = [Self::default(); 2];
        for f in &mut flags[..channels] {
            for i in 0..frames {
                f.active |= usize::from(dec.bit_logp(1)?) << i;
            }
            f.redundant = usize::from(dec.bit_logp(1)?);
        }
        if frames > 1 {
            for f in flags.iter_mut().filter(|f| f.redundant != 0) {
                f.redundant = 1 + dec.icdf(LBRR_FLAGS[frames - 2]);
            }
        }
        Ok(flags)
    }
}

/// Which audio in an Opus frame to reconstruct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Regular,
    /// The LBRR frames, which stand in for a lost previous Opus frame. What
    /// they do not cover is concealed.
    Redundant,
    /// The same, but what they do not cover is silent.
    RedundantOnly,
}

/// A side channel without its own LBRR frame.
#[derive(Clone, Copy)]
enum Side {
    Lost,
    Absent,
}

impl SilkDecoder {
    /// Decoder reset, required when the previous frame was CELT-only.
    /// It covers the stereo state (RFC 8251 section 3).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether an Opus frame that `dec` starts carries any LBRR frame.
    pub fn has_redundancy(
        dec: &mut RangeDecoder<'_>,
        milliseconds: usize,
        channels: usize,
    ) -> Result<bool, OpusError> {
        let flags = Flags::decode(dec, milliseconds.div_ceil(20), channels)?;
        Ok(flags.iter().any(|f| f.redundant != 0))
    }

    /// Decodes one layer of an Opus frame of 10, 20, 40 or 60 ms. The regular
    /// layer leaves `dec` after the last SILK symbol. Returns one signal per
    /// coded channel, one sample late as section 4.2.8 requires.
    ///
    /// A change of `rate` resets the decoder.
    pub fn decode(
        &mut self,
        dec: &mut RangeDecoder<'_>,
        rate: Rate,
        milliseconds: usize,
        channels: usize,
        layer: Layer,
    ) -> Result<Vec<Vec<f32>>, OpusError> {
        if !matches!(milliseconds, 10 | 20 | 40 | 60) || !(1..=2).contains(&channels) {
            return Err(OpusError::CoderParameter);
        }
        if self.rate != Some(rate) {
            self.reset();
            self.rate = Some(rate);
        }
        if channels == 2 && self.channels != 2 {
            self.side = Channel::default();
            self.stereo.weights = [0; 2];
            self.stereo.side = 0.0;
        }
        self.channels = channels;
        let subframes = if milliseconds == 10 { 2 } else { 4 };
        let frames = milliseconds.div_ceil(20);

        let flags = Flags::decode(dec, frames, channels)?;
        let mut output = vec![Vec::new(); channels];
        let mut previous = [Previous::None; 2];
        for i in 0..frames {
            let coded = |c: usize, i: usize| flags[c].redundant >> i & 1 == 1;
            let mut weights = self.stereo.weights;
            let mut side = Side::Lost;
            let mut signals = [None, None];
            let states = [&mut self.mid, &mut self.side];
            for (c, state) in states.into_iter().enumerate().take(channels) {
                if !coded(c, i) {
                    previous[c] = Previous::None;
                    continue;
                }
                if c == 0 && channels == 2 {
                    weights = decode_weights(dec);
                    if !coded(1, i) && dec.icdf(MID_ONLY) == 1 {
                        side = Side::Absent;
                    }
                }
                let context = Context {
                    rate,
                    subframes,
                    active: true,
                    previous: previous[c],
                    ltp_scale: i == 0 || !coded(c, i - 1),
                };
                let indices = Indices::decode(dec, &context);
                previous[c] = indices.previous();
                if layer != Layer::Regular {
                    signals[c] = Some(state.synthesize(rate, subframes, &indices));
                }
            }
            if layer != Layer::Regular {
                let n = 5 * subframes * rate.khz();
                let replace = |state: &mut Channel| match layer {
                    Layer::RedundantOnly => vec![0.0; n],
                    _ => state.conceal(rate, n),
                };
                let [mid, coded_side] = signals;
                let mid = mid.unwrap_or_else(|| replace(&mut self.mid));
                if channels == 2 {
                    let side = match (coded_side, side) {
                        (Some(x), _) => x,
                        (None, Side::Lost) => replace(&mut self.side),
                        (None, Side::Absent) => {
                            self.side = Channel::default();
                            vec![0.0; n]
                        }
                    };
                    self.stereo.unmix(rate, weights, &mid, &side, &mut output);
                } else {
                    self.stereo.delay(&mid, &mut output[0]);
                }
            }
        }
        if layer != Layer::Regular {
            return Ok(output);
        }

        let mut previous = [Previous::None; 2];
        for i in 0..frames {
            let mut weights = [0; 2];
            let mut mid_only = false;
            if channels == 2 {
                weights = decode_weights(dec);
                mid_only = flags[1].active >> i & 1 == 0 && dec.icdf(MID_ONLY) == 1;
            }
            let mut signals = [Vec::new(), Vec::new()];
            for (c, state) in [&mut self.mid, &mut self.side]
                .into_iter()
                .enumerate()
                .take(channels)
            {
                if c == 1 && mid_only {
                    *state = Channel::default();
                    previous[c] = Previous::None;
                    signals[c] = vec![0.0; signals[0].len()];
                    continue;
                }
                let context = Context {
                    rate,
                    subframes,
                    active: flags[c].active >> i & 1 == 1,
                    previous: previous[c],
                    ltp_scale: i == 0,
                };
                let indices = Indices::decode(dec, &context);
                previous[c] = indices.previous();
                signals[c] = state.synthesize(rate, subframes, &indices);
            }
            let [mid, side] = signals;
            if channels == 2 {
                self.stereo.unmix(rate, weights, &mid, &side, &mut output);
            } else {
                self.stereo.delay(&mid, &mut output[0]);
            }
        }
        Ok(output)
    }
}

impl SilkDecoder {
    /// Continues the signal over a gap of `samples` at 48 kHz, a multiple of
    /// 120. Returns `None` if nothing was decoded since the last reset.
    pub fn conceal(&mut self, samples: usize) -> Option<(Rate, Vec<Vec<f32>>)> {
        let rate = self.rate?;
        let n = samples * rate.khz() / 48;
        let mid = self.mid.conceal(rate, n);
        let mut output = vec![Vec::new(); self.channels];
        if self.channels == 2 {
            let side = self.side.conceal(rate, n);
            let weights = self.stereo.weights;
            self.stereo.unmix(rate, weights, &mid, &side, &mut output);
        } else {
            self.stereo.delay(&mid, &mut output[0]);
        }
        Some((rate, output))
    }
}

/// Prediction weights, Q13 (section 4.2.7.1).
fn decode_weights(dec: &mut RangeDecoder<'_>) -> [i32; 2] {
    let n = dec.icdf(STEREO_STAGE1);
    let mut part = |high: usize| {
        let i = dec.icdf(THIRDS) + 3 * high;
        let j = dec.icdf(FIFTHS) as i32;
        let (a, b) = (STEREO_WEIGHTS[i], STEREO_WEIGHTS[i + 1]);
        a + (((b - a) * 6554) >> 16) * (2 * j + 1)
    };
    let w0 = part(n / 5);
    let w1 = part(n % 5);
    [w0 - w1, w1]
}

impl Stereo {
    fn delay(&mut self, mid: &[f32], out: &mut Vec<f32>) {
        for &m in mid {
            out.push(self.mid[1]);
            self.mid = [self.mid[1], m];
        }
    }

    /// Mid and side to left and right (section 4.2.8).
    fn unmix(
        &mut self,
        rate: Rate,
        weights: [i32; 2],
        mid: &[f32],
        side: &[f32],
        out: &mut [Vec<f32>],
    ) {
        let ramp = 8 * rate.khz();
        for (i, (&m, &s)) in mid.iter().zip(side).enumerate() {
            let t = i.min(ramp) as f32 / ramp as f32;
            let [w0, w1] = [0, 1].map(|k| {
                let old = self.weights[k] as f32;
                (old + t * (weights[k] as f32 - old)) / 8192.0
            });
            let [m2, m1] = self.mid;
            let low = (m2 + 2.0 * m1 + m) / 4.0;
            let difference = w1 * m1 + self.side + w0 * low;
            out[0].push((m1 + difference).clamp(-1.0, 1.0));
            out[1].push((m1 - difference).clamp(-1.0, 1.0));
            self.mid = [m1, m];
            self.side = s;
        }
        self.weights = weights;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbitrary_data_decodes_to_bounded_output() {
        let mut state = 7u32;
        let mut decoder = SilkDecoder::default();
        for round in 0..3000usize {
            let data: Vec<u8> = (0..round % 200)
                .map(|_| {
                    state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
                    (state >> 24) as u8
                })
                .collect();
            let rate = [Rate::Nb, Rate::Mb, Rate::Wb][round / 40 % 3];
            let ms = [10, 20, 40, 60][round / 3 % 4];
            let channels = 1 + round / 7 % 2;
            let layer = [Layer::Regular, Layer::Redundant][usize::from(round % 5 == 4)];
            let mut dec = RangeDecoder::new(&data);
            let out = decoder.decode(&mut dec, rate, ms, channels, layer).unwrap();
            assert_eq!(out.len(), channels);
            for signal in out {
                assert_eq!(signal.len(), ms * rate.khz());
                assert!(signal.iter().all(|x| x.abs() <= 1.0));
            }
        }
        let mut dec = RangeDecoder::new(&[]);
        assert!(decoder
            .decode(&mut dec, Rate::Nb, 30, 1, Layer::Regular)
            .is_err());
        assert!(decoder
            .decode(&mut dec, Rate::Nb, 20, 3, Layer::Regular)
            .is_err());
    }

    #[test]
    fn redundant_frame_matches_a_regular_frame_with_the_same_symbols() {
        // In a 20 ms mono frame the header is two bits, activity then LBRR,
        // both 1 here. The LBRR frame that follows has the syntax of an active
        // regular frame, so both kinds must give the same audio.
        for seed in 0..40u32 {
            let mut data = vec![0xc0 | (seed as u8 & 63)];
            data.extend((0..150u32).map(|i| (i * (2 * seed + 77) + seed * seed) as u8));
            let mut a = SilkDecoder::default();
            let mut dec = RangeDecoder::new(&data);
            let got = a
                .decode(&mut dec, Rate::Wb, 20, 1, Layer::Redundant)
                .unwrap();

            let mut dec = RangeDecoder::new(&data);
            assert!(dec.bit_logp(1).unwrap() && dec.bit_logp(1).unwrap());
            let context = Context {
                rate: Rate::Wb,
                subframes: 4,
                active: true,
                previous: Previous::None,
                ltp_scale: true,
            };
            let indices = Indices::decode(&mut dec, &context);
            let want = Channel::default().synthesize(Rate::Wb, 4, &indices);
            assert_eq!(got[0][0], 0.0);
            assert_eq!(got[0][1..], want[..319]);
        }
    }

    #[test]
    fn unmixing_restores_left_and_right() {
        // With zero weights, left and right are mid plus and minus side, one
        // sample late.
        let mut s = Stereo::default();
        let mut out = vec![Vec::new(), Vec::new()];
        let mid: Vec<f32> = (0..160).map(|i| (i as f32 * 0.1).sin() * 0.4).collect();
        let side: Vec<f32> = (0..160).map(|i| (i as f32 * 0.3).cos() * 0.4).collect();
        s.unmix(Rate::Nb, [0, 0], &mid, &side, &mut out);
        for i in 1..160 {
            assert!((out[0][i] - (mid[i - 1] + side[i - 1])).abs() < 1e-6);
            assert!((out[1][i] - (mid[i - 1] - side[i - 1])).abs() < 1e-6);
        }
    }
}
