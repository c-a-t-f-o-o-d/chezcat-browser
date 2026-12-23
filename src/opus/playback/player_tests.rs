//! The player with a simulated sound device.

use super::super::super::celt::Random;
use super::super::super::StreamDecoder;
use super::super::pipeline::Config;
use super::super::time::samples_from_ns;
use super::super::track::{head_bytes, TrackInfo};
use super::*;

const MS: i64 = 1_000_000;
const BLOCK: usize = 480;

/// A mono track of 20 ms packets without pre-skip.
struct Source {
    packets: Vec<Vec<u8>>,
    next: usize,
}

impl Source {
    fn new(count: usize) -> Self {
        let mut random = Random::new(count as u64);
        let packets = (0..count).map(|_| {
            let bytes = (0..60).map(|_| random.below(256) as u8);
            [31 << 3].into_iter().chain(bytes).collect()
        });
        Self {
            packets: packets.collect(),
            next: 0,
        }
    }

    fn track() -> OpusTrack {
        OpusTrack::new(&TrackInfo {
            codec_private: &head_bytes(0, 1, &[], 0, 0),
            codec_delay_ns: None,
            seek_pre_roll_ns: None,
            channels: None,
            sampling_frequency: None,
            timestamp_scale_ns: 1_000_000,
        })
        .unwrap()
    }

    fn player(level: u64) -> Player {
        let config = Config {
            layout: super::super::Layout::Source,
            ..Config::default()
        };
        Player::new(AudioPipeline::new(Self::track(), config).unwrap(), level)
    }

    /// Supplies up to `count` packets, then the end.
    fn supply(&mut self, player: &mut Player, count: usize) {
        for _ in 0..count {
            let epoch = player.pipeline().epoch();
            let Some(data) = self.packets.get(self.next) else {
                let _ = player.finish(epoch);
                return;
            };
            let packet = EncodedPacket {
                data,
                timestamp_ns: Some(self.next as i64 * 20 * MS),
                discard_ns: 0,
            };
            match player.push(epoch, &packet) {
                Ok(arrival) => assert!(!arrival.is_dropped()),
                Err(e) => {
                    assert_eq!(e, PipelineError::Full);
                    return;
                }
            }
            self.next += 1;
        }
    }

    fn seek(&mut self, player: &mut Player, target_ns: i64, stale: u64) {
        let plan = player.seek(target_ns, stale).unwrap();
        self.next = (plan.decode_from_ns / (20 * MS)) as usize;
    }

    fn reference(&self) -> Vec<f32> {
        let head = Self::track().head().clone();
        let mut decoder = StreamDecoder::new(head).unwrap();
        let samples = self.packets.iter().flat_map(|p| decoder.decode(p).unwrap());
        samples.map(|x| x.clamp(-1.0, 1.0)).collect()
    }
}

/// Plays one block every 10 ms, some blocks after they were rendered.
struct Device {
    delay: usize,
    queued: Vec<Vec<f32>>,
    consumed: u64,
    now: i64,
}

impl Device {
    fn new(delay: usize) -> Self {
        Self {
            delay,
            queued: vec![],
            consumed: 0,
            now: 77 * MS,
        }
    }

    /// Returns the block that is over 10 ms later.
    fn step(&mut self, player: &mut Player) -> Vec<f32> {
        while self.queued.len() <= self.delay {
            let mut block = vec![9.0; BLOCK];
            let r = player.render(&mut block);
            assert_eq!(r.frames + r.filler, BLOCK);
            self.queued.push(block);
        }
        self.now += 10 * MS;
        self.consumed += BLOCK as u64;
        player.report(self.consumed, self.now);
        self.queued.remove(0)
    }

    fn flush(&mut self) {
        self.queued.clear();
        self.consumed = 0;
    }
}

