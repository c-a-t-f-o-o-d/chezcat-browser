//! Simulates hours of playback without waiting, from the packets of the
//! official Opus test vectors (RFC 8251), repeated as often as necessary, and
//! compares the clock with what simulated devices really play.
//! Build with rustc --edition 2021 -O tools/soak_playback.rs
//! Run with the vector directory and, if not two, the number of hours.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;

use opus::playback::*;
use opus::{OpusHead, Packet, StreamDecoder};
use std::time::Instant;

const MS: i64 = 1_000_000;
const BLOCK: usize = 480;
const HOUR: i64 = 3600 * 48_000;
/// Blocks that are timed together: one second of audio.
const SLICE: i64 = 100;

/// What happens on the way.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Nothing. Every sample must equal that of the plain decoder.
    Steady,
    /// The same, 500 hours after the beginning of the timeline.
    Far,
    /// Packets arrive too late now and then.
    Stalls,
    /// Losses, repeated packets, damage, pauses and seeks.
    Trouble,
    /// Timestamps that are faster or slower than the samples by this many
    /// parts per million.
    Skew(i64),
}

/// Arbitrary but repeatable numbers.
struct Random(u32);

impl Random {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        ((u64::from(self.0 >> 8) * u64::from(n)) >> 24) as u32
    }
}

fn head() -> OpusHead {
    OpusHead::parse(b"OpusHead\x01\x02\x38\x01\0\0\0\0\0\0\0").unwrap()
}

/// The time that one in ten slices stays below. Slices are too short to be
/// interrupted often, so other load on the computer matters little.
fn fast(times: &[f64]) -> f64 {
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    times[times.len() / 10]
}

struct Soak {
    kind: Kind,
    packets: Vec<Vec<u8>>,
    durations: Vec<i64>,
    /// Samples of all packets together.
    round: i64,
    /// Index of the next packet and the number of samples before it.
    next: usize,
    at: i64,
}

impl Soak {
    fn new(dir: &str, vector: usize, kind: Kind) -> Self {
        let path = format!("{dir}/testvector{vector:02}.bit");
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut rest = &data[..];
        let mut packets = Vec::new();
        while rest.len() >= 8 {
            let len = u32::from_be_bytes(*rest.first_chunk().unwrap()) as usize;
            packets.push(rest[8..8 + len].to_vec());
            rest = &rest[8 + len..];
        }
        let duration = |p: &Vec<u8>| Packet::parse(p).unwrap().samples().into();
        let durations: Vec<i64> = packets.iter().map(duration).collect();
        Self {
            kind,
            packets,
            round: durations.iter().sum(),
            durations,
            next: 0,
            at: 0,
        }
    }

    fn timestamp(&self) -> i64 {
        let mut ns = i128::from(self.at) * 62_500 / 3;
        if let Kind::Skew(ppm) = self.kind {
            ns += ns * i128::from(ppm) / 1_000_000;
        }
        let far = if self.kind == Kind::Far {
            500 * 3600
        } else {
            0
        };
        // Whole milliseconds, like most files.
        ((ns + 500_000) / 1_000_000) as i64 * MS + far * 1000 * MS
    }

    fn data(&self) -> &[u8] {
        &self.packets[self.next % self.packets.len()]
    }

    fn step(&mut self) {
        self.at += self.durations[self.next % self.packets.len()];
        self.next += 1;
    }

    /// Goes to the last packet with this timestamp or an earlier one.
    fn seek(&mut self, timestamp: i64) {
        let round = self.round;
        self.next = 0;
        self.at = 0;
        let whole = (timestamp / 125_000 * 6 / round - 1).max(0);
        self.next = whole as usize * self.packets.len();
        self.at = whole * round;
        while self.timestamp() + 60 * MS < timestamp {
            self.step();
        }
    }

