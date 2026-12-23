//! Which position is heard now, from what was written to a sound device and how
//! much of it the device has consumed. Time is counted in frames at 48 kHz.
//! Nothing here reads a real clock. The caller supplies the time.

use super::time::{ns_from_samples, samples_from_ns};
use std::collections::VecDeque;

/// Stretches that may wait in the device before neighbors are joined.
const MAX_SPANS: usize = 2048;
/// How late the position may be at first within joined stretches: 1 ms.
const MIN_LAG: u64 = 48;
/// Times that the device may have run empty within the latency.
const MAX_TAILS: usize = 64;

/// Frames written one after another: audio, then others during which the
/// position stands still. Only the first one that waits may have no audio.
#[derive(Debug, Clone, Copy)]
struct Span {
    /// Position of the first frame of the audio.
    position: i64,
    audio: u64,
    /// Filler, which belongs to no position, such as silence during an underrun,
    /// and the audio of joined stretches.
    still: u64,
    /// Frames of that audio, and the position after the last of them. It is not
    /// known where in `still` they are, so the position gets there at the end.
    joined: Option<(u64, i64)>,
}

impl Span {
    fn new(position: Option<i64>, frames: u64) -> Self {
        let audio = if position.is_some() { frames } else { 0 };
        Self {
            position: position.unwrap_or(0),
            audio,
            still: frames - audio,
            joined: None,
        }
    }

    /// Position after its audio, joined or not.
    fn end(&self) -> i64 {
        let own = self.position.saturating_add_unsigned(self.audio);
        self.joined.map_or(own, |(_, end)| end)
    }

    /// Adds frames if that loses nothing.
    fn extend(&mut self, position: Option<i64>, frames: u64) -> bool {
        match position {
            None => self.still += frames,
            Some(position) if self.still == 0 && self.end() == position => self.audio += frames,
            _ => return false,
        }
        true
    }

    /// Takes in the stretch behind it, unless that could make the position late
    /// by more than `lag` frames of audio. It is never early.
    fn join(&mut self, next: &Self, lag: u64) -> bool {
        let of = |span: &Self| span.joined.map_or(0, |(frames, _)| frames);
        let late = of(self).saturating_add(of(next)).saturating_add(next.audio);
        if late > lag {
            return false;
        }
        self.still += next.audio + next.still;
        self.joined = Some((late, next.end()));
        true
    }
}

/// What is heard at some time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Position in samples at 48 kHz.
    pub position: i64,
    /// Whether the position is advancing. It stands still during a pause, an
    /// underrun and filler, and while it waits because the device turned out to
    /// be behind it, such as after a change to a longer latency. It also waits,
    /// and then catches up at once, where more than 2048 stretches of audio and
    /// filler were on their way to the ear.
    pub running: bool,
    /// Frames that were written but not heard yet.
    pub pending: u64,
}

impl ClockReading {
    /// Presentation time, for the comparison with video frames.
    pub fn position_ns(&self) -> i64 {
        ns_from_samples(self.position).unwrap_or(i64::MAX)
    }
}

/// A moment with the frames that the device had consumed then. From there on
/// time is assumed to pass at the nominal rate.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    at: i64,
    consumed: u64,
    latency: u64,
}

impl Anchor {
    fn consumed(&self, now_ns: i64) -> u64 {
        let passed = samples_from_ns(now_ns.saturating_sub(self.at)).max(0);
        self.consumed.saturating_add(passed as u64)
    }

    /// Frames that have reached the ear, negative during the latency before the
    /// first one.
    fn heard(&self, now_ns: i64) -> i64 {
        let consumed = i64::try_from(self.consumed(now_ns)).unwrap_or(i64::MAX);
        consumed.saturating_sub_unsigned(self.latency)
    }
}

