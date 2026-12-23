//! Symbols of one SILK frame (section 4.2.7, Table 5), before any use of
//! history. Which symbols are present depends only on this frame, its place in
//! the Opus frame, and the previous frame of the same kind in that Opus frame.

use super::super::RangeDecoder;
use super::tables::*;
use super::{excitation, Rate, Signal};

/// What is known about a frame before parsing it.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub rate: Rate,
    /// 2 for 10 ms, 4 for 20 ms.
    pub subframes: usize,
    /// Voice activity flag, always set for LBRR frames.
    pub active: bool,
    /// The previous frame of this kind and channel in this Opus frame.
    pub previous: Previous,
    /// Whether voiced frames carry the LTP scale (section 4.2.7.6.3).
    pub ltp_scale: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Previous {
    /// First of its kind, or the one before was not coded.
    None,
    Unvoiced,
    /// The unclamped primary pitch lag.
    Voiced(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gain {
    Absolute(i32),
    Delta(i32),
}

#[derive(Debug, Clone)]
pub struct Ltp {
    pub primary_lag: i32,
    pub lags: [usize; 4],
    pub taps: [[i32; 5]; 4],
    pub scale_q14: i32,
}

#[derive(Debug, Clone)]
pub struct Indices {
    pub gains: [Gain; 4],
    pub lsf_stage1: usize,
    pub lsf_stage2: [i32; 16],
    /// Q2 weight. 4 when not coded.
    pub interpolation: i32,
    /// Present in voiced frames.
    pub ltp: Option<Ltp>,
    pub excitation_q23: Vec<i32>,
}

impl Indices {
    pub fn previous(&self) -> Previous {
        self.ltp
            .as_ref()
            .map_or(Previous::Unvoiced, |l| Previous::Voiced(l.primary_lag))
    }

    pub fn decode(dec: &mut RangeDecoder<'_>, c: &Context) -> Self {
        let wide = c.rate == Rate::Wb;
        let kind = if c.active {
            2 + dec.icdf(TYPE_ACTIVE)
        } else {
            dec.icdf(TYPE_INACTIVE)
        };
        let signal = [Signal::Inactive, Signal::Unvoiced, Signal::Voiced][kind / 2];
        let high_offset = kind % 2 == 1;
        let voiced = signal == Signal::Voiced;

        let mut gains = [Gain::Delta(0); 4];
        for (s, gain) in gains.iter_mut().take(c.subframes).enumerate() {
            *gain = if s == 0 && c.previous == Previous::None {
                let high = dec.icdf(GAIN_MSB[signal as usize]);
                Gain::Absolute((high * 8 + dec.icdf(EIGHTHS)) as i32)
            } else {
                Gain::Delta(dec.icdf(GAIN_DELTA) as i32)
            };
        }

        let lsf_stage1 = dec.icdf(LSF_STAGE1[usize::from(wide) * 2 + usize::from(voiced)]);
        let books: &[u8] = if wide {
            &LSF_BOOK_WB[lsf_stage1]
        } else {
            &LSF_BOOK_NB[lsf_stage1]
        };
        let mut lsf_stage2 = [0; 16];
        for (index, &book) in lsf_stage2.iter_mut().zip(books) {
            let i = dec.icdf(LSF_STAGE2[usize::from(book)]) as i32 - 4;
            *index = match i {
                -4 => i - dec.icdf(LSF_EXTENSION) as i32,
                4 => i + dec.icdf(LSF_EXTENSION) as i32,
                _ => i,
            };
        }
        let interpolation = if c.subframes == 4 {
            dec.icdf(LSF_INTERPOLATION) as i32
        } else {
            4
        };

        let ltp = voiced.then(|| Ltp::decode(dec, c));
        let seed = dec.icdf(QUARTERS) as u32;
        let samples = c.rate.khz() * 5 * c.subframes;
        Self {
            gains,
            lsf_stage1,
            lsf_stage2,
            interpolation,
            ltp,
            excitation_q23: excitation::decode(dec, signal, high_offset, seed, samples),
        }
    }
}

impl Ltp {
    fn decode(dec: &mut RangeDecoder<'_>, c: &Context) -> Self {
        let (min, max) = c.rate.lags();
        let delta = match c.previous {
            Previous::Voiced(lag) => Some((lag, dec.icdf(LAG_DELTA) as i32)),
            _ => None,
        };
        let primary_lag = match delta {
            Some((lag, delta)) if delta != 0 => lag + delta - 9,
            _ => {
                let high = dec.icdf(LAG_HIGH) as i32;
                let scale = c.rate.khz() as i32 / 2;
                high * scale + dec.icdf(LAG_LOW[c.rate as usize]) as i32 + min
            }
        };

        let long = c.subframes == 4;
        let narrow = c.rate == Rate::Nb;
        let contour = dec.icdf(CONTOUR[usize::from(!narrow) * 2 + usize::from(long)]);
        let offsets: &[i32] = match (narrow, long) {
            (true, false) => &CONTOUR_NB_10[contour],
            (true, true) => &CONTOUR_NB_20[contour],
            (false, false) => &CONTOUR_10[contour],
            (false, true) => &CONTOUR_20[contour],
        };
        let mut lags = [0; 4];
        for (lag, offset) in lags.iter_mut().zip(offsets) {
            *lag = (primary_lag + offset).clamp(min, max) as usize;
        }

        let periodicity = dec.icdf(PERIODICITY);
        let mut taps = [[0; 5]; 4];
        for taps in taps.iter_mut().take(c.subframes) {
            let i = dec.icdf(LTP_FILTER[periodicity]);
            *taps = match periodicity {
                0 => LTP_TAPS_0[i],
                1 => LTP_TAPS_1[i],
                _ => LTP_TAPS_2[i],
            };
        }
        let scale = if c.ltp_scale { dec.icdf(LTP_SCALE) } else { 0 };
        Self {
            primary_lag,
            lags,
            taps,
            scale_q14: [15565, 12288, 8192][scale],
        }
    }
}