    fn run(mut self, hours: f64) -> String {
        let track = OpusTrack::new(&TrackInfo {
            codec_private: b"OpusHead\x01\x02\x38\x01\0\0\0\0\0\0\0",
            codec_delay_ns: Some(6_500_000),
            seek_pre_roll_ns: Some(80 * MS as u64),
            channels: Some(2),
            sampling_frequency: None,
            timestamp_scale_ns: MS as u64,
        })
        .unwrap();
        let pipeline = AudioPipeline::new(track, Config::default()).unwrap();
        let mut player = Player::new(pipeline, 4800);
        let mut random = Random(1);
        let exact = matches!(self.kind, Kind::Steady | Kind::Far);
        // The plain decoder, with its samples that were not compared yet.
        let mut plain = StreamDecoder::new(head()).unwrap();
        let mut want: Vec<f32> = Vec::new();

        let length = (hours * HOUR as f64) as i64;
        let blocks = length / BLOCK as i64;
        let mut block = [0.0; 2 * BLOCK];
        let (mut now, mut consumed, mut heard, mut seeks) = (0i64, 0u64, 0i64, 0);
        let (mut stalled, mut paused) = (0, 0);
        // Samples of the packets that the pipeline did not get or could not read.
        let mut missing = 0;
        let (mut memory, mut worst) = (0, 0i64);
        let mut last = 0;
        let mut times = Vec::new();
        let mut start = Instant::now();
        for i in 0..blocks {
            if i > 0 && i % SLICE == 0 {
                times.push(start.elapsed().as_secs_f64());
                start = Instant::now();
            }
            if self.kind == Kind::Stalls && stalled == 0 && random.below(3000) == 0 {
                stalled = 50 + random.below(200);
            }
            if self.kind == Kind::Trouble {
                match random.below(4000) {
                    0 => {
                        let target = i64::from(random.below(1 << 24)) * length / (1 << 24);
                        let plan = player.seek(target * 62_500 / 3 + 1, 0).unwrap();
                        assert_eq!(plan.target, target);
                        self.seek(plan.decode_from_ns);
                        consumed = 0;
                        last = target;
                        seeks += 1;
                    }
                    1 => {
                        player.pause();
                        paused = random.below(100);
                    }
                    _ => {}
                }
                paused = u32::saturating_sub(paused, 1);
                if paused == 0 {
                    player.resume();
                }
            }
            stalled = u32::saturating_sub(stalled, 1);
            loop {
                if stalled > 0 {
                    break;
                }
                let timestamp = self.timestamp();
                let trouble = match self.kind {
                    Kind::Trouble => random.below(200),
                    _ => 9,
                };
                let data = match trouble {
                    0 | 1 => {
                        missing += self.durations[self.next % self.packets.len()];
                        self.step();
                        continue;
                    }
                    2 => &self.data()[..1],
                    _ => self.data(),
                };
                let epoch = player.pipeline().epoch();
                let packet = EncodedPacket {
                    data,
                    timestamp_ns: Some(timestamp),
                    discard_ns: 0,
                };
                match player.push(epoch, &packet) {
                    Ok(arrival) => {
                        if let Arrival::Malformed(_) = arrival {
                            missing += self.durations[self.next % self.packets.len()];
                        } else {
                            assert!(!arrival.is_dropped());
                        }
                        if trouble == 3 {
                            let again = player.push(epoch, &packet);
                            assert!(
                                again.is_err()
                                    || again.is_ok_and(|a| a.is_dropped() || a == Arrival::Skipped)
                            );
                        }
                    }
                    Err(e) => {
                        assert_eq!(e, PipelineError::Full);
                        break;
                    }
                }
                if exact {
                    want.extend(plain.decode(self.data()).unwrap());
                }
                self.step();
                // Where the end of this packet is in the buffer, compared with
                // where its timestamp says.
                if let (Kind::Skew(_), Some(from)) = (self.kind, player.pipeline().position()) {
                    let end = from + player.pipeline().available() as i64;
                    let right = samples_from_ns(self.timestamp()) - 312;
                    worst = worst.max((end - right).abs());
                }
            }
            let r = player.render(&mut block);
            heard += r.frames as i64;
            if exact {
                assert_eq!(r.filler, 0);
                let (now, rest) = want.split_at(2 * r.frames);
                assert!(now
                    .iter()
                    .zip(&block)
                    .all(|(a, b)| a.clamp(-1.0, 1.0) == *b));
                if i % 64 == 0 {
                    want = rest.to_vec();
                } else {
                    want.drain(..2 * r.frames);
                }
            }
            consumed += BLOCK as u64;
            now += 10 * MS;
            player.report(consumed, now);
            let reading = player.clock(now);
            assert!((0..=BLOCK as i64).contains(&(reading.position - last)) || i == 0);
            last = reading.position;
            // Nothing grows once the buffers have reached their size.
            if i == blocks / 100 {
                memory = player.pipeline().memory();
            }
            if i > blocks / 100 {
                assert!(player.pipeline().memory() <= memory + memory / 10);
            }
        }

        let from = if self.kind == Kind::Far {
            500 * HOUR
        } else {
            0
        };
        if self.kind != Kind::Trouble {
            // Every sample was heard once, and the clock has counted them all.
            assert_eq!(last, from + heard);
        }
        let stats = player.pipeline().stats();
        let few = blocks as u64 / 16_000;
        match self.kind {
            Kind::Steady | Kind::Far => assert_eq!((heard, stats.lost), (length, 0)),
            // About a quarter of what is to be expected.
            Kind::Stalls => assert!(player.underruns() > few && stats.lost == 0),
            Kind::Trouble => {
                assert!(seeks > few && stats.malformed > 0);
                // Except for losses just before a seek and on the way to one.
                assert!(
                    (missing * 9 / 10..=missing).contains(&(stats.lost as i64)),
                    "{missing}"
                );
            }
            Kind::Skew(ppm) => {
                // Followed in steps of at most a packet, never further off than
                // half of one and the rounding of two timestamps.
                assert!(worst <= 480 + 96, "{worst}");
                assert_eq!(stats.lost > 0, ppm > 0);
            }
        }
        let (early, late) = times.split_at(times.len() / 2);
        let slowdown = fast(late) / fast(early);
        assert!(slowdown < 2.0, "{slowdown}");
        let total: f64 = times.iter().sum();
        format!(
            "{:.0} times real time, {} kB, second half takes {:.2} of the time of the first, {} underruns, {seeks} seeks, {} samples lost, {worst} samples off at most",
            hours * 3600.0 / total,
            memory / 1000,
            slowdown,
            player.underruns(),
            stats.lost,
        )
    }
}

