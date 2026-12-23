//! Configuration of an `A_OPUS` track from its container metadata: RFC 9559
//! sections 5.1.4 and 11, RFC 7845 section 5.1 and the Matroska codec mapping.

use super::super::{OpusError, OpusHead};
use super::time::{samples_from_ns, ticks_ceil};
use std::fmt;

/// Decoding must start this long before a seek target (RFC 7845 section 4.6).
const MIN_PREROLL: i64 = 3840;
/// Longer times cannot be meant. They would only delay a seek or the start.
const MAX_TIME_NS: u64 = 10_000_000_000;

/// What the container says about a track. `None` stands for a missing element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackInfo<'a> {
    /// `CodecPrivate`, which must hold the identification header.
    pub codec_private: &'a [u8],
    /// `CodecDelay` in nanoseconds.
    pub codec_delay_ns: Option<u64>,
    /// `SeekPreRoll` in nanoseconds.
    pub seek_pre_roll_ns: Option<u64>,
    /// `Channels`
    pub channels: Option<u64>,
    /// `SamplingFrequency`
    pub sampling_frequency: Option<f64>,
    /// `TimestampScale`, the unit of all block timestamps in nanoseconds.
    pub timestamp_scale_ns: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackError {
    MissingCodecPrivate,
    TimestampScale,
    Header(OpusError),
    /// No standard says how to convert these channels as requested.
    Layout,
    /// Buffered audio has another number of channels than the new track.
    ChannelChange,
    /// The buffer cannot hold the longest packet and its concealment.
    Capacity,
}

impl fmt::Display for TrackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCodecPrivate => f.write_str("Opus track without CodecPrivate"),
            Self::TimestampScale => f.write_str("timestamp scale is zero"),
            Self::Header(e) => write!(f, "invalid Opus header: {e}"),
            Self::Layout => f.write_str("no channel conversion is defined for this Opus track"),
            Self::ChannelChange => f.write_str("the new track changes the number of channels"),
            Self::Capacity => f.write_str("audio buffer is too small for one packet"),
        }
    }
}

impl std::error::Error for TrackError {}

impl From<OpusError> for TrackError {
    fn from(e: OpusError) -> Self {
        Self::Header(e)
    }
}

/// Metadata that breaks a rule but does not prevent playback. The header wins
/// wherever it says the same thing as the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackIssue {
    /// Missing or zero although the header has a pre-skip, which is used.
    CodecDelayMissing,
    /// Differs from the pre-skip. Block timestamps follow the container.
    CodecDelayMismatch,
    /// Too long to be meant. The pre-skip is used.
    CodecDelayTooLong,
    /// Missing or zero. 80 ms are used.
    SeekPreRollMissing,
    /// Less than 80 ms, which are used.
    SeekPreRollShort,
    /// Too long to be meant. 80 ms are used.
    SeekPreRollTooLong,
    ChannelsMismatch,
    SamplingFrequencyMismatch,
}

/// A validated track. All times are in samples at 48 kHz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusTrack {
    head: OpusHead,
    delay: i64,
    preroll: i64,
    tick: i64,
    issues: Vec<TrackIssue>,
}

impl OpusTrack {
    pub fn new(info: &TrackInfo<'_>) -> Result<Self, TrackError> {
        if info.codec_private.is_empty() {
            return Err(TrackError::MissingCodecPrivate);
        }
        if info.timestamp_scale_ns == 0 {
            return Err(TrackError::TimestampScale);
        }
        let head = OpusHead::parse(info.codec_private)?;
        head.validate()?;
        let mut issues = Vec::new();
        let pre_skip = i64::from(head.pre_skip);

        let mut delay = pre_skip;
        match info.codec_delay_ns.unwrap_or(0) {
            0 if pre_skip == 0 => {}
            0 => issues.push(TrackIssue::CodecDelayMissing),
            ns if ns > MAX_TIME_NS => issues.push(TrackIssue::CodecDelayTooLong),
            ns => {
                let samples = samples_from_ns(ns as i64);
                if samples != pre_skip {
                    issues.push(TrackIssue::CodecDelayMismatch);
                    // A delay cut to whole milliseconds still means the
                    // pre-skip.
                    if (samples - pre_skip).abs() > 48 {
                        delay = samples;
                    }
                }
            }
        }

        let mut preroll = MIN_PREROLL;
        match info.seek_pre_roll_ns.unwrap_or(0) {
            0 => issues.push(TrackIssue::SeekPreRollMissing),
            ns if ns > MAX_TIME_NS => issues.push(TrackIssue::SeekPreRollTooLong),
            ns => {
                preroll = samples_from_ns(ns as i64);
                if preroll < MIN_PREROLL {
                    issues.push(TrackIssue::SeekPreRollShort);
                    preroll = MIN_PREROLL;
                }
            }
        }

        if info.channels.is_some_and(|n| n != u64::from(head.channels)) {
            issues.push(TrackIssue::ChannelsMismatch);
        }
        // Zero in the header means that the rate is not known.
        let rate = f64::from(head.input_sample_rate);
        if rate != 0.0 && info.sampling_frequency.is_some_and(|f| f != rate) {
            issues.push(TrackIssue::SamplingFrequencyMismatch);
        }
        Ok(Self {
            head,
            delay,
            preroll,
            tick: ticks_ceil(info.timestamp_scale_ns),
            issues,
        })
    }