/// Position of playback. It never goes back unless the audio itself does.
///
/// A device that has run empty starts again at an unknown time after the next
/// `write`. Until a report tells, the clock takes the first call with a time
/// after that `write` for it. So `read` right after writing to a device that may
/// be empty gives the best result.
#[derive(Debug, Clone)]
pub struct AudioClock {
    spans: VecDeque<Span>,
    /// Frames written since the last flush, and those of them already heard.
    written: u64,
    heard: u64,
    /// Position after the last frame that was heard and had one.
    position: i64,
    /// Frames consumed since the last flush according to the last report.
    consumed: u64,
    /// The last report, or a later start of the empty device.
    anchor: Option<Anchor>,
    /// Frames of `written` that the device certainly had before it could run
    /// empty. It may have been empty before it got the others.
    supplied: u64,
    /// Stretches before the device ran empty that may still be on their way to
    /// the ear: the anchor of each and the frames up to its end.
    tails: VecDeque<(Anchor, u64)>,
    /// Frames between consumption by the device and the ear.
    latency: u64,
    paused: bool,
}

impl AudioClock {
    pub fn new(position: i64) -> Self {
        Self {
            spans: VecDeque::new(),
            written: 0,
            heard: 0,
            position,
            consumed: 0,
            anchor: None,
            supplied: 0,
            tails: VecDeque::new(),
            latency: 0,
            paused: false,
        }
    }

    /// The device has been emptied and continues at `position`. Its count of
    /// consumed frames starts again from zero.
    pub fn flush(&mut self, position: i64) {
        *self = Self {
            spans: std::mem::take(&mut self.spans),
            latency: self.latency,
            paused: self.paused,
            ..Self::new(position)
        };
        self.spans.clear();
    }

    /// Notes frames written to the device, with the position of the first, or
    /// `None` for filler.
    pub fn write(&mut self, position: Option<i64>, frames: u64) {
        if frames == 0 {
            return;
        }
        self.written += frames;
        let last = self.spans.back_mut();
        if last.is_some_and(|last| last.extend(position, frames)) {
            return;
        }
        if self.spans.len() >= MAX_SPANS {
            self.join_spans();
        }
        self.spans.push_back(Span::new(position, frames));
    }

    /// Joins neighbors until half of the room is free. That many stretches wait
    /// only if the device says nothing or is very far behind, so none of them
    /// can be taken for heard. The number of frames stays exact, and so is the
    /// position again whenever a joined stretch is over.
    fn join_spans(&mut self) {
        let mut lag = MIN_LAG;
        while self.spans.len() > MAX_SPANS / 2 {
            let mut last = 0;
            for i in 1..self.spans.len() {
                let next = self.spans[i];
                if !self.spans[last].join(&next, lag) {
                    last += 1;
                    self.spans[last] = next;
                }
            }
            self.spans.truncate(last + 1);
            lag = lag.saturating_mul(2);
        }
    }

    /// Sets the delay behind consumption, such as that of a wireless speaker,
    /// from the next report on.
    pub fn set_latency(&mut self, frames: u64) {
        self.latency = frames;
    }

    /// The device has consumed `consumed` frames since the last flush.
    pub fn report(&mut self, consumed: u64, now_ns: i64) {
        let consumed = consumed.min(self.written);
        self.observe(now_ns);
        // Without progress the last report remains the better anchor. A device
        // that has consumed everything still plays through its latency.
        if consumed > self.consumed {
            self.consumed = consumed;
            self.supplied = self.written;
            self.anchor = Some(Anchor {
                at: now_ns,
                consumed,
                latency: self.latency,
            });
            self.hear(consumed.saturating_sub(self.latency));
        } else if let Some(anchor) = &mut self.anchor {
            anchor.latency = self.latency;
        }
    }

    /// The device stops consuming.
    pub fn pause(&mut self, now_ns: i64) {
        if !self.paused {
            self.advance(now_ns);
            self.anchors().for_each(|a| {
                a.consumed = a.consumed(now_ns);
                a.at = now_ns;
            });
            self.paused = true;
        }
    }

    /// The device consumes again.
    pub fn resume(&mut self, now_ns: i64) {
        if self.paused {
            self.paused = false;
            self.anchors().for_each(|a| a.at = now_ns);
        }
    }