/// Hours on a device with a latency and a clock of its own, which runs empty now
/// and then because nobody fills it, and is suspended. What is really heard is
/// known here, and the clock has to agree with it at every moment.
fn run_device(dir: &str, latency: usize, ppm: i64, hours: f64) -> String {
    let mut soak = Soak::new(dir, 5, Kind::Steady);
    let info = TrackInfo {
        codec_private: b"OpusHead\x01\x02\x38\x01\0\0\0\0\0\0\0",
        codec_delay_ns: Some(6_500_000),
        seek_pre_roll_ns: Some(80 * MS as u64),
        channels: Some(2),
        sampling_frequency: None,
        timestamp_scale_ns: MS as u64,
    };
    let track = OpusTrack::new(&info).unwrap();
    let mut player = Player::new(AudioPipeline::new(track, Config::default()).unwrap(), 4800);
    player.set_latency((latency * BLOCK) as u64);
    let mut random = Random(9);
    let mut block = [0.0; 2 * BLOCK];
    // Positions at the end of each of the last blocks of time, the latest of
    // which is heard after the latency.
    let mut ends = vec![0i64; latency + 1];
    // One block of the device lasts this long.
    let step = 10 * MS + 10 * ppm;
    let (mut now, mut consumed, mut heard) = (3 * MS, 0u64, 0i64);
    let (mut empty, mut gaps, mut suspensions) = (0, 0, 0);
    let mut reported = false;
    // What the rate of the device makes of the latency, and rounding.
    let limit = 2 + (latency as i64 * BLOCK as i64 * ppm.abs() + 999_999) / 1_000_000;
    // Blocks since the last gap, and the largest errors in samples while the
    // gaps are on their way through the latency, and otherwise.
    let (mut since, mut worst) = (0, [0i64; 2]);
    let blocks = (hours * HOUR as f64) as i64 / BLOCK as i64;
    for i in 0..blocks {
        if empty == 0 && random.below(2000) == 0 {
            empty = 1 + random.below(60);
            gaps += 1;
        }
        if random.below(5000) == 0 {
            player.suspend_device(now);
            let before = player.clock(now).position;
            now += i64::from(random.below(5000)) * MS;
            assert_eq!(player.clock(now).position, before);
            player.resume_device(now);
            suspensions += 1;
        }
        // The first half of the block before the latency, still to be heard.
        let from = ends[0];
        if empty > 0 {
            empty -= 1;
            since = 0;
            ends.push(heard);
        } else {
            since += 1;
            loop {
                let epoch = player.pipeline().epoch();
                let packet = EncodedPacket {
                    data: soak.data(),
                    timestamp_ns: Some(soak.timestamp()),
                    discard_ns: 0,
                };
                match player.push(epoch, &packet) {
                    Ok(arrival) => assert!(!arrival.is_dropped()),
                    Err(e) => {
                        assert_eq!(e, PipelineError::Full);
                        break;
                    }
                }
                soak.step();
            }
            assert_eq!(player.render(&mut block).frames, BLOCK);
            heard += BLOCK as i64;
            consumed += BLOCK as u64;
            // The block starts now, so this is when the clock should know.
            player.clock(now);
            ends.push(heard);
        }
        ends.remove(0);
        let to = ends[0];
        let mut check = |reading: ClockReading, right: i64| {
            let error = reading.position - right;
            let settled = since > latency + 5;
            let worst = &mut worst[usize::from(settled)];
            *worst = (*worst).max(error.abs());
            assert!(error <= limit, "{error} early at block {i}");
        };
        let reading = player.clock(now + step / 2);
        check(reading, (from + to) / 2);
        // A stop during the latency is no progress. Before the first report
        // nobody knows that the device has started.
        assert_eq!(reading.running, to > from && reported, "block {i}");
        now += step;
        // Reports come with most blocks.
        if empty == 0 && since > 0 && random.below(3) > 0 {
            player.report(consumed, now);
            reported = true;
        }
        check(player.clock(now), to);
    }
    assert!(gaps as i64 > blocks / 8000 && suspensions as i64 > blocks / 20_000);
    assert!(worst[1] <= limit, "{worst:?}");
    // Late after a gap only until the next report, some blocks later.
    assert!(worst[0] <= 20 * BLOCK as i64, "{worst:?}");
    // Nothing accumulates: at the end everything has been heard.
    let end = now + (latency as i64 + 1) * step;
    assert_eq!(player.clock(end).position, heard);
    format!(
        "{gaps} gaps, {suspensions} suspensions, clock at most {} samples off, and {} just after a gap",
        worst[1], worst[0]
    )
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let dir = arguments.next().expect("vector directory");
    let hours: f64 = arguments.next().map_or(2.0, |h| h.parse().unwrap());
    let runs = [
        ("steady, CELT with short packets", 7, Kind::Steady),
        ("steady, SILK and Hybrid", 12, Kind::Steady),
        ("500 hours into a timeline", 4, Kind::Far),
        ("late supply", 12, Kind::Stalls),
        ("losses, damage, pauses and seeks", 10, Kind::Trouble),
        ("timestamps 200 ppm fast", 3, Kind::Skew(200)),
        ("timestamps 200 ppm slow", 3, Kind::Skew(-200)),
    ];
    let devices = [
        ("device without latency", 0, 0),
        ("device with 100 ms of latency", 10, 0),
        ("device with 250 ms of latency, 200 ppm slow", 25, 200),
        ("device with 100 ms of latency, 200 ppm fast", 10, -200),
    ];
    let mut threads: Vec<_> = runs
        .map(|(name, vector, kind)| {
            let dir = dir.clone();
            let run = move || Soak::new(&dir, vector, kind).run(hours);
            (name, std::thread::spawn(run))
        })
        .into();
    for (name, latency, ppm) in devices {
        let dir = dir.clone();
        let run = move || run_device(&dir, latency, ppm, hours);
        threads.push((name, std::thread::spawn(run)));
    }
    let mut failed = false;
    for (name, thread) in threads {
        match thread.join() {
            Ok(report) => println!("{hours} hours, {name}: {report}"),
            Err(_) => failed = true,
        }
    }
    assert!(!failed);
    println!("long playback verified");
}
