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
/// Discarded stretches that one loss tells apart.
const MAX_DISCARDED: usize = 8;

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

/// A packet that has its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placed {
    start: i64,
    /// Where its block says it starts.
    said: i64,
    /// All that it holds, whatever is discarded of it.
    duration: i64,
    /// Samples discarded at the end, or if negative at the beginning.
    discard: i64,
    /// Stands for its bytes if any samples are discarded.
    content: u64,
    /// It cannot be read.
    damaged: bool,
}

impl Placed {
    /// Samples that move the timeline. Those discarded at the beginning do.
    fn kept(&self) -> i64 {
        self.duration - self.discard.max(0)
    }

    /// Whether this packet is `last` once more.
    ///
    /// Two packets have the same timestamp only if less than a tick lies between
    /// them. If so little is left of the last one, rounding explains the
    /// timestamp as well as a repetition does, and the bytes decide:
    ///
    /// - Equal bytes are a repetition, whether they can be read or not.
    /// - Two readable or two damaged packets with different bytes are two
    ///   packets. One packet would have had to be damaged twice in different
    ///   ways to look like that. If it was, each copy adds less than a tick, and
    ///   all of them no more than timestamps allow.
    /// - A damaged and a readable packet differ in any case, so their bytes say
    ///   nothing. They are one packet, sent again because of the damage, if they
    ///   discard the same and are no shorter than a tick.
    fn repeats(&self, last: &Self, tick: i64) -> bool {
        let damaged = self.damaged || last.damaged;
        if self.said != last.said || (self.duration != last.duration && !damaged) {
            return false;
        }
        let replaced = self.damaged != last.damaged && self.duration.min(last.duration) >= tick;
        let alike = self.content == last.content || replaced;
        last.kept() >= tick || (self.discard != 0 && self.discard == last.discard && alike)
    }
}

/// Samples of a loss that its packets discard, as distances from its beginning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Discarded {
    /// In order and apart from each other.
    ranges: [(i64, i64); MAX_DISCARDED],
    count: usize,
}

impl Discarded {
    /// Adds a stretch behind all others.
    fn add(&mut self, from: i64, to: i64) {
        if from >= to {
            return;
        }
        // If there are too many, silence between two of them does less harm than
        // sound inside of one.
        let full = self.count == MAX_DISCARDED;
        match self.ranges[..self.count].last_mut() {
            Some(last) if full || from <= last.1 => last.1 = to,
            _ => {
                self.ranges[self.count] = (from, to);
                self.count += 1;
            }
        }
    }

    /// Forgets everything from `end` on.
    fn truncate(&mut self, end: i64) {
        while let Some(last) = self.ranges[..self.count].last_mut() {
            last.1 = last.1.min(end);
            if last.0 < last.1 {
                break;
            }
            self.count -= 1;
        }
    }

    /// The same for a loss that begins later.
    pub fn after(mut self, distance: i64) -> Self {
        for (from, to) in &mut self.ranges {
            *from -= distance;
            *to -= distance;
        }
        self
    }

    /// The parts of a stretch that are not discarded.
    pub fn audible(self, from: i64, to: i64) -> impl Iterator<Item = (i64, i64)> {
        let mut at = from;
        (0..=self.count).filter_map(move |i| {
            let (start, end) = match self.ranges[..self.count].get(i) {
                Some(&(start, end)) => (start.clamp(from, to), end.clamp(from, to)),
                None => (to, to),
            };
            let part = (at, start);
            at = at.max(end);
            (part.0 < part.1).then_some(part)
        })
    }
}