    fn anchors(&mut self) -> impl Iterator<Item = &mut Anchor> {
        let tails = self.tails.iter_mut().map(|(anchor, _)| anchor);
        self.anchor.iter_mut().chain(tails)
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// What is heard at `now_ns`, estimated from the last report.
    pub fn read(&mut self, now_ns: i64) -> ClockReading {
        self.advance(now_ns);
        let next = self.spans.front();
        ClockReading {
            position: self.position,
            running: !self.paused && self.is_advancing(now_ns) && next.is_some_and(|s| s.audio > 0),
            pending: self.written - self.heard,
        }
    }

    /// Whether the next frame is on its way to the ear. It is not while the
    /// latency before a start passes, nor while the position waits because it was
    /// ahead of a report or of a longer latency.
    fn is_advancing(&self, now_ns: i64) -> bool {
        let heard = self.heard;
        let tails = self.tails.iter().filter(|(_, end)| *end > heard);
        let mut anchors = tails.map(|(anchor, _)| anchor).chain(&self.anchor);
        anchors.any(|a| a.heard(now_ns) >= heard as i64)
    }

    /// Whether frames that have a position are still to be heard at `now_ns`.
    pub fn has_audio(&mut self, now_ns: i64) -> bool {
        self.advance(now_ns);
        self.spans.iter().any(|s| s.audio > 0)
    }

    fn advance(&mut self, now_ns: i64) {
        self.observe(now_ns);
        if let (Some(anchor), false) = (self.anchor, self.paused) {
            let mut heard = anchor.heard(now_ns);
            for (tail, end) in &self.tails {
                heard = heard.max(tail.heard(now_ns).min(*end as i64));
            }
            self.hear(heard.max(0) as u64);
            while self.tails.front().is_some_and(|(_, end)| *end < self.heard) {
                self.tails.pop_front();
            }
        }
    }

    /// Notices that the device may have been empty before the last frames were
    /// written, and lets time for them begin now.
    fn observe(&mut self, now_ns: i64) {
        let (Some(anchor), false) = (self.anchor, self.paused) else {
            return;
        };
        if self.written > self.supplied {
            if anchor.consumed(now_ns) > self.supplied {
                if self.tails.len() == MAX_TAILS {
                    self.tails.pop_front();
                }
                self.tails.push_back((anchor, self.supplied));
                self.anchor = Some(Anchor {
                    at: now_ns,
                    consumed: self.supplied,
                    ..anchor
                });
            }
            self.supplied = self.written;
        }
    }

    /// Moves on to frame `until`, but never back or past the last one.
    fn hear(&mut self, until: u64) {
        let mut left = until.min(self.written).saturating_sub(self.heard);
        self.heard += left;
        while left > 0 {
            let Some(span) = self.spans.front_mut() else {
                break;
            };
            let n = left.min(span.audio);
            if n > 0 {
                span.audio -= n;
                span.position = span.position.saturating_add_unsigned(n);
                self.position = span.position;
                left -= n;
            }
            let n = left.min(span.still);
            span.still -= n;
            left -= n;
            if span.audio + span.still == 0 {
                if let Some((_, end)) = span.joined {
                    self.position = end;
                }
                self.spans.pop_front();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::celt::Random;
    use super::*;

    const MS: i64 = 1_000_000;

    #[test]
    fn position_follows_reports_and_time() {
        let mut c = AudioClock::new(1000);
        c.write(Some(1000), 4800);
        // The device has not started.
        let start = c.read(5 * MS);
        assert_eq!(
            (start.position, start.running, start.pending),
            (1000, false, 4800)
        );
        c.report(480, 20 * MS);
        assert_eq!(c.read(20 * MS).position, 1480);
        assert_eq!(c.read(25 * MS).position, 1720);
        assert!(c.read(25 * MS).running);
        // A late report does not turn time back.
        c.report(600, 26 * MS);
        assert_eq!(c.read(26 * MS).position, 1720);
        assert_eq!(c.read(30 * MS).position, 1792);
        assert_eq!(c.read(29 * MS).position, 1792);
        // Nothing is heard that was not written.
        let end = c.read(500 * MS);
        assert_eq!((end.position, end.running, end.pending), (5800, false, 0));
        assert_eq!(end.position_ns(), 120_833_333);
    }

    #[test]
    fn latency_delays_the_position_to_the_very_end() {
        let mut c = AudioClock::new(0);
        c.set_latency(4800);
        c.write(Some(0), 9600);
        for i in 1..=20 {
            c.report(480 * i, i as i64 * 10 * MS);
            let want = (480 * i as i64 - 4800).max(0);
            assert_eq!(c.read(i as i64 * 10 * MS).position, want);
        }
        // The device has nothing left and keeps saying so.
        for i in 21..=40 {
            c.report(9600, i * 10 * MS);
            assert_eq!(c.read(i * 10 * MS).position, (480 * i - 4800).min(9600));
        }
        assert_eq!(c.read(400 * MS).pending, 0);
        // More latency holds the position, less lets it catch up.
        let mut c = AudioClock::new(0);
        c.write(Some(0), 48_000);
        c.report(9600, 0);
        c.set_latency(480);
        c.report(9700, 0);
        assert_eq!(c.read(0).position, 9600);
        assert_eq!(c.read(20 * MS).position, 10_180);
    }

    #[test]
    fn filler_and_pauses_stop_the_position() {
        let mut c = AudioClock::new(0);
        c.write(Some(0), 480);
        c.write(None, 480);
        c.write(None, 480);
        c.write(Some(480), 4800);
        c.report(1, 0);
        for (ms, position, running) in [(5, 241, true), (15, 480, false), (29, 480, false)] {
            let r = c.read(ms * MS);
            assert_eq!((r.position, r.running), (position, running));
        }
        assert_eq!(c.read(40 * MS).position, 480 + 481);
        c.pause(50 * MS);
        for ms in [50, 60, 10_000] {
            let r = c.read(ms * MS);
            assert_eq!((r.position, r.running), (961 + 480, false));
        }
        c.resume(10_000 * MS);
        assert_eq!(c.read(10_010 * MS).position, 961 + 960);
        c.resume(20_000 * MS);
        assert_eq!(c.read(10_020 * MS).position, 961 + 1440);
    }

    #[test]
    fn a_flush_starts_over() {
        let mut c = AudioClock::new(0);
        c.write(Some(0), 4800);
        c.report(4800, 0);
        c.pause(0);
        c.flush(96_000);
        let r = c.read(MS);
        assert_eq!((r.position, r.pending, r.running), (96_000, 0, false));
        assert!(c.is_paused());
        c.resume(MS);
        // Old frames that the device cannot take back are filler.
        c.write(None, 100);
        c.write(Some(96_000), 1000);
        c.report(100, 2 * MS);
        assert_eq!(c.read(2 * MS).position, 96_000);
        c.report(200, 2 * MS);
        assert_eq!(c.read(2 * MS).position, 96_100);
    }

    #[test]
    fn a_silent_device_takes_no_memory() {
        let mut c = AudioClock::new(0);
        for i in 0..100_000 {
            c.write(Some(10 * i), 5);
        }
        assert!(c.spans.len() <= MAX_SPANS);
        c.report(u64::MAX, 0);
        assert_eq!(c.read(0).position, 999_995);
    }

    #[test]
    fn irregular_reports_never_turn_time_back() {
        let mut random = Random::new(4);
        let mut c = AudioClock::new(0);
        let (mut now, mut last, mut written) = (0, 0, 0);
        for _ in 0..100_000 {
            now += random.below(20_000_000) as i64;
            while written - samples_from_ns(now) < 4800 {
                c.write(Some(written), 480);
                written += 480;
            }
            if random.below(3) == 0 {
                // Consumed in blocks and reported late.
                let late = random.below(15_000_000) as i64;
                let consumed = samples_from_ns((now - late).max(0)) / 480 * 480;
                c.report(consumed as u64, now);
            }
            let r = c.read(now);
            assert!(r.position >= last);
            last = r.position;
            let error = samples_from_ns(now) - r.position;
            // Blocks of 10 ms, 15 ms late, and reports no more than some
            // hundred milliseconds apart.
            assert!((-1..=1200).contains(&error) || now < 1000 * MS, "{error}");
        }
    }

    #[test]
    fn nothing_is_heard_before_the_latency_has_passed() {
        let mut c = AudioClock::new(0);
        c.set_latency(4800);
        c.write(Some(0), 9600);
        c.report(480, 10 * MS);
        for (ms, position, running) in [
            (10, 0, false),
            (15, 0, false),
            (99, 0, false),
            (105, 240, true),
            (200, 4800, true),
        ] {
            let r = c.read(ms * MS);
            assert_eq!((r.position, r.running), (position, running), "{ms} ms");
        }
        // A pause before the first sound keeps the rest of the latency.
        let mut c = AudioClock::new(0);
        c.set_latency(4800);
        c.write(Some(0), 9600);
        c.report(480, 10 * MS);
        c.pause(15 * MS);
        assert_eq!(c.read(500 * MS).position, 0);
        c.resume(1000 * MS);
        for (ms, position) in [(1000, 0), (1085, 0), (1095, 480)] {
            assert_eq!(c.read(ms * MS).position, position, "{ms} ms");
        }
    }

    #[test]
    fn time_without_audio_is_not_made_up_for() {
        // Whether the clock was read while the device was empty, whether the
        // last report said that it was, or neither.
        for (consumed, read) in [(480, true), (480, false), (240, true), (240, false)] {
            let mut c = AudioClock::new(0);
            c.write(Some(0), 480);
            c.report(consumed, 10 * MS);
            if read {
                assert_eq!(c.read(1000 * MS).position, 480);
            }
            c.write(Some(480), 4800);
            let r = c.read(1000 * MS);
            assert_eq!((r.position, r.pending), (480, 4800), "{consumed} {read}");
            // From here on time passes, with or without a report.
            assert_eq!(c.read(1010 * MS).position, 960);
            c.report(1440, 1020 * MS);
            assert_eq!(c.read(1025 * MS).position, 1680);
        }
    }

    #[test]
    fn audio_after_a_gap_waits_for_the_latency_again() {
        let mut c = AudioClock::new(0);
        c.set_latency(4800);
        c.write(Some(0), 4800);
        c.report(4800, 100 * MS);
        // The device is empty, but what it took is still on its way.
        assert_eq!(c.read(150 * MS).position, 2400);
        c.write(Some(4800), 9600);
        for (ms, position, running) in [
            (150, 2400, true),
            (175, 3600, true),
            (200, 4800, false),
            (249, 4800, false),
            (260, 5280, true),
        ] {
            let r = c.read(ms * MS);
            assert_eq!((r.position, r.running), (position, running), "{ms} ms");
        }
    }

    /// A device that takes 48 frames each millisecond if it has them, and is
    /// heard `latency` milliseconds later.
    struct Device {
        latency: usize,
        written: u64,
        consumed: u64,
        /// Frames consumed by the end of each millisecond.
        history: Vec<u64>,
    }

    impl Device {
        fn step(&mut self) {
            self.consumed = self.written.min(self.consumed + 48);
            self.history.push(self.consumed);
        }

        fn heard(&self) -> i64 {
            let before = self.history.len().checked_sub(self.latency + 1);
            before.map_or(0, |i| self.history[i]) as i64
        }
    }

    #[test]
    fn a_clock_with_gaps_and_latency_is_never_early() {
        let mut worst = 0;
        for latency in [0, 5, 30, 100, 250] {
            // Whether the clock is read right after each write.
            for prompt in [true, false] {
                let mut random = Random::new(latency as u64);
                let mut c = AudioClock::new(0);
                c.set_latency(48 * latency as u64);
                let mut d = Device {
                    latency,
                    written: 0,
                    consumed: 0,
                    history: vec![],
                };
                let (mut idle, mut calm, mut starts, mut exact, mut last) = (0, 0, 0, 0, 0);
                for ms in 1..400_000 {
                    let now = ms * MS;
                    let empty = d.written == d.consumed;
                    if idle > 0 {
                        idle -= 1;
                        calm = 0;
                    } else if d.written - d.consumed < 48 * 20 {
                        // Sometimes the supply stops until the device is empty.
                        if random.below(25) == 0 {
                            idle = 25 + random.below(400);
                        } else {
                            let frames = 48 * (10 + random.below(30) as u64);
                            c.write(Some(d.written as i64), frames);
                            d.written += frames;
                            starts += i32::from(empty);
                            if prompt {
                                c.read(now - MS);
                            }
                        }
                    }
                    d.step();
                    calm += 1;
                    let reported = random.below(10) == 0;
                    if reported {
                        c.report(d.consumed, now);
                    }
                    if random.below(7) == 0 {
                        let r = c.read(now);
                        let late = d.heard() - r.position;
                        assert!(late >= 0, "{late} at {ms} ms, latency {latency}, {prompt}");
                        assert!(r.position >= last);
                        last = r.position;
                        // Exact with a report, once the last gap has passed the ear.
                        if reported && calm > latency + 20 {
                            exact += 1;
                            assert_eq!(late, 0, "{ms} ms, latency {latency}, {prompt}");
                        }
                        if prompt {
                            worst = worst.max(late);
                        }
                    }
                }
                assert!(starts > 300 && exact > 500, "{starts} {exact}");
            }
        }
        // Several gaps within the latency are the only thing that delays it.
        assert!(worst <= 48 * 250, "{worst}");
    }

    #[test]
    fn every_gap_within_the_latency_is_known() {
        // Blocks of 10 ms start at these times and are heard 100 ms later. The
        // device has nothing but the block that it plays.
        let starts = [0, 10, 40, 50, 65, 100, 110];
        for reads in [true, false] {
            let mut c = AudioClock::new(0);
            c.set_latency(4800);
            let right = |c: &mut AudioClock, ms: i64| {
                let played = starts.map(|s| (ms - 100 - s).clamp(0, 10));
                let playing = starts.iter().any(|s| (*s..s + 10).contains(&(ms - 100)));
                let r = c.read(ms * MS);
                let want = (48 * played.iter().sum::<i64>(), playing);
                assert_eq!((r.position, r.running), want, "{ms} ms");
            };
            for (i, start) in starts.into_iter().enumerate() {
                c.write(Some(480 * i as i64), 480);
                if reads {
                    right(&mut c, start);
                }
                c.report(480 * (i as u64 + 1), (start + 10) * MS);
            }
            // Without a reading at the start of a block only the reports tell.
            for ms in (120..=230).step_by(if reads { 1 } else { 5 }) {
                right(&mut c, ms);
            }
        }
        // The number of them is bounded.
        let mut c = AudioClock::new(0);
        c.set_latency(u64::MAX);
        for i in 0..1000 {
            c.write(Some(480 * i), 480);
            c.report(480 * (i as u64 + 1), 1000 * i * MS);
        }
        assert!(c.tails.len() <= MAX_TAILS);
    }

    /// Reads the clock and checks that `running` says whether the position
    /// changes with the next sample.
    fn read(c: &mut AudioClock, now_ns: i64) -> ClockReading {
        let r = c.read(now_ns);
        // Rounded up, so that a whole sample passes.
        let next = c.clone().read(now_ns + 20_834);
        assert_eq!(
            r.running,
            next.position != r.position,
            "{now_ns} ns: {r:?}, {next:?}"
        );
        r
    }

    #[test]
    fn a_position_that_waits_for_the_latency_is_not_running() {
        let mut c = AudioClock::new(0);
        c.write(Some(0), 48_000);
        c.report(9600, 0);
        c.set_latency(480);
        c.report(9700, 0);
        // 9220 frames have been heard with the new latency, which the position
        // reaches in 380/48 ms.
        for (ms, position, running) in [(0, 9600, false), (7, 9600, false), (8, 9604, true)] {
            let r = read(&mut c, ms * MS);
            assert_eq!((r.position, r.running), (position, running), "{ms} ms");
        }
        // Less latency is a step forward at once.
        c.set_latency(0);
        c.report(10_100, 9 * MS);
        let r = read(&mut c, 9 * MS);
        assert_eq!((r.position, r.running), (10_100, true));
    }

    #[test]
    fn a_new_latency_applies_with_the_next_report_even_at_the_end() {
        let mut c = AudioClock::new(0);
        c.set_latency(480);
        c.write(Some(0), 4800);
        c.report(4800, 100 * MS);
        assert_eq!(read(&mut c, 105 * MS).position, 4560);
        c.set_latency(4800);
        c.report(4800, 105 * MS);
        for (ms, position, running) in [(105, 4560, false), (194, 4560, false), (197, 4656, true)] {
            let r = read(&mut c, ms * MS);
            assert_eq!((r.position, r.running), (position, running), "{ms} ms");
        }
        assert_eq!(read(&mut c, 200 * MS).pending, 0);
    }

    #[test]
    fn running_tells_whether_the_position_advances() {
        for seed in 0..40 {
            let mut random = Random::new(seed);
            let mut c = AudioClock::new(0);
            // Up to 200 ppm fast or slow.
            let rate = 1_000_000 + [-200, 0, 200][seed as usize % 3];
            let (mut written, mut consumed, mut position) = (0u64, 0u64, 0i64);
            let (mut paused, mut last, mut rest) = (false, 0, 0i64);
            let mut states = [0; 2];
            for step in 1..20_000 {
                let now = step * MS + random.below(1000) as i64;
                if !paused {
                    rest += 48 * rate;
                    let n = (rest / 1_000_000) as u64;
                    rest %= 1_000_000;
                    consumed = written.min(consumed + n);
                }
                match random.below(400) {
                    0 => c.set_latency([0, 48, 480, 4800, 12_000][random.below(5)]),
                    1 => {
                        paused = !paused;
                        if paused {
                            c.pause(now);
                        } else {
                            c.resume(now);
                        }
                    }
                    2 if random.below(5) == 0 => {
                        position = random.below(1_000_000) as i64;
                        last = position;
                        (written, consumed) = (0, 0);
                        c.flush(position);
                    }
                    3..=30 if written < consumed + 4800 => {
                        // Sometimes too little and too late.
                        let n = 480 * (1 + random.below(20) as u64);
                        let audio = random.below(8) > 0;
                        c.write(audio.then_some(position), n);
                        position += if audio { n as i64 } else { 0 };
                        written += n;
                    }
                    31..=80 => c.report(consumed, now),
                    _ => {}
                }
                let r = read(&mut c, now);
                assert!(r.position >= last && r.position <= position);
                last = r.position;
                states[usize::from(r.running)] += 1;
            }
            assert!(states[0] > 1000 && states[1] > 1000, "{states:?}");
        }
    }

    #[test]
    fn latency_changes_are_exact_and_never_turn_time_back() {
        // Longer, shorter, longer than all that was heard, and none.
        let changes = [(0, 480), (200, 4800), (500, 960), (700, 24_000), (1500, 0)];
        let mut c = AudioClock::new(1000);
        c.write(Some(1000), 480_000);
        let (mut latency, mut reported, mut want) = (0, 0, 0);
        for ms in 1..3000 {
            if let Some((_, frames)) = changes.iter().find(|(at, _)| *at == ms - 1) {
                latency = *frames;
                c.set_latency(latency as u64);
            }
            let consumed = 48 * ms;
            if ms % 10 == 0 {
                c.report(consumed as u64, ms * MS);
                reported = latency;
            }
            if ms < 10 {
                continue;
            }
            // The position waits until the new latency has caught up with it.
            let heard = consumed - reported;
            want = want.max(heard);
            let r = read(&mut c, ms * MS);
            assert_eq!(
                (r.position, r.running),
                (1000 + want, heard == want),
                "{ms} ms"
            );
        }
    }

    #[test]
    fn a_full_queue_is_no_proof_that_anything_was_heard() {
        let mut c = AudioClock::new(0);
        for i in 0..4097 {
            c.write(if i % 2 == 0 { Some(i / 2) } else { None }, 1);
        }
        let reading = c.read(0);
        assert_eq!((reading.position, reading.pending), (0, 4097));
        // Nor is the time that passes without a report.
        assert_eq!(c.read(3_600_000 * MS), reading);
        assert!(c.has_audio(3_600_000 * MS));
        // The first report counts from the beginning.
        c.report(1, 3_600_000 * MS);
        let reading = c.read(3_600_000 * MS);
        assert_eq!((reading.position, reading.pending), (1, 4096));
        // A flush leaves nothing of it.
        c.flush(500);
        let reading = c.read(3_600_000 * MS);
        assert_eq!((reading.position, reading.pending), (500, 0));
        assert!(!c.has_audio(3_600_000 * MS));
        c.write(Some(500), 480);
        c.report(48, 3_600_001 * MS);
        let reading = c.read(3_600_001 * MS);
        assert_eq!((reading.position, reading.running), (548, true));
        assert_eq!(reading.pending, 432);
    }

    #[test]
    fn a_full_queue_makes_the_position_late_by_little_and_never_early() {
        for seed in 0..12 {
            let mut random = Random::new(seed);
            let longest = [2, 30, 600][seed as usize % 3];
            let mut c = AudioClock::new(0);
            // Position after each frame, as a queue without bounds tells it.
            let mut exact = vec![0i64];
            let mut most = 0;
            let mut write = |c: &mut AudioClock, exact: &mut Vec<i64>| {
                let n = 1 + random.below(longest);
                let last = *exact.last().unwrap();
                let audio = random.below(2) == 0;
                c.write(audio.then_some(last), n as u64);
                let step = i64::from(audio);
                exact.extend((1..=n as i64).map(|i| last + step * i));
                assert!(c.spans.len() <= MAX_SPANS);
            };
            for _ in 0..20_000 {
                write(&mut c, &mut exact);
                let r = c.read(0);
                assert_eq!((r.position, r.running), (0, false));
                assert_eq!(r.pending, exact.len() as u64 - 1);
            }
            // It plays from now on, while more is written.
            let bound = (exact.last().unwrap() / 256).max(2 * MIN_LAG as i64);
            let (mut heard, mut last, mut ms) = (0, 0, 0);
            while heard < exact.len() - 1 {
                if heard < 200_000 {
                    write(&mut c, &mut exact);
                }
                ms += 1;
                heard = (heard + 48).min(exact.len() - 1);
                c.report(heard as u64, ms * MS);
                let r = c.read(ms * MS);
                assert_eq!(r.pending, (exact.len() - 1 - heard) as u64);
                let late = exact[heard] - r.position;
                assert!((0..=bound).contains(&late), "{late} of {bound}");
                // Behind a joined stretch the position is exact at once.
                let joined = c.spans.front().is_some_and(|s| s.joined.is_some());
                assert!(late == 0 || joined);
                assert!(r.position >= last);
                assert!(!r.running || exact[heard + 1] > exact[heard]);
                most = most.max(late);
                last = r.position;
                let audio = exact.last().unwrap() > &exact[heard];
                assert_eq!(c.has_audio(ms * MS), audio);
            }
            assert_eq!(last, *exact.last().unwrap());
            assert!(most > 0 && c.spans.is_empty());
        }
    }

    #[test]
    fn the_position_is_exact_at_the_end_of_every_joined_stretch() {
        let mut c = AudioClock::new(0);
        // So long that joined stretches are joined again.
        for i in 0..3 * MAX_SPANS as i64 {
            c.write(Some(100 * i), 100);
            c.write(None, 100);
        }
        let (mut ends, mut waiting) = (0, c.spans.len());
        for part in 1..=6 * MAX_SPANS as u64 {
            c.report(100 * part, 0);
            let exact = 100 * part.div_ceil(2) as i64;
            let position = c.read(0).position;
            assert!(position <= exact);
            if c.spans.len() < waiting {
                assert_eq!(position, exact);
                (ends, waiting) = (ends + 1, c.spans.len());
            }
        }
        assert!(ends > 100 && waiting == 0);
    }

    #[test]
    fn positions_that_jump_are_right_again_behind_joined_stretches() {
        // Every stretch is from elsewhere, some of them from before.
        let mut random = Random::new(3);
        let mut c = AudioClock::new(7);
        let starts: Vec<_> = (0..MAX_SPANS as i64 + 1)
            .map(|_| random.below(1_000_000) as i64)
            .collect();
        for start in &starts {
            c.write(Some(*start), 24);
        }
        assert_eq!(c.read(0).position, 7);
        let mut known = 0;
        for (i, start) in starts.iter().enumerate() {
            c.report(24 * (i as u64 + 1), 0);
            let position = c.read(0).position;
            known += i32::from(position == start + 24);
            // Else it is still that of a stretch just before.
            let near = &starts[i.saturating_sub(2)..=i];
            assert!(near.iter().any(|s| s + 24 == position), "{i}");
        }
        assert!(known > 600 && c.spans.is_empty());
        assert_eq!(c.position, starts.last().unwrap() + 24);
    }
}
