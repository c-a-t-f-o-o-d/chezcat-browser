//! SILK layer (RFC 6716 section 4.2).
//!
//! The parameters follow the fixed-point text exactly. Reconstruction is in
//! floating point, as the RFC allows. No official vector carries redundant
//! (LBRR) frames, so that path is checked only by unit tests, which write their
//! own packets.

mod decoder;
mod excitation;
mod indices;
mod lsf;
mod resample;
mod synthesis;
mod tables;
#[cfg(test)]
mod test_encoder;

pub use decoder::{Layer, SilkDecoder};
pub use resample::Resampler;
#[cfg(test)]
pub use test_encoder::{hybrid_packet, packet, Layout};

/// Internal sampling rate, which fixes most table choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rate {
    Nb,
    Mb,
    Wb,
}

impl Rate {
    /// Samples per millisecond.
    pub fn khz(self) -> usize {
        [8, 12, 16][self as usize]
    }

    /// Order of the short-term predictor.
    pub fn order(self) -> usize {
        if self == Self::Wb {
            16
        } else {
            10
        }
    }

    /// Range of pitch lags, 2 to 18 ms.
    fn lags(self) -> (i32, i32) {
        let khz = self.khz() as i32;
        (2 * khz, 18 * khz)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Inactive,
    Unvoiced,
    Voiced,
}