#[test]
fn a_whole_track_is_heard_in_time() {
    for delay in [0, 1, 7] {
        let mut source = Source::new(100);
        let want = source.reference();
        let mut player = Source::player(4800);
        let mut device = Device::new(delay);
        let mut heard = Vec::new();
        assert_eq!(player.state(device.now), PlayerState::Buffering);
        while player.state(device.now) != PlayerState::Ended {
            assert!(heard.len() < 2 * want.len());
            source.supply(&mut player, 3);
            heard.extend(device.step(&mut player));
            let reading = player.clock(device.now);
            // Until the level is reached the device plays silence.
            let silent = heard.len() as i64 - reading.position;
            assert!(
                (0..=(BLOCK * (delay + 2)) as i64).contains(&silent) || heard.len() > want.len()
            );
            let half = player.clock(device.now + 5 * MS);
            assert!(half.position - reading.position <= 240);
        }
        let start = heard.iter().position(|x| *x != 0.0).unwrap() / BLOCK * BLOCK;
        assert!(heard[start..start + want.len()] == want);
        assert_eq!(player.clock(device.now).position, 96_000);
        assert_eq!(player.underruns(), 0);
    }
}

#[test]
fn underruns_pause_the_clock_and_lose_nothing() {
    let mut source = Source::new(200);
    let want = source.reference();
    let mut player = Source::player(4800);
    let mut device = Device::new(2);
    let mut heard = Vec::new();
    let mut positions = Vec::new();
    for step in 0..2000 {
        // The supply stops for 800 ms now and then.
        if step % 120 < 40 {
            source.supply(&mut player, 1);
        }
        heard.extend(device.step(&mut player));
        positions.push(player.clock(device.now).position);
        if player.state(device.now) == PlayerState::Ended {
            break;
        }
    }
    assert_eq!(player.state(device.now), PlayerState::Ended);
    assert!(player.underruns() >= 3, "{}", player.underruns());
    assert!(positions
        .windows(2)
        .all(|w| (0..=480).contains(&(w[1] - w[0]))));
    assert_eq!(positions.last(), Some(&(want.len() as i64)));
    // Without filler only the fades differ, 2.5 ms on either side.
    let audio: Vec<f32> = heard
        .chunks(BLOCK)
        .filter(|b| b.iter().any(|x| *x != 0.0))
        .flatten()
        .copied()
        .collect();
    assert_eq!(audio.len(), want.len());
    let changed = audio.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert!(changed > 0 && changed as u64 <= 2 * FADE as u64 * player.underruns());
}

#[test]
fn pause_and_resume_fade_and_continue() {
    let mut source = Source::new(100);
    let want = source.reference();
    let mut player = Source::player(960);
    source.supply(&mut player, 50);
    let mut a = [9.0; 1000];
    assert_eq!(player.render(&mut a).frames, 1000);
    player.pause();
    assert_eq!(player.state(0), PlayerState::Paused);
    let mut b = [9.0; 1000];
    let r = player.render(&mut b);
    assert_eq!((r.frames, r.filler), (FADE, 1000 - FADE));
    assert!(b[FADE - 1..].iter().all(|x| *x == 0.0));
    let mut c = [9.0; 1000];
    assert_eq!(player.render(&mut c).frames, 0);
    assert_eq!(c, [0.0; 1000]);
    player.resume();
    assert_eq!(player.state(0), PlayerState::Playing);
    let mut d = [9.0; 1000];
    assert_eq!(player.render(&mut d).frames, 1000);
    assert!(a == want[..1000]);
    assert_eq!(d[0], 0.0);
    assert!(d[FADE..] == want[1000 + 2 * FADE..2000 + FADE]);
    // The clock knows about the filler.
    player.report(4000, 0);
    assert_eq!(player.clock(0).position, 2000 + FADE as i64);
    // A pause before the start begins with silence and without a fade.
    let mut player = Source::player(960);
    player.pause();
    source.next = 0;
    source.supply(&mut player, 50);
    assert_eq!(player.render(&mut c).frames, 0);
    player.resume();
    assert_eq!(player.render(&mut c).frames, 1000);
    assert!(c == want[..1000]);
    assert_eq!(player.underruns(), 0);
    assert_eq!(player.render(&mut []), Rendered::default());
}

