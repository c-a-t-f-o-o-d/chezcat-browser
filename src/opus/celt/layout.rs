use super::super::{Bandwidth, Mode, OpusError, Toc};
use super::tables::BAND_EDGES;

pub const BANDS: usize = 21;
const HYBRID_START: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSize {
    Ms2_5,
    Ms5,
    Ms10,
    Ms20,
}

impl FrameSize {
    /// `log2(samples / 120)`.
    pub fn lm(self) -> u32 {
        self as u32
    }

    pub fn samples(self) -> usize {
        120 << self.lm()
    }
}

/// What the TOC byte fixes about a CELT or hybrid frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameConfig {
    pub(super) size: FrameSize,
    /// Coded channels, 1 or 2.
    pub(super) channels: usize,
    /// First coded band.
    pub(super) start: usize,
    /// One past the last coded band.
    pub(super) end: usize,
}

impl FrameConfig {
    /// Fails for SILK-only packets.
    pub fn from_toc(toc: Toc) -> Result<Self, OpusError> {
        let start = match toc.mode() {
            Mode::Silk => return Err(OpusError::CoderParameter),
            Mode::Hybrid => HYBRID_START,
            Mode::Celt => 0,
        };
        let size = match toc.frame_samples() {
            120 => FrameSize::Ms2_5,
            240 => FrameSize::Ms5,
            480 => FrameSize::Ms10,
            _ => FrameSize::Ms20,
        };
        Ok(Self {
            size,
            start,
            ..Self::redundant(toc)
        })
    }

    /// The 5 ms frame that can accompany SILK near a mode change.
    pub fn redundant(toc: Toc) -> Self {
        Self {
            size: FrameSize::Ms5,
            channels: if toc.is_stereo() { 2 } else { 1 },
            start: 0,
            // The band whose upper edge is the audio bandwidth.
            end: match toc.bandwidth() {
                Bandwidth::Narrow => 13,
                Bandwidth::Medium | Bandwidth::Wide => 17,
                Bandwidth::SuperWide => 19,
                Bandwidth::Full => BANDS,
            },
        }
    }

    pub fn size(&self) -> FrameSize {
        self.size
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Half-open interval of bands carried in this frame's CELT data.
    pub fn coded_bands(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }

    /// MDCT bins per channel, or `None` outside the coded bands.
    pub fn bins(&self, band: usize) -> Option<usize> {
        if !self.coded_bands().contains(&band) {
            return None;
        }
        let width = BAND_EDGES[band + 1] - BAND_EDGES[band];
        Some(usize::from(width) << self.size.lm())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toc_to_layout() {
        let c = FrameConfig::from_toc(Toc((31 << 3) | 4)).unwrap();
        assert_eq!(
            (c.size, c.channels, c.start, c.end),
            (FrameSize::Ms20, 2, 0, 21)
        );
        let h = FrameConfig::from_toc(Toc(12 << 3)).unwrap();
        assert_eq!((h.size, h.start, h.end), (FrameSize::Ms10, 17, 19));
        assert_eq!(FrameConfig::from_toc(Toc(16 << 3)).unwrap().end, 13);
        assert!(FrameConfig::from_toc(Toc(0)).is_err());
        assert_eq!(
            (c.bins(0), c.bins(20), c.bins(21)),
            (Some(8), Some(176), None)
        );
    }

    #[test]
    fn band_edges_reach_20_khz() {
        assert_eq!(BAND_EDGES[21] * 200, 20_000);
    }

    #[test]
    fn band_indices_stay_within_the_coded_range() {
        let c = FrameConfig::from_toc(Toc(16 << 3)).unwrap();
        assert_eq!(c.bins(usize::MAX), None);
        assert_eq!(c.bins(13), None);
        let h = FrameConfig::from_toc(Toc(12 << 3)).unwrap();
        assert_eq!(h.bins(16), None);
        assert_eq!(h.bins(17), Some(32));
        assert_eq!(h.bins(19), None);
    }
}