    pub fn head(&self) -> &OpusHead {
        &self.head
    }

    /// What to subtract from block timestamps.
    pub fn delay(&self) -> i64 {
        self.delay
    }

    /// What to decode before a seek target.
    pub fn preroll(&self) -> i64 {
        self.preroll
    }

    /// Unit of block timestamps, rounded up.
    pub fn tick(&self) -> i64 {
        self.tick
    }

    pub fn issues(&self) -> &[TrackIssue] {
        &self.issues
    }
}

#[cfg(test)]
pub fn head_bytes(family: u8, channels: u8, table: &[u8], skip: u16, gain: i16) -> Vec<u8> {
    let mut h = b"OpusHead\x01".to_vec();
    h.push(channels);
    h.extend(skip.to_le_bytes());
    h.extend(48_000u32.to_le_bytes());
    h.extend(gain.to_le_bytes());
    h.push(family);
    h.extend(table);
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrackIssue::*;

    fn info(head: &[u8]) -> TrackInfo<'_> {
        TrackInfo {
            codec_private: head,
            codec_delay_ns: Some(6_500_000),
            seek_pre_roll_ns: Some(80_000_000),
            channels: Some(2),
            sampling_frequency: Some(48_000.0),
            timestamp_scale_ns: 1_000_000,
        }
    }

    #[test]
    fn a_regular_track_has_no_issues() {
        let head = head_bytes(0, 2, &[], 312, -256);
        let t = OpusTrack::new(&info(&head)).unwrap();
        assert_eq!((t.delay(), t.preroll(), t.tick()), (312, 3840, 48));
        assert_eq!(t.issues(), []);
        assert_eq!(t.head().output_gain_q8, -256);
        // Any pre-skip agrees with its own delay, rounded either way.
        for skip in (0..=u16::MAX).step_by(7) {
            let head = head_bytes(0, 2, &[], skip, 0);
            for up in [0, 1] {
                let ns = (u64::from(skip) * 1_000_000_000 + up * 47_999) / 48_000;
                let t = OpusTrack::new(&TrackInfo {
                    codec_delay_ns: Some(ns),
                    ..info(&head)
                })
                .unwrap();
                assert_eq!((t.delay(), t.issues()), (i64::from(skip), &[][..]));
            }
        }
    }

    #[test]
    fn inconsistent_metadata_is_reported_and_resolved() {
        let head = head_bytes(0, 2, &[], 312, 0);
        let good = info(&head);
        let delay = |codec_delay_ns| TrackInfo {
            codec_delay_ns,
            ..good
        };
        let roll = |seek_pre_roll_ns| TrackInfo {
            seek_pre_roll_ns,
            ..good
        };
        let cases = [
            (delay(None), CodecDelayMissing, 312, 3840),
            (delay(Some(0)), CodecDelayMissing, 312, 3840),
            (delay(Some(6_000_000)), CodecDelayMismatch, 312, 3840),
            (delay(Some(80_000_000)), CodecDelayMismatch, 3840, 3840),
            (delay(Some(u64::MAX)), CodecDelayTooLong, 312, 3840),
            (roll(None), SeekPreRollMissing, 312, 3840),
            (roll(Some(20_000_000)), SeekPreRollShort, 312, 3840),
            (roll(Some(u64::MAX)), SeekPreRollTooLong, 312, 3840),
            (
                TrackInfo {
                    channels: Some(1),
                    ..good
                },
                ChannelsMismatch,
                312,
                3840,
            ),
            (
                TrackInfo {
                    sampling_frequency: Some(8000.0),
                    ..good
                },
                SamplingFrequencyMismatch,
                312,
                3840,
            ),
        ];
        for (info, issue, delay, preroll) in cases {
            let t = OpusTrack::new(&info).unwrap();
            assert_eq!(t.issues(), [issue]);
            assert_eq!((t.delay(), t.preroll()), (delay, preroll), "{issue:?}");
        }
        let t = OpusTrack::new(&roll(Some(200_000_000))).unwrap();
        assert_eq!((t.preroll(), t.issues()), (9600, &[][..]));
    }

    #[test]
    fn unusable_tracks_are_refused() {
        let head = head_bytes(0, 2, &[], 312, 0);
        let error = |info: TrackInfo<'_>| OpusTrack::new(&info).unwrap_err();
        assert_eq!(error(info(&[])), TrackError::MissingCodecPrivate);
        assert_eq!(
            error(info(&head[..18])),
            TrackError::Header(OpusError::Truncated)
        );
        assert_eq!(
            error(TrackInfo {
                timestamp_scale_ns: 0,
                ..info(&head)
            }),
            TrackError::TimestampScale
        );
        let unknown = head_bytes(9, 2, &[1, 1, 0, 1], 0, 0);
        assert_eq!(
            error(info(&unknown)),
            TrackError::Header(OpusError::MappingFamily(9))
        );
    }
}