/// The time of the packets since the last readable one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Unread {
    samples: i64,
    /// The part of it up to which there was anything to be heard.
    audible: i64,
    discarded: Discarded,
    last: Option<Placed>,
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
    /// Missing samples just before `start`.
    pub lost: i64,
    /// Those of them that nobody should hear.
    pub discarded: Discarded,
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
    last: Option<Placed>,
    /// Samples discarded at the end of the last packet, readable or not, which
    /// timestamps may count.
    padding: i64,
    unread: Unread,
    /// Stands for the bytes of the next packet.
    content: u64,
    /// Where the next packet starts if it belongs to the same block.
    said: Option<i64>,
    /// The last packet was dropped as repeated or late, and so is the rest of its
    /// block, which has no timestamps of its own.
    repeated: bool,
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
            unread: Unread::default(),
            content: 0,
            said: None,
            repeated: false,
            origin: None,
            phase: (-track.delay()).rem_euclid(UNIT),
            floor: 0,
            outlier: None,
        }
    }

    pub fn floor(&self) -> i64 {
        self.floor
    }

    /// Where the time of unreadable packets at the end starts, and how long it
    /// is up to the last sample that is not discarded.
    pub fn unread(&self) -> (i64, i64) {
        (self.next, self.unread.audible)
    }

    /// Those samples of it that are discarded.
    pub fn discarded(&self) -> Discarded {
        self.unread.discarded
    }

    /// Notes something that stands for the bytes of the next packet. It is used
    /// only for packets with discarded samples.
    pub fn identify(&mut self, content: u64) {
        self.content = content;
    }

    /// Whether a packet has been decoded since the start, a seek or a
    /// discontinuity.
    pub fn is_placed(&self) -> bool {
        self.anchor.is_none()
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
        self.unread = Unread::default();
        self.said = None;
        self.repeated = false;
        self.outlier = None;
    }

    fn beginning(&self) -> i64 {
        self.origin.unwrap_or(-self.delay)
    }

    /// Notes a packet that cannot be read. `duration` is a guess, if there is
    /// one, and the last duration is the next best. `discard` counts from the end
    /// or if negative from the beginning.
    pub fn skip_unreadable(
        &mut self,
        timestamp_ns: Option<i64>,
        duration: Option<i64>,
        discard: i64,
    ) {
        let (at, said) = self.times(timestamp_ns);
        let last = self.unread.last.or(self.last);
        let duration = duration.or(last.map(|l| l.duration)).unwrap_or(0);
        self.said = said.map(|at| at + duration);
        match (self.anchor, said) {
            (Some(Anchor::Start), _) => {
                // The track begins here even so.
                self.next = said.unwrap_or(-self.delay);
                self.set_origin(self.next);
                self.anchor = Some(Anchor::Free);
            }
            // Nothing tells where this is.
            (Some(Anchor::Seek { .. }), None) => return,
            (Some(_), Some(at)) if self.unread.last.is_none() => {
                self.next = self.locate(at);
                self.padding = 0;
            }
            _ => {}
        }
        let end = self.next + self.unread.samples;
        let mut packet = Placed {
            start: end,
            said: said.unwrap_or(end),
            duration,
            discard: discard.clamp(-duration, duration),
            content: self.content,
            damaged: true,
        };
        if let Some(at) = at {
            let before = [self.last, self.unread.last];
            let mut before = before.iter().flatten();
            self.repeated = before.any(|last| packet.repeats(last, self.tick));
            // A timestamp far away says nothing.
            if self.repeated || !(-MAX_BACK..=MAX_AHEAD).contains(&(at - end)) {
                return if !self.repeated {
                    self.append(packet)
                };
            }
            self.count_padding(at);
            let end = self.next + self.unread.samples;
            let jitter = match self.unread.last {
                Some(_) => self.tick,
                None => self.jitter(duration),
            };
            let ahead = at - end;
            packet.start = end;
            if ahead.abs() > jitter {
                // Packets are missing before it, or it is late.
                packet.start += (ahead + UNIT / 2).div_euclid(UNIT) * UNIT;
                match self.unread.last {
                    // The last one was shorter than it seemed.
                    Some(last) if ahead < 0 && packet.said > last.said => {
                        packet.start = packet.start.max(last.start);
                        self.end_unread(packet.start);
                    }
                    _ if ahead < 0 && packet.start + packet.kept() <= end => {
                        self.repeated = true;
                        return;
                    }
                    _ => {}
                }
            }
        }
        self.append(packet);
    }

    /// Lets an unreadable packet follow the others.
    fn append(&mut self, packet: Placed) {
        let unread = &mut self.unread;
        let start = packet.start - self.next;
        let audio = start - packet.discard.min(0);
        let end = start + packet.kept();
        unread.discarded.add(start.max(unread.samples), audio);
        if audio.max(unread.samples) < end {
            unread.audible = end;
        } else if start > unread.samples {
            // Only what is missing before it.
            unread.audible = start;
        }
        unread.samples = end.max(unread.samples);
        unread.last = Some(packet);
        self.padding = packet.discard.max(0);
    }

    /// Takes back the time of unreadable packets from a position on.
    fn end_unread(&mut self, position: i64) {
        let unread = &mut self.unread;
        unread.samples = (position - self.next).max(0);
        unread.audible = unread.audible.min(unread.samples);
        unread.discarded.truncate(unread.samples);
        self.padding = 0;
    }

    /// How long the unreadable packets before a readable one at `at` last, if
    /// that agrees with its timestamp.
    fn after_unread(&mut self, at: i64, packet: &Placed) -> Option<i64> {
        let last = self.unread.last?;
        if packet.repeats(&last, self.tick) {
            // A good copy takes the place of a damaged one.
            self.end_unread(last.start);
        }
        self.count_padding(at);
        // This holds even if packets shorter than a tick share a timestamp.
        let samples = self.unread.samples;
        (samples > 0 && (at - self.next - samples).abs() < self.tick).then_some(samples)
    }

    /// Timestamps may count the samples discarded at the end of the last packet
    /// or not. If the one at `at` seems to, they get their time.
    fn count_padding(&mut self, at: i64) {
        let ahead = at - self.next - self.unread.samples;
        if (ahead - self.padding).abs() < ahead.abs() {
            let unread = &mut self.unread;
            if unread.last.is_some() {
                let end = unread.samples + self.padding;
                unread.discarded.add(unread.samples, end);
                unread.samples = end;
            } else {
                self.next += self.padding;
            }
            self.padding = 0;
        }
    }

    /// Where a packet has to be compared with the timeline, if at all, and where
    /// its block says it is.
    fn times(&self, timestamp_ns: Option<i64>) -> (Option<i64>, Option<i64>) {
        let at = timestamp_ns.map(|ns| samples_from_ns(ns) - self.delay);
        let said = at.or(self.said);
        (if self.repeated { said } else { at }, said)
    }

    fn jitter(&self, duration: i64) -> i64 {
        let last = self.last.map_or(duration, |l| l.duration);
        let half = last.min(duration) / 2;
        half.clamp(UNIT / 2, MAX_JITTER).max(self.tick)
    }

    /// Places a packet of `duration` samples, the last `discard` of which are to
    /// be discarded, or if that is negative the first. `self` then stands for the
    /// time after it.
    pub fn place(&mut self, timestamp_ns: Option<i64>, duration: i64, discard: i64) -> Step {
        let (at, said) = self.times(timestamp_ns);
        let mut packet = Placed {
            start: self.next,
            said: said.unwrap_or(self.next),
            duration,
            discard,
            content: self.content,
            damaged: false,
        };
        let before = (self.next, self.padding, self.unread);
        let step = match self.anchor {
            Some(anchor) => self.begin(anchor, said, &packet),
            None => self.follow(at, &packet),
        };
        packet.start = step.start;
        packet.said = said.unwrap_or(step.start);
        self.said = said.map(|at| at + duration);
        self.repeated = matches!(step.arrival, Arrival::Duplicate | Arrival::Late);
        if step.arrival.is_dropped() {
            (self.next, self.padding, self.unread) = before;
        } else {
            self.next = step.start + packet.kept();
            self.padding = discard.max(0);
            self.unread = Unread::default();
        }
        if step.decodes() {
            self.last = Some(packet);
            self.anchor = None;
        }
        if step.arrival == Arrival::Outlier {
            // The rest of its block is taken to follow the packets before.
            self.said = None;
        } else {
            self.outlier = None;
        }
        step
    }

    fn begin(&mut self, anchor: Anchor, at: Option<i64>, packet: &Placed) -> Step {
        let duration = packet.duration;
        let guess = at.and_then(|at| self.after_unread(at, packet));
        let mut converged = true;
        let start = match (anchor, at) {
            // Nothing is known that could correct the first timestamp.
            (Anchor::Start, Some(at)) => at,
            (_, Some(at)) => match guess {
                Some(unread) => self.next + unread,
                None => self.locate(at),
            },
            (Anchor::Start, None) => -self.delay,
            (Anchor::Seek { located: true, .. }, None) => self.next,
            (Anchor::Free, None) => self.next + self.unread.samples,
            (Anchor::Seek { .. }, None) => return at_once(Arrival::Untimed, 0),
        };
        match anchor {
            Anchor::Start => self.set_origin(start),
            Anchor::Seek { target, .. } => {
                if start + duration <= target - self.preroll.max(USEFUL_PREROLL) {
                    self.anchor = Some(Anchor::Seek {
                        target,
                        located: true,
                    });
                    return at_once(Arrival::Skipped, start);
                }
                converged = start <= (target - self.preroll).max(self.beginning());
            }
            Anchor::Free => {}
        }
        // The beginning of a track is no audio, even if its timestamps are
        // positive (RFC 7845 section 4.5) or its first packet was unreadable.
        // After a discontinuity a position says less.
        if let Some(origin) = self.origin {
            if start == origin || (start > origin && anchor != Anchor::Free) {
                self.floor = self.floor.max(origin + self.pre_skip);
            }
        }
        at_once(Arrival::Started { converged }, start)
    }

    /// The track begins at `start`, and all packets lie on a grid from there.
    fn set_origin(&mut self, start: i64) {
        self.origin = Some(start);
        self.phase = start.rem_euclid(UNIT);
        if self.anchor == Some(Anchor::Start) {
            self.floor = (start + self.pre_skip).max(0);
        }
    }

    /// Position of a packet that nothing but its timestamp tells.
    fn locate(&mut self, at: i64) -> i64 {
        // This is the first packet of the track if none fits before it, whatever
        // came first until now.
        let new = self.origin.is_none_or(|origin| at + self.tick < origin);
        if new && at + self.delay < UNIT {
            self.set_origin(at);
        }
        self.snap(at)
    }

    fn follow(&mut self, at: Option<i64>, packet: &Placed) -> Step {
        let duration = packet.duration;
        let Some(at) = at else {
            return self.joined(self.unread.samples);
        };
        let last = self.last.unwrap_or(Placed {
            start: self.next - duration,
            said: self.next - duration,
            ..*packet
        });
        if packet.repeats(&last, self.tick) {
            return at_once(Arrival::Duplicate, 0);
        }
        if let Some(unread) = self.after_unread(at, packet) {
            return self.joined(unread);
        }
        self.count_padding(at);
        let ahead = at - self.next;
        let jitter = if self.unread.samples > 0 {
            self.tick
        } else {
            self.jitter(duration)
        };
        if ahead.abs() <= jitter {
            self.joined(0)
        } else if !(-MAX_BACK..=MAX_AHEAD).contains(&ahead) {
            self.far(at, duration, jitter)
        } else if ahead > 0 {
            self.joined(self.quantize(ahead, [last.duration, duration]))
        } else if ahead + duration <= self.tick {
            let same = (at - last.start).abs() <= jitter && duration == last.duration;
            let arrival = if same {
                Arrival::Duplicate
            } else {
                Arrival::Late
            };
            at_once(arrival, 0)
        } else {
            at_once(Arrival::Overlapping, self.snap(at))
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
            discarded: self.unread.discarded,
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
            return at_once(Arrival::Jumped, self.snap(at));
        }
        self.outlier = Some(Outlier {
            expected: at + duration,
            packets,
            samples,
        });
        at_once(Arrival::Outlier, 0)
    }

    /// Removes rounding from a time that nothing else confirms. All packets
    /// start a multiple of 2.5 ms after the first, which is finer than common
    /// container ticks. So positions after a seek are those of playback from
    /// the start.
    fn snap(&mut self, at: i64) -> i64 {
        let off = (at - self.phase + UNIT / 2).rem_euclid(UNIT) - UNIT / 2;
        // Rounding changes less than a whole tick, so a grid that is only
        // assumed is wrong if it is as far away.
        let limit = self.tick - i64::from(self.origin.is_none());
        if off.abs() <= limit {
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

/// Nothing is missing before the packet.
fn at_once(arrival: Arrival, start: i64) -> Step {
    Step {
        arrival,
        start,
        lost: 0,
        discarded: Discarded::default(),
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
        t.skip_unreadable(None, None, 0);
        t.skip_unreadable(None, Some(480), 0);
        let step = t.place(None, 960, 0);
        assert_eq!((step.arrival, step.start), (AfterLoss(1440), 6240 - 312));
        // A timestamp knows better, even for a short packet.
        t.skip_unreadable(None, Some(960), 0);
        let step = t.place(Some(153 * MS - MS / 2), 960, 0);
        assert_eq!((step.arrival, step.start), (AfterLoss(120), 7320 - 312));
        t.skip_unreadable(None, None, 0);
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
                    2 => {
                        let at = Some(ends[random.below(7)]);
                        t.skip_unreadable(at, Some(5760), random.below(5761) as i64);
                    }
                    _ => {
                        t.place(Some(ends[random.below(7)]), 5760, random.below(5761) as i64);
                    }
                }
            }
        }
    }

    #[test]
    fn the_first_timestamp_is_kept() {
        for skip in [0, 312] {
            for ms in 0..=25 {
                for rounding in 0..3 {
                    let from = 48 * ms - i64::from(skip);
                    let mut t = timeline(skip, 1_000_000);
                    let step = t.place(Some(ms * MS), 120, 0);
                    assert_eq!((step.arrival, step.start), (started(), from), "{ms} ms");
                    assert_eq!(t.floor(), 48 * ms);
                    let at = |i| Some(ms * MS + stamp(120 * i, MS, rounding));
                    for i in 1..500 {
                        let step = t.place(at(i), 120, 0);
                        assert_eq!((step.arrival, step.start), (Continued, from + 120 * i));
                    }
                    // Seeks find the same positions.
                    for i in 0..500 {
                        t.seek(from + 120 * i + 50);
                        assert_eq!(t.place(at(i), 120, 0).start, from + 120 * i);
                    }
                }
            }
        }
    }

    #[test]
    fn a_seek_before_the_first_packet_finds_the_start_of_the_track() {
        // No packet can come before one in the first 2.5 ms.
        for ms in 0..=2 {
            let mut t = timeline(312, 1_000_000);
            t.seek(0);
            let step = t.place(Some(ms * MS), 960, 0);
            assert_eq!((step.arrival, step.start), (started(), 48 * ms - 312));
            assert_eq!(t.floor(), 48 * ms);
            t.seek(48_000);
            assert_eq!(
                t.place(Some((900 + ms) * MS), 960, 0).start,
                43_200 + 48 * ms - 312
            );
        }
        // 4 ms is no multiple of 2.5 ms, however it was rounded.
        let mut t = timeline(0, 1_000_000);
        t.seek(0);
        assert_eq!(t.place(Some(4 * MS), 960, 0).start, 192);
    }

    #[test]
    fn repeated_packets_with_padding_are_dropped() {
        for scale in [1000, 1_000_000, 10_000_000] {
            for rounding in 0..3 {
                for duration in [480, 960, 2880] {
                    for padding in (0..=duration - 480).step_by(60) {
                        for counted in [false, true] {
                            let what = (scale, rounding, duration, padding, counted);
                            let mut t = timeline(0, scale as u64);
                            let first = Some(stamp(4800, scale, rounding));
                            t.place(Some(stamp(4800 - duration, scale, rounding)), duration, 0);
                            t.place(first, duration, padding);
                            for again in [padding, 0] {
                                let step = t.place(first, duration, again);
                                assert_eq!(step.arrival, Duplicate, "{what:?}");
                            }
                            // What follows is where it is without the repetition.
                            let next = 4800 + duration - if counted { 0 } else { padding };
                            let step = t.place(Some(stamp(next, scale, rounding)), duration, 0);
                            if padding == 0 || (padding >= 240 && scale < 10_000_000) {
                                let got = (step.arrival, step.start);
                                assert_eq!(got, (Continued, next), "{what:?}");
                            } else {
                                // Rounding hides which of the two it is.
                                assert!(!step.arrival.is_dropped(), "{what:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn equal_timestamps_from_rounding_are_no_repetition() {
        // Four packets of 2.5 ms share each tick of 10 ms.
        let mut t = timeline(0, 10_000_000);
        for i in 0..400 {
            let step = t.place(Some(stamp(120 * i, 10_000_000, 0)), 120, 0);
            assert_eq!(step.start, 120 * i);
            assert!(!step.arrival.is_dropped());
        }
    }

    #[test]
    fn a_repeated_block_with_several_frames_is_dropped_whole() {
        for (padding, last) in [(0, Duplicate), (480, Duplicate)] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            let block = [(Some(20 * MS), 0), (None, 0), (None, padding)];
            for (i, (at, padding)) in block.into_iter().enumerate() {
                assert_eq!(t.place(at, 960, padding).start, 960 * (i as i64 + 1));
            }
            let again = block.map(|(at, padding)| t.place(at, 960, padding).arrival);
            assert_eq!(again, [Late, Late, last]);
            let step = t.place(Some(80 * MS - padding * 62_500 / 3), 960, 0);
            assert_eq!((step.arrival, step.start), (Continued, 3840 - padding));
        }
    }

    #[test]
    fn short_unreadable_packets_share_a_timestamp() {
        // Four packets of 2.5 ms share each tick of 10 ms. None is lost, whether
        // it can be read or not.
        for rounding in 0..3 {
            for period in [1, 2, 3, 7] {
                let mut t = timeline(0, 10_000_000);
                for i in 0..400 {
                    let at = Some(stamp(120 * i, 10_000_000, rounding));
                    if i % 7 >= period {
                        assert_eq!(t.place(at, 120, 0).start, 120 * i, "{rounding} {period}");
                    } else {
                        t.skip_unreadable(at, Some(120), 0);
                        let (start, frames) = t.unread();
                        assert_eq!(start + frames, 120 * (i + 1), "{rounding} {period}");
                    }
                }
            }
        }
    }

    #[test]
    fn timestamps_of_unreadable_packets_may_count_padding_or_not() {
        for counted in [false, true] {
            // Which of the packets can be read.
            for good in 0..8 {
                let mut t = timeline(0, 1_000_000);
                let (mut at, mut end) = (0, 0);
                for i in 0..3 {
                    if good >> i & 1 == 1 {
                        assert_eq!(t.place(Some(at * MS), 960, 480).start, 48 * at);
                    } else {
                        t.skip_unreadable(Some(at * MS), Some(960), 480);
                    }
                    end = 48 * at + 480;
                    at += if counted { 20 } else { 10 };
                }
                let (start, frames) = t.unread();
                assert_eq!(start + frames, end, "{counted} {good}");
                assert_eq!(t.place(Some(at * MS), 960, 0).start, 48 * at);
            }
        }
    }

    #[test]
    fn a_stray_timestamp_after_padding_changes_nothing() {
        for damaged in [false, true] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            if damaged {
                t.skip_unreadable(Some(20 * MS), Some(960), 480);
            } else {
                t.place(Some(20 * MS), 960, 480);
            }
            assert_eq!(t.place(Some(3_600_000 * MS), 960, 0).arrival, Outlier);
            assert_eq!(t.place(Some(30 * MS), 960, 0).start, 1440);
        }
    }

    #[test]
    fn packets_with_other_contents_are_no_repetition() {
        // Each keeps 60 of 120 samples, and four or more share a timestamp.
        for damaged in [false, true] {
            for discard in [60, -60] {
                let mut t = timeline(0, 10_000_000);
                let kept = 120 - discard.max(0);
                for i in 0..100 {
                    let at = Some(stamp(kept * i, 10_000_000, 0));
                    for copy in 0..2 {
                        t.identify(i as u64);
                        if damaged {
                            t.skip_unreadable(at, Some(120), discard);
                            assert_eq!(t.unread(), (0, kept * (i + 1)), "{copy}");
                        } else {
                            let step = t.place(at, 120, discard);
                            assert_eq!(step.arrival == Duplicate, copy == 1);
                            assert!(copy == 1 || step.start == kept * i);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_loss_knows_what_is_discarded() {
        let mut random = Random::new(9);
        for _ in 0..2000 {
            let mut d = Discarded::default();
            let mut silent = [false; 400];
            let mut at = 0;
            let count = random.below(2 * MAX_DISCARDED);
            for _ in 0..count {
                let from = at + random.below(12);
                at = from + random.below(12);
                d.add(from as i64, at as i64);
                silent[from..at].fill(true);
            }
            if random.below(2) == 0 {
                let end = random.below(400);
                d.truncate(end as i64);
                silent[end..].fill(false);
            }
            let from = random.below(400);
            let to = from + random.below(400 - from);
            let mut heard = [false; 400];
            for (a, b) in d.audible(from as i64, to as i64) {
                assert!(from as i64 <= a && a < b && b <= to as i64);
                heard[a as usize..b as usize].fill(true);
            }
            for i in from..to {
                assert!(!(heard[i] && silent[i]));
                assert!(heard[i] || silent[i] || count > MAX_DISCARDED);
            }
        }
    }

    #[test]
    fn timestamps_correct_a_wrong_duration_of_an_unreadable_packet() {
        // The second of five unreadable packets of 20 ms claims to last 120 ms,
        // or 2.5 ms.
        for wrong in [5760, 120] {
            for discard in [0, -480] {
                let mut t = timeline(0, 1_000_000);
                t.place(Some(0), 960, 0);
                for i in 1..=5 {
                    let duration = if i == 2 { wrong } else { 960 };
                    let discard = if i == 2 { discard } else { 0 };
                    t.skip_unreadable(Some(20 * i * MS), Some(duration), discard);
                }
                assert_eq!(t.unread(), (960, 5 * 960), "{wrong} {discard}");
                // Repetitions and late packets still add nothing.
                for i in [5, 3, 1, 5] {
                    t.skip_unreadable(Some(20 * i * MS), Some(960), 0);
                    assert_eq!(t.unread(), (960, 5 * 960), "{wrong} {discard}");
                }
                let step = t.place(Some(120 * MS), 960, 0);
                assert_eq!((step.arrival, step.start), (AfterLoss(4800), 5760));
            }
        }
    }

    #[test]
    fn a_wrong_duration_neither_hides_a_repetition_nor_stays_audible() {
        // The same packet, whose damage makes it look longer or shorter.
        for wrong in [5760, 120] {
            for first in [960, wrong] {
                let mut t = timeline(0, 1_000_000);
                t.place(Some(0), 960, 0);
                t.skip_unreadable(Some(20 * MS), Some(first), 0);
                t.skip_unreadable(Some(20 * MS), Some(960 + wrong - first), 0);
                assert_eq!(t.unread(), (960, first));
            }
            // Nor does it if the other copy can be read.
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            t.place(Some(20 * MS), 960, 0);
            t.skip_unreadable(Some(20 * MS), Some(wrong), 0);
            assert_eq!(t.unread(), (1920, 0));
        }
        // All of the packet that shows the mistake is discarded.
        for discard in [960, -960] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            t.skip_unreadable(Some(20 * MS), Some(5760), 0);
            t.skip_unreadable(Some(40 * MS), Some(960), discard);
            assert_eq!(t.unread(), (960, 960));
        }
    }

    #[test]
    fn an_overlapping_unreadable_packet_can_be_taken_back() {
        // It starts within the last readable packet. What comes next shows that
        // it was shorter, and is discarded or not.
        for discard in [0, 960, -960] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            t.skip_unreadable(Some(5 * MS), Some(960), 0);
            assert_eq!(t.unread(), (960, 240));
            t.skip_unreadable(Some(10 * MS), Some(960), discard);
            let audible = if discard == 0 { 480 } else { 0 };
            assert_eq!(t.unread(), (960, audible), "{discard}");
            assert!(t.unread.samples >= 0);
        }
    }

    #[test]
    fn different_damaged_packets_are_no_repetition() {
        for (ids, want) in [([11, 11], 12), ([11, 22], 24)] {
            let mut t = timeline(0, 1_000_000);
            for id in ids {
                t.identify(id);
                t.skip_unreadable(Some(0), Some(960), 948);
            }
            assert_eq!(t.unread(), (0, want), "{ids:?}");
        }
        // The same as if both could be read.
        let mut t = timeline(0, 1_000_000);
        for (id, start) in [(11, 0), (22, 12)] {
            t.identify(id);
            assert_eq!(t.place(Some(0), 960, 948).start, start);
        }
        assert_eq!(t.place(Some(0), 960, 948).arrival, Duplicate);
    }

    #[test]
    fn other_damage_of_one_packet_adds_less_than_two_ticks() {
        // Bytes cannot tell many damaged copies of one packet from many packets,
        // but their timestamps limit the difference.
        for padding in [948, 959, 913] {
            let mut t = timeline(0, 1_000_000);
            t.place(Some(0), 960, 0);
            for id in 1..1000 {
                t.identify(id);
                t.skip_unreadable(Some(20 * MS), Some(960), padding);
                assert!(t.unread().1 < 96 + UNIT / 2, "{padding} {id}");
            }
            let step = t.place(Some(40 * MS), 960, 0);
            assert!((step.start - 1920).abs() <= 48, "{padding} {step:?}");
        }
        // With a tick or more left, equal timestamps leave no doubt.
        let mut t = timeline(0, 1_000_000);
        for id in 0..9 {
            t.identify(id);
            t.skip_unreadable(Some(0), Some(960), 912);
        }
        assert_eq!(t.unread(), (0, 48));
    }

    #[test]
    fn a_readable_copy_replaces_a_damaged_one_despite_other_bytes() {
        for good_first in [false, true] {
            // Other padding is another packet.
            for (padding, copy) in [(948, true), (947, false)] {
                let mut t = timeline(0, 1_000_000);
                let mut end = 0;
                for good in [good_first, !good_first] {
                    t.identify(u64::from(good));
                    let padding = if good { 948 } else { padding };
                    if good {
                        t.place(Some(0), 960, padding);
                    } else {
                        t.skip_unreadable(Some(0), Some(960), padding);
                    }
                    let (next, unread) = t.unread();
                    end = next + unread;
                }
                let want = if copy { 12 } else { 25 };
                assert_eq!(end, want, "{good_first} {padding}");
            }
        }
    }
}
