//! Band energy: coarse values (section 4.3.2.1), refinement (section 4.3.2.2)
//! and denormalization (section 4.3.6). Energies are log2 amplitudes with the
//! mean of each band removed. Bit counts come from the allocator.

use super::super::{Icdf, OpusError, RangeDecoder};
use super::tables::{BAND_EDGES, COARSE, MEANS};
use super::{FrameConfig, BANDS};

pub type Energy = [[f32; BANDS]; 2];

/// Inter-frame and inter-band prediction by frame size, out of 32768.
const PREDICTION: [(f32, f32); 4] = [
    (29440.0, 30147.0),
    (26112.0, 22282.0),
    (21248.0, 12124.0),
    (16384.0, 6554.0),
];
const INTRA: (f32, f32) = (0.0, 4915.0);

const MAX_FINE_BITS: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Priority {
    #[default]
    First,
    Second,
}

impl Priority {
    pub fn from_second(second: bool) -> Self {
        if second {
            Self::Second
        } else {
            Self::First
        }
    }
}

fn check_counts(config: &FrameConfig, bits: &[u8; BANDS]) -> Result<(), OpusError> {
    if bits[config.coded_bands()]
        .iter()
        .any(|&n| n > MAX_FINE_BITS)
    {
        return Err(OpusError::CoderParameter);
    }
    Ok(())
}

/// First refinement pass: `bits[band]` raw bits for each channel.
pub fn decode_fine_energy(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    bits: &[u8; BANDS],
) -> Result<[[f32; BANDS]; 2], OpusError> {
    check_counts(config, bits)?;
    let mut offsets = [[0.0; BANDS]; 2];
    for band in config.coded_bands() {
        let b = bits[band];
        if b == 0 {
            continue;
        }
        for channel in offsets.iter_mut().take(config.channels) {
            let f = dec.raw_bits(u32::from(b))?;
            channel[band] = (f as f32 + 0.5) / f32::from(1u16 << b) - 0.5;
        }
    }
    Ok(offsets)
}

/// Spends `bits_left` whole bits on one more bit per band and channel,
/// priority `First` bands before `Second`.
pub fn decode_final_energy(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    bits: &[u8; BANDS],
    priority: &[Priority; BANDS],
    mut bits_left: u32,
    offsets: &mut [[f32; BANDS]; 2],
) -> Result<(), OpusError> {
    check_counts(config, bits)?;
    for pass in [Priority::First, Priority::Second] {
        for band in config.coded_bands() {
            if bits_left < config.channels as u32 {
                return Ok(());
            }
            if bits[band] >= MAX_FINE_BITS || priority[band] != pass {
                continue;
            }
            for channel in offsets.iter_mut().take(config.channels) {
                let f = dec.raw_bits(1)?;
                channel[band] += (f as f32 - 0.5) / f32::from(2u16 << bits[band]);
                bits_left -= 1;
            }
        }
    }
    Ok(())
}

/// One residual from a two-sided geometric distribution. `zero` is the count of
/// zero out of 32768 and `decay` the ratio between magnitudes out of 256.
fn decode_residual(dec: &mut RangeDecoder<'_>, zero: u32, decay: u32) -> Result<i32, OpusError> {
    const TOTAL: u32 = 1 << 15;
    let value = dec.decode(TOTAL)?;
    let (mut low, mut high, mut residual) = (0, zero, 0i32);
    let mut width = 1 + (TOTAL - 32 - zero) * (256 - decay) / 512;
    while value >= high {
        // Order: -1, +1, -2, +2, and so on. Both signs have the same width.
        if residual > 0 {
            width = 1 + (width - 1) * decay / 256;
        }
        residual = if residual < 0 {
            -residual
        } else {
            -residual - 1
        };
        low = high;
        high += width;
    }
    dec.update(low, high.min(TOTAL), TOTAL)?;
    Ok(residual)
}

/// Reads the coarse energies and predicts from `energy`, which they replace.
/// `total` is the size of the frame in bits.
pub fn decode_coarse_energy(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    intra: bool,
    total: u32,
    energy: &mut Energy,
) -> Result<(), OpusError> {
    let lm = config.size.lm() as usize;
    let (alpha, beta) = if intra { INTRA } else { PREDICTION[lm] };
    let (alpha, beta) = (alpha / 32768.0, beta / 32768.0);
    let mut across = [0.0; 2];
    for band in config.coded_bands() {
        let (zero, decay) = COARSE[band][lm][usize::from(intra)];
        for c in 0..config.channels {
            let left = total.saturating_sub(dec.tell());
            let residual = if left >= 15 {
                decode_residual(dec, zero.into(), decay.into())?
            } else if left >= 2 {
                const SMALL: Icdf<'_> = match Icdf::new(&[2, 1, 0], 2) {
                    Some(table) => table,
                    None => panic!(),
                };
                [0, -1, 1][dec.icdf(SMALL)]
            } else if left == 1 {
                -i32::from(dec.bit_logp(1)?)
            } else {
                -1
            } as f32;
            let e = &mut energy[c][band];
            *e = alpha * e.max(-9.0) + across[c] + residual;
            across[c] += (1.0 - beta) * residual;
        }
    }
    Ok(())
}