#[test]
fn a_suspended_device_keeps_its_frames() {
    let mut source = Source::new(100);
    let mut player = Source::player(960);
    source.supply(&mut player, 50);
    player.render(&mut [0.0; 9600]);
    player.report(480, 10 * MS);
    player.suspend_device(15 * MS);
    assert_eq!(player.state(20 * MS), PlayerState::Paused);
    assert_eq!(player.clock(5000 * MS).position, 720);
    player.resume_device(5000 * MS);
    assert_eq!(player.clock(5010 * MS).position, 1200);
}

#[test]
fn seeks_restart_the_clock_at_the_target() {
    let mut random = Random::new(31);
    let mut source = Source::new(500);
    let mut player = Source::player(960);
    let mut device = Device::new(3);
    for round in 0..30 {
        let target = random.below(9_000) as i64 * MS;
        // Now and then the device plays its old frames to the end.
        let stale = if round % 3 == 0 {
            (device.queued.len() * BLOCK) as u64
        } else {
            0
        };
        source.seek(&mut player, target, stale);
        if stale == 0 {
            device.flush();
        }
        device.consumed = 0;
        let position = samples_from_ns(target);
        assert_eq!(player.clock(device.now).position, position);
        let old = stale / BLOCK as u64;
        for i in 0..20 {
            source.supply(&mut player, 10);
            device.step(&mut player);
            let reading = player.clock(device.now);
            let played = (i + 1 - old as i64).max(0) * BLOCK as i64;
            assert_eq!(reading.position, position + played, "{round} {i}");
        }
    }
    assert_eq!(player.underruns(), 0);
}

#[test]
fn a_full_pipeline_starts_whatever_the_level() {
    let mut source = Source::new(500);
    let mut player = Source::player(u64::MAX);
    source.supply(&mut player, 10);
    assert_eq!(player.state(0), PlayerState::Buffering);
    source.supply(&mut player, 500);
    assert_eq!(player.state(0), PlayerState::Playing);
    assert_eq!(player.render(&mut [0.0; 480]).frames, 480);
    // So does a complete stream.
    let mut source = Source::new(3);
    let mut player = Source::player(u64::MAX);
    source.supply(&mut player, 4);
    let r = player.render(&mut [0.0; 4000]);
    assert_eq!((r.frames, r.filler, player.underruns()), (2880, 1120, 0));
}

#[test]
fn a_track_after_the_end_is_no_underrun() {
    let mut source = Source::new(3);
    let mut player = Source::player(960);
    source.supply(&mut player, 4);
    player.render(&mut [0.0; 4000]);
    player.report(4000, 0);
    assert_eq!(player.state(0), PlayerState::Ended);
    player.append_track(Source::track()).unwrap();
    assert_eq!(player.state(0), PlayerState::Buffering);
    assert_eq!(player.render(&mut [0.0; 480]).frames, 0);
    source.next = 0;
    source.supply(&mut player, 1);
    assert_eq!(player.render(&mut [0.0; 480]).frames, 480);
    assert_eq!(player.underruns(), 0);
}

#[test]
fn everything_can_move_to_another_thread() {
    fn check<T: Send + 'static>() {}
    check::<Player>();
    check::<OpusTrack>();
    check::<PipelineTrackError>();
}

#[test]
fn another_track_starts_the_clock_at_zero() {
    let mut source = Source::new(20);
    let mut player = Source::player(960);
    source.supply(&mut player, 20);
    player.render(&mut [0.0; 4800]);
    player.report(4800, 0);
    assert_eq!(player.clock(0).position, 4800);
    player.append_track(Source::track()).unwrap();
    source.next = 0;
    source.supply(&mut player, 20);
    player.render(&mut [0.0; 19_200]);
    player.report(24_000, 0);
    assert_eq!(player.clock(0).position, 4800);
    player.replace_track(Source::track(), 0).unwrap();
    let reading = player.clock(0);
    assert_eq!((reading.position, reading.pending), (0, 0));
    player.cancel();
    assert_eq!(player.state(0), PlayerState::Ended);
    assert_eq!(player.render(&mut [1.0; 10]).filler, 10);
}
