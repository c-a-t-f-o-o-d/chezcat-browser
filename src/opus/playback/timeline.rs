//! Places packets on a timeline of 48 kHz samples. Position 0 is presentation
//! time zero, so everything that the track's delay covers is negative.
//!
//! A packet that follows its predecessor starts where that one ended, whatever
//! its timestamp was rounded to. Timestamps are only compared with the sample
//! count, and never added up, so no error can grow. They move the timeline only
//! if they differ by more than rounding and jitter explain.

use super::super::OpusError;
use super::time::samples_from_ns;
use super::track::OpusTrack;

/// All packets last a multiple of 2.5 ms.
const UNIT: i64 = 120;
/// Irregular timestamps up to this size are jitter: 10 ms.
const MAX_JITTER: i64 = 480;
/// Decoding from 80 ms before a target meets the standard, but SILK then still
/// differs from continuous playback by a tenth and more in amplitude. From
/// 200 ms the error is about a hundredth, so packets supplied from there on are
/// used.
const USEFUL_PREROLL: i64 = 9600;
/// A packet further ahead than 10 s, or back than 1 s, needs others to confirm
/// it, since one damaged timestamp must not move the timeline.
pub(super) const MAX_AHEAD: i64 = 480_000;
const MAX_BACK: i64 = 48_000;
/// Packets that confirm a jump ahead, and samples that confirm a jump back,
/// where old packets sent again are more likely.
const CONFIRM_AHEAD: u32 = 3;
const CONFIRM_BACK: i64 = 48_000;

/// What became of a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// First packet after the start, a seek or a discontinuity. `converged` is
    /// false if a seek had too little to decode before its target.
    Started {
        converged: bool,
    },
    Continued,
    /// This many samples were missing before it.
    AfterLoss(i64),
    /// Its beginning repeats audio that is already there and is left out.
    Overlapping,
    /// Consistent timestamps far away have moved the timeline.
    Jumped,
    /// Not decoded, because it ends too long before the target of a seek.
    Skipped,
    /// The rest are dropped. This one came twice.
    Duplicate,
    /// Its time has already been filled.
    Late,
    /// Its timestamp is far away from that of its neighbors.
    Outlier,
    /// It has no timestamp where one is needed.
    Untimed,
    Malformed(OpusError),
    /// Larger than any reasonable packet (RFC 7845 section 6).
    TooLarge,
}