/// Scales unit shapes to amplitudes with a nominal full scale of one. `shapes`
/// has the layout of the spectrum. Bins that are not coded become zero.
pub fn denormalize(
    config: &FrameConfig,
    shapes: &[f32],
    energy: &[f32; BANDS],
    spectrum: &mut [f32],
) {
    spectrum.fill(0.0);
    let lm = config.size.lm();
    for band in config.coded_bands() {
        let bins = usize::from(BAND_EDGES[band]) << lm..usize::from(BAND_EDGES[band + 1]) << lm;
        // The cap is from RFC 8251 section 8. Energies are for 16-bit samples.
        let gain = ((energy[band] + MEANS[band]).min(32.0) - 15.0).exp2();
        for (x, s) in spectrum[bins.clone()].iter_mut().zip(&shapes[bins]) {
            *x = gain * s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Toc;
    use super::*;

    #[test]
    fn fine_then_final() {
        let config = FrameConfig::from_toc(Toc((31 << 3) | 4)).unwrap();
        let mut bits = [0; BANDS];
        bits[0] = 2;
        // Raw bits, low first: 3, 0 (band 0), then 1, 0, 0, 1.
        let mut dec = RangeDecoder::new(&[0b1001_0011]);
        let mut offsets = decode_fine_energy(&mut dec, &config, &bits).unwrap();
        assert_eq!((offsets[0][0], offsets[1][0]), (0.375, -0.375));
        let mut priority = [Priority::Second; BANDS];
        priority[3] = Priority::First;
        decode_final_energy(&mut dec, &config, &bits, &priority, 5, &mut offsets).unwrap();
        assert_eq!((offsets[0][3], offsets[1][3]), (0.25, -0.25));
        assert_eq!((offsets[0][0], offsets[1][0]), (0.3125, -0.3125));
    }

    #[test]
    fn invalid_fine_count_preserves_raw_bits() {
        let c = FrameConfig::from_toc(Toc(31 << 3)).unwrap();
        let mut dec = RangeDecoder::new(&[0x5b]);
        let before = dec.tell_frac();
        let mut bits = [0; BANDS];
        bits[0] = 3;
        bits[BANDS - 1] = MAX_FINE_BITS + 1;
        assert_eq!(
            decode_fine_energy(&mut dec, &c, &bits),
            Err(OpusError::CoderParameter)
        );
        assert_eq!(dec.tell_frac(), before);
        assert_eq!(dec.raw_bits(8), Ok(0x5b));
    }

    #[test]
    fn invalid_final_count_preserves_raw_bits_and_offsets() {
        let c = FrameConfig::from_toc(Toc(31 << 3)).unwrap();
        let mut dec = RangeDecoder::new(&[0x1d]);
        let mut offsets = [[0.0; BANDS]; 2];
        let mut bits = [0; BANDS];
        bits[BANDS - 1] = u8::MAX;
        let result = decode_final_energy(
            &mut dec,
            &c,
            &bits,
            &[Priority::First; BANDS],
            1,
            &mut offsets,
        );
        assert_eq!(result, Err(OpusError::CoderParameter));
        assert_eq!(offsets, [[0.0; BANDS]; 2]);
        assert_eq!(dec.raw_bits(8), Ok(0x1d));
    }

    #[test]
    fn residual_intervals() {
        // The first intervals for band 0 at 2.5 ms, and the last value.
        let mut value = 0;
        for (residual, end) in [
            (0, 9216),
            (-1, 15142),
            (1, 21068),
            (-2, 24008),
            (2, 26948),
            (-3, 28407),
            (3, 29866),
            (30, 32768),
        ] {
            if residual == 30 {
                value = 32767;
            }
            for v in [value, end - 1] {
                let mut e = super::super::test_encoder::Encoder::new();
                e.encode(v, v + 1, 32768);
                let data = e.finish(8);
                let mut dec = RangeDecoder::new(&data);
                assert_eq!(decode_residual(&mut dec, 9216, 127), Ok(residual));
            }
            value = end;
        }
    }

    #[test]
    fn denormalized_bands_have_the_coded_energy() {
        for toc in 12..32 {
            let config = FrameConfig::from_toc(Toc(toc << 3)).unwrap();
            let lm = config.size.lm();
            let edge = |b: usize| usize::from(BAND_EDGES[b]) << lm;
            let mut shapes = vec![0.0; config.size.samples()];
            for b in 0..BANDS {
                let n = edge(b + 1) - edge(b);
                shapes[edge(b)..edge(b + 1)].fill(1.0 / (n as f32).sqrt());
            }
            let energy = std::array::from_fn(|b| b as f32 / 2.0 - 4.0);
            let mut x = vec![1.0; config.size.samples()];
            denormalize(&config, &shapes, &energy, &mut x);
            for b in 0..BANDS {
                let norm = x[edge(b)..edge(b + 1)].iter().map(|x| x * x).sum::<f32>();
                if config.coded_bands().contains(&b) {
                    let want = energy[b] + MEANS[b] - 15.0;
                    assert!((norm.sqrt().log2() - want).abs() < 1e-4);
                } else {
                    assert_eq!(norm, 0.0);
                }
            }
            assert!(x[edge(BANDS)..].iter().all(|&x| x == 0.0));
            denormalize(&config, &shapes, &[1e9; BANDS], &mut x);
            assert!(x.iter().all(|x| x.is_finite()));
        }
    }
}
