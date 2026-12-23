//! Which position is heard now, from what was written to a sound device and how
//! much of it the device has consumed. Time is counted in frames at 48 kHz.
//! Nothing here reads a real clock. The caller supplies the time.

use super::time::{ns_from_samples, samples_from_ns};
use std::collections::VecDeque;

/// Stretches that may wait in the device.
const MAX_SPANS: usize = 4096;

/// Frames written one after another.
#[derive(Debug, Clone, Copy)]
struct Span {
    frames: u64,
    /// Position of the first frame. `None` for filler, which belongs to no
    /// position, such as silence during an underrun.
    position: Option<i64>,
}

/// What is heard at some time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Position in samples at 48 kHz.
    pub position: i64,
    /// Whether the position is advancing. It stands still during a pause, an
    /// underrun and filler.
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

/// Position of playback. It never goes back unless the audio itself does.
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
    /// Time of that report, with the frames heard then. Between reports, time
    /// is assumed to pass at the nominal rate.
    anchor: Option<(i64, u64)>,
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
        if let Some(last) = self.spans.back_mut() {
            if last.position.map(|p| p + last.frames as i64) == position {
                last.frames += frames;
                return;
            }
        }
        if self.spans.len() >= MAX_SPANS {
            // Without reports from the device the oldest must be over.
            let oldest = self.spans.front().map_or(0, |s| s.frames);
            self.hear(self.heard + oldest);
        }
        self.spans.push_back(Span { frames, position });
    }

    /// Sets the delay behind consumption, such as that of a wireless speaker,
    /// from the next report on.
    pub fn set_latency(&mut self, frames: u64) {
        self.latency = frames;
    }

    /// The device has consumed `consumed` frames since the last flush.
    pub fn report(&mut self, consumed: u64, now_ns: i64) {
        let consumed = consumed.min(self.written);
        // Without progress the last report remains the better anchor. A device
        // that has consumed everything still plays through its latency.
        if consumed > self.consumed {
            self.consumed = consumed;
            let heard = consumed.saturating_sub(self.latency);
            self.anchor = Some((now_ns, heard));
            self.hear(heard);
        }
    }

    /// The device stops consuming.
    pub fn pause(&mut self, now_ns: i64) {
        self.advance(now_ns);
        self.paused = true;
    }

    /// The device consumes again.
    pub fn resume(&mut self, now_ns: i64) {
        if self.paused {
            self.paused = false;
            self.anchor = self.anchor.map(|_| (now_ns, self.heard));
        }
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
            running: !self.paused
                && self.anchor.is_some()
                && next.is_some_and(|s| s.position.is_some()),
            pending: self.written - self.heard,
        }
    }

    /// Whether frames that have a position are still to be heard at `now_ns`.
    pub fn has_audio(&mut self, now_ns: i64) -> bool {
        self.advance(now_ns);
        self.spans.iter().any(|s| s.position.is_some())
    }

    fn advance(&mut self, now_ns: i64) {
        if let (Some((at, heard)), false) = (self.anchor, self.paused) {
            let passed = samples_from_ns(now_ns.saturating_sub(at)).max(0);
            self.hear(heard.saturating_add(passed as u64));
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
            let n = left.min(span.frames);
            left -= n;
            span.frames -= n;
            if let Some(position) = &mut span.position {
                *position += n as i64;
                self.position = *position;
            }
            if span.frames == 0 {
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
}