impl Arrival {
    pub fn is_dropped(self) -> bool {
        matches!(
            self,
            Self::Duplicate
                | Self::Late
                | Self::Outlier
                | Self::Untimed
                | Self::Malformed(_)
                | Self::TooLarge
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    /// The next packet is the first of the track.
    Start,
    Seek {
        target: i64,
        /// Whether `next` is known, from packets before the preroll.
        located: bool,
    },
    /// The next packet starts a new timeline.
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outlier {
    expected: i64,
    packets: u32,
    samples: i64,
}

/// How to decode a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Step {
    pub arrival: Arrival,
    /// Position of the first decoded sample.
    pub start: i64,
    /// Missing samples just before `start`, a multiple of `UNIT`.
    pub lost: i64,
}

impl Step {
    pub fn decodes(&self) -> bool {
        self.arrival != Arrival::Skipped && !self.arrival.is_dropped()
    }

    /// Whether the decoder has to forget what came before.
    pub fn is_fresh(&self) -> bool {
        matches!(self.arrival, Arrival::Started { .. } | Arrival::Jumped)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Timeline {
    delay: i64,
    pre_skip: i64,
    preroll: i64,
    tick: i64,
    anchor: Option<Anchor>,
    /// Where the next packet starts if nothing is missing.
    next: i64,
    /// Start and duration of the last packet.
    last: Option<(i64, i64)>,
    /// Samples discarded at the end of the last packet.
    padding: i64,
    /// Likely duration of the unreadable packets since the last one.
    unread: i64,
    /// Position of the first packet of the track.
    origin: Option<i64>,
    /// Remainder of all positions by `UNIT`.
    phase: i64,
    /// Nothing before this position may be heard.
    floor: i64,
    outlier: Option<Outlier>,
}

impl Timeline {
    pub fn new(track: &OpusTrack) -> Self {
        Self {
            delay: track.delay(),
            pre_skip: i64::from(track.head().pre_skip),
            preroll: track.preroll(),
            tick: track.tick(),
            anchor: Some(Anchor::Start),
            next: 0,
            last: None,
            padding: 0,
            unread: 0,
            origin: None,
            phase: (-track.delay()).rem_euclid(UNIT),
            floor: 0,
            outlier: None,
        }
    }

    pub fn floor(&self) -> i64 {
        self.floor
    }

    /// Samples lost to unreadable packets at the end, and where they start.
    pub fn unread(&self) -> (i64, i64) {
        (self.next, self.unread)
    }

    /// Prepares for a seek. Returns the position to decode from.
    pub fn seek(&mut self, target: i64) -> i64 {
        self.restart(Anchor::Seek {
            target,
            located: false,
        });
        self.floor = target;
        // Before the first packet there is nothing to decode.
        (target - self.preroll).max(self.beginning())
    }

    /// The next packet may continue anywhere.
    pub fn disconnect(&mut self) {
        self.restart(Anchor::Free);
        self.floor = 0;
    }

    fn restart(&mut self, anchor: Anchor) {
        self.anchor = Some(anchor);
        self.last = None;
        self.padding = 0;
        self.unread = 0;
        self.outlier = None;
    }

    fn beginning(&self) -> i64 {
        self.origin.unwrap_or(-self.delay)
    }

    /// Notes a packet that cannot be read. `duration` is a guess, if there is
    /// one, and the last duration is the next best.
    pub fn skip_unreadable(&mut self, duration: Option<i64>) {
        if self.anchor.is_none() {
            let last = self.last.map_or(0, |(_, duration)| duration);
            self.unread = (self.unread + duration.unwrap_or(last)).min(MAX_AHEAD);
        }
    }

    /// Places a packet of `duration` samples, the last `padding` of which are
    /// to be discarded. `self` then stands for the time after it.
    pub fn place(&mut self, timestamp_ns: Option<i64>, duration: i64, padding: i64) -> Step {
        let at = timestamp_ns.map(|ns| samples_from_ns(ns) - self.delay);
        let step = match self.anchor {
            Some(anchor) => self.begin(anchor, at, duration),
            None => self.follow(at, duration),
        };
        if step.arrival == Arrival::Skipped {
            self.next = step.start + duration;
        } else if step.decodes() {
            self.last = Some((step.start, duration));
            self.next = step.start + duration - padding;
            self.padding = padding;
            self.anchor = None;
        }
        if step.arrival != Arrival::Outlier {
            self.outlier = None;
        }
        if step.decodes() {
            self.unread = 0;
        }
        step
    }

    fn begin(&mut self, anchor: Anchor, at: Option<i64>, duration: i64) -> Step {
        let mut converged = true;
        let start = match (anchor, at) {
            (_, Some(at)) => self.snap(at),
            (Anchor::Start, None) => -self.delay,
            (Anchor::Seek { located: true, .. }, None) => self.next,
            (Anchor::Free, None) => self.next,
            (Anchor::Seek { .. }, None) => return dropped(Arrival::Untimed),
        };
        let first = match anchor {
            Anchor::Start => {
                self.origin = Some(start);
                self.floor = 0;
                true
            }
            Anchor::Seek { target, .. } => {
                if start + duration <= target - self.preroll.max(USEFUL_PREROLL) {
                    self.anchor = Some(Anchor::Seek {
                        target,
                        located: true,
                    });
                    return Step {
                        arrival: Arrival::Skipped,
                        start,
                        lost: 0,
                    };
                }
                converged = start <= (target - self.preroll).max(self.beginning());
                start == self.beginning()
            }
            Anchor::Free => false,
        };
        // The beginning of a track is no audio, even if its timestamps are
        // positive (RFC 7845 section 4.5).
        if first {
            self.floor = self.floor.max(start + self.pre_skip);
        }
        Step {
            arrival: Arrival::Started { converged },
            start,
            lost: 0,
        }
    }

    fn follow(&mut self, at: Option<i64>, duration: i64) -> Step {
        let Some(at) = at else {
            return self.joined(self.unread);
        };
        // Timestamps may count discarded samples or not.
        if (at - self.next - self.padding).abs() < (at - self.next).abs() {
            self.next += self.padding;
        }
        self.padding = 0;
        let ahead = at - self.next;
        let last = self.last.unwrap_or((self.next - duration, duration));
        let jitter = if self.unread > 0 {
            self.tick
        } else {
            let half = last.1.min(duration) / 2;
            half.clamp(UNIT / 2, MAX_JITTER).max(self.tick)
        };
        if ahead.abs() <= jitter {
            self.joined(0)
        } else if !(-MAX_BACK..=MAX_AHEAD).contains(&ahead) {
            self.far(at, duration, jitter)
        } else if ahead > 0 {
            self.joined(self.quantize(ahead, [last.1, duration]))
        } else if ahead + duration <= self.tick {
            let same = (at - last.0).abs() <= jitter && duration == last.1;
            dropped(if same {
                Arrival::Duplicate
            } else {
                Arrival::Late
            })
        } else {
            Step {
                arrival: Arrival::Overlapping,
                start: self.snap(at),
                lost: 0,
            }
        }
    }

    fn joined(&self, lost: i64) -> Step {
        Step {
            arrival: match lost {
                0 => Arrival::Continued,
                n => Arrival::AfterLoss(n),
            },
            start: self.next + lost,
            lost,
        }
    }

    fn far(&mut self, at: i64, duration: i64, jitter: i64) -> Step {
        let (packets, samples) = match self.outlier {
            Some(o) if (at - o.expected).abs() <= jitter => (o.packets + 1, o.samples + duration),
            _ => (1, duration),
        };
        let confirmed = if at > self.next {
            packets >= CONFIRM_AHEAD
        } else {
            samples >= CONFIRM_BACK
        };
        if confirmed {
            self.floor = 0;
            return Step {
                arrival: Arrival::Jumped,
                start: self.snap(at),
                lost: 0,
            };
        }
        self.outlier = Some(Outlier {
            expected: at + duration,
            packets,
            samples,
        });
        dropped(Arrival::Outlier)
    }

    /// Removes rounding from a time that nothing else confirms. All packets
    /// start a multiple of 2.5 ms after the first, which is finer than common
    /// container ticks. So positions after a seek are those of playback from
    /// the start.
    fn snap(&mut self, at: i64) -> i64 {
        let off = (at - self.phase + UNIT / 2).rem_euclid(UNIT) - UNIT / 2;
        if off.abs() <= self.tick {
            at - off
        } else {
            if self.origin.is_none() {
                self.phase = at.rem_euclid(UNIT);
            }
            at
        }
    }

    /// The most likely duration of the packets in a gap.
    fn quantize(&self, gap: i64, durations: [i64; 2]) -> i64 {
        let near = |unit: i64| (gap + unit / 2) / unit * unit;
        durations
            .into_iter()
            .map(near)
            .find(|n| *n > 0 && (n - gap).abs() <= self.tick)
            .unwrap_or(near(UNIT))
    }
}

fn dropped(arrival: Arrival) -> Step {
    Step {
        arrival,
        start: 0,
        lost: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::celt::Random;
    use super::super::track::{head_bytes, TrackInfo};
    use super::*;
    use Arrival::*;

    const MS: i64 = 1_000_000;

    fn timeline(skip: u16, scale: u64) -> Timeline {
        let head = head_bytes(0, 2, &[], skip, 0);
        let info = TrackInfo {
            codec_private: &head,
            codec_delay_ns: None,
            seek_pre_roll_ns: None,
            channels: None,
            sampling_frequency: None,
            timestamp_scale_ns: scale,
        };
        Timeline::new(&OpusTrack::new(&info).unwrap())
    }

    /// The timestamp in ticks of `scale` for a sample since the first packet.
    /// `rounding` of 0 cuts, 1 rounds to nearest and 2 rounds up.
    fn stamp(sample: i64, scale: i64, rounding: i64) -> i64 {
        let unit = 3 * scale;
        (sample * 62_500 + [0, unit / 2, unit - 1][rounding as usize]).div_euclid(unit) * scale
    }

    fn started() -> Arrival {
        Started { converged: true }
    }

    #[test]
    fn rounded_timestamps_never_move_the_timeline() {
        let mut random = Random::new(1);
        for scale in [1, 1000, 20_833, 100_000, 1_000_000, 10_000_000] {
            for rounding in 0..3 {
                for fixed in [None, Some(120), Some(960)] {
                    let mut t = timeline(312, scale as u64);
                    let mut at = 0;
                    for i in 0..20_000 {
                        let duration = fixed
                            .unwrap_or([120, 240, 480, 960, 1920, 2880, 5760][random.below(7)]);
                        let step = t.place(Some(stamp(at, scale, rounding)), duration, 0);
                        let want = if i == 0 { started() } else { Continued };
                        assert_eq!((step.arrival, step.start), (want, at - 312));
                        at += duration;
                    }
                }
            }
        }
    }

    #[test]
    fn every_loss_that_exceeds_jitter_is_measured_exactly() {
        for scale in [1, 1000, 1_000_000] {
            for rounding in 0..3 {
                for duration in [120, 240, 480, 960, 2880, 5760] {
                    for count in [1, 2, 3, 7, 50] {
                        let mut t = timeline(312, scale as u64);
                        t.place(Some(0), duration, 0);
                        let lost = count * duration;
                        let next =
                            t.place(Some(stamp(duration + lost, scale, rounding)), duration, 0);
                        assert_eq!(next.arrival, AfterLoss(lost));
                        assert_eq!((next.lost, next.start), (lost, duration + lost - 312));
                    }
                }
            }
        }
    }

    #[test]
    fn jitter_is_no_loss_but_lasting_shifts_are_followed() {
        let mut random = Random::new(2);
        let mut t = timeline(0, 1_000_000);
        t.place(Some(0), 960, 0);
        for i in 1..5000 {
            let jitter = random.below(19) as i64 - 9;
            let step = t.place(Some((20 * i + jitter) * MS), 960, 0);
            assert_eq!((step.arrival, step.start), (Continued, 960 * i));
        }
        // A clock that runs 1% fast is followed to within half a packet.
        for i in 0..5000 {
            let at = 100_000 * MS + 20_200_000 * i;
            let step = t.place(Some(at), 960, 0);
            assert!((step.start - samples_from_ns(at)).abs() <= 528, "{i}");
            assert!(matches!(step.arrival, Continued | AfterLoss(_)));
        }
    }

    #[test]
    fn duplicates_and_late_packets_are_dropped() {
        let mut t = timeline(312, 1_000_000);
        for at in [0, 21, 41] {
            t.place(Some(at * MS), 960, 0);
        }
        assert_eq!(t.place(Some(41 * MS), 960, 0).arrival, Duplicate);
        assert_eq!(t.place(Some(21 * MS), 960, 0).arrival, Late);
        assert_eq!(t.place(Some(101 * MS), 960, 0).arrival, AfterLoss(1920));
        assert_eq!(t.place(Some(81 * MS), 960, 0).arrival, Late);
        assert_eq!(t.place(Some(121 * MS), 960, 0).arrival, Continued);
        // A longer packet that starts early but brings something new.
        let step = t.place(Some(121 * MS), 2880, 0);
        assert_eq!((step.arrival, step.start), (Overlapping, 5760 - 312));
        assert_eq!(t.next, 8640 - 312);
        // Even if most of it is old, which keeps the decoder up to date.
        let step = t.place(Some(167 * MS), 960, 0);
        assert_eq!((step.arrival, step.start), (Overlapping, 8040 - 312));
    }

    #[test]
    fn slow_timestamps_are_followed_without_dropping_packets() {
        for duration in [480, 960, 2880] {
            let mut t = timeline(0, 1_000_000);
            for i in 0..20_000 {
                // 1% slow, in whole milliseconds.
                let at = samples_from_ns(stamp(duration * i * 99 / 100, MS, 1));
                let step = t.place(Some(at * 62_500 / 3), duration, 0);
                assert!(!step.arrival.is_dropped(), "{duration} {i}");
                assert!((step.start - at).abs() <= 480 + 48);
            }
        }
    }

    #[test]
    fn one_wrong_timestamp_costs_one_packet() {
        for wrong in [-5_000, 0, 3_600_000, 9_000_000_000_000] {
            let mut t = timeline(0, 1_000_000);
            for i in 0..500 {
                t.place(Some(20 * i * MS), 960, 0);
            }
            assert_eq!(t.place(Some(wrong * MS), 960, 0).arrival, Outlier);
            let step = t.place(Some(501 * 20 * MS), 960, 0);
            assert_eq!((step.arrival, step.start), (AfterLoss(960), 501 * 960));
        }
    }

    #[test]
    fn consistent_jumps_are_followed() {
        for (to, dropped) in [(3_600_000, 2), (0, 49)] {
            let mut t = timeline(0, 1_000_000);
            for i in 0..500 {
                t.place(Some(20 * i * MS), 960, 0);
            }
            for i in 0..dropped {
                let step = t.place(Some((to + 20 * i) * MS), 960, 0);
                assert_eq!(step.arrival, Outlier);
            }
            let step = t.place(Some((to + 20 * dropped) * MS), 960, 0);
            assert_eq!((step.arrival, step.is_fresh()), (Jumped, true));
            assert_eq!(step.start, 48 * (to + 20 * dropped));
            let step = t.place(Some((to + 20 * dropped + 20) * MS), 960, 0);
            assert_eq!(step.arrival, Continued);
        }
    }

    #[test]
    fn missing_timestamps_follow_the_last_packet() {
        let mut t = timeline(312, 1_000_000);
        let starts = [Some(0), None, None, Some(60 * MS), None];
        for (i, at) in starts.into_iter().enumerate() {
            assert_eq!(t.place(at, 960, 0).start, 960 * i as i64 - 312);
        }
        // An unreadable packet leaves a gap of its likely duration.
        t.skip_unreadable(None);
        t.skip_unreadable(Some(480));
        let step = t.place(None, 960, 0);
        assert_eq!((step.arrival, step.start), (AfterLoss(1440), 6240 - 312));
        // A timestamp knows better, even for a short packet.
        t.skip_unreadable(Some(960));
        let step = t.place(Some(153 * MS - MS / 2), 960, 0);
        assert_eq!((step.arrival, step.start), (AfterLoss(120), 7320 - 312));
        t.skip_unreadable(None);
        assert_eq!(t.place(Some(172 * MS), 960, 0).arrival, Continued);
    }

    #[test]
    fn a_seek_restores_the_positions_of_playback_from_the_start() {
        for skip in [0, 1, 312, 3840, 11_971] {
            for rounding in 0..3 {
                let mut t = timeline(skip, 1_000_000);
                t.place(Some(0), 960, 0);
                let skip = i64::from(skip);
                for target in [0, 1, 4000, 48_000, 1_000_001] {
                    let from = t.seek(target);
                    assert_eq!(from, (target - 3840).max(-skip));
                    // Packets 200 ms before the target are used if supplied.
                    let first = (target - USEFUL_PREROLL + skip).div_euclid(960).max(0);
                    for i in (first - 2).max(0)..first {
                        let step = t.place(Some(stamp(960 * i, MS, rounding)), 960, 0);
                        assert_eq!((step.arrival, step.start), (Skipped, 960 * i - skip));
                    }
                    let step = t.place(Some(stamp(960 * first, MS, rounding)), 960, 0);
                    assert_eq!((step.arrival, step.start), (started(), 960 * first - skip));
                    assert_eq!(t.floor(), target);
                    // The packet that contains `from` is enough.
                    let first = (from + skip).div_euclid(960);
                    for (i, converged) in [(first, true), (first + 1, false)] {
                        t.seek(target);
                        let step = t.place(Some(stamp(960 * i, MS, rounding)), 960, 0);
                        assert_eq!(step.arrival, Started { converged });
                    }
                }
            }
        }
    }

    #[test]
    fn a_seek_needs_one_timestamp() {
        let mut t = timeline(0, 1_000_000);
        t.seek(48_000);
        assert_eq!(t.place(None, 960, 0).arrival, Untimed);
        assert_eq!(t.place(Some(760 * MS), 960, 0).arrival, Skipped);
        assert_eq!(t.place(None, 960, 0).arrival, Skipped);
        let step = t.place(None, 960, 0);
        assert_eq!((step.arrival, step.start), (started(), 38_400));
    }

    #[test]
    fn a_track_that_starts_late_still_skips_its_beginning() {
        let mut t = timeline(312, 1_000_000);
        assert_eq!(t.place(Some(5_000 * MS), 960, 0).start, 240_000 - 312);
        assert_eq!(t.floor(), 240_000);
        t.seek(10);
        t.place(Some(5_000 * MS), 960, 0);
        assert_eq!(t.floor(), 240_000);
        t.seek(250_000);
        t.place(Some(5_120 * MS), 960, 0);
        assert_eq!(t.floor(), 250_000);
    }

    #[test]
    fn discarded_padding_may_be_part_of_timestamps_or_not() {
        for counted in [false, true] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 240);
            let at = if counted { 20 * MS } else { 15 * MS };
            let step = t.place(Some(at), 960, 0);
            assert_eq!(step.arrival, Continued);
            assert_eq!(step.start, if counted { 960 } else { 720 });
        }
        let mut t = timeline(0, 1_000_000);
        t.place(Some(0), 960, 960);
        assert_eq!(t.place(None, 960, 0).start, 0);
    }

    #[test]
    fn extreme_timestamps_do_not_overflow() {
        let mut random = Random::new(3);
        let ends = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
        for scale in [1, 1_000_000, u64::MAX] {
            let mut t = timeline(65_535, scale);
            for _ in 0..20_000 {
                match random.below(8) {
                    0 => {
                        t.seek(samples_from_ns(ends[random.below(7)]).max(0));
                    }
                    1 => t.disconnect(),
                    2 => t.skip_unreadable(None),
                    _ => {
                        t.place(Some(ends[random.below(7)]), 5760, random.below(5761) as i64);
                    }
                }
            }
        }
    }
}
