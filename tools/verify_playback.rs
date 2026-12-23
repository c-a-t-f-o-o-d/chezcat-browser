//! Plays the official Opus test vectors (RFC 8251) as `A_OPUS` tracks, from
//! track metadata and packets to a simulated sound device, and compares what
//! is heard with the official audio at the reported positions.
//! Build with rustc --edition 2021 -O tools/verify_playback.rs
//! Run with the directory that holds testvector01.bit and the other files.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;

use opus::playback::*;
use opus::{Mode, Packet};
use std::fmt::Write;

const MS: i64 = 1_000_000;
const PRE_SKIP: i64 = 312;
/// Discarded at the end of each track: 7 ms, or the last packet.
const DISCARD: i64 = 336;
/// Frames that the device takes at once.
const BLOCK: usize = 441;
/// SNR against the official audio in dB. The decoder alone reaches 33 dB on the
/// same vectors.
const MIN_SNR: f64 = 30.0;
/// The same for the first 100 ms after seeks, with the preroll of 80 ms that is
/// asked for and with 200 ms. Any decoder takes this long to converge.
const MIN_SEEK_SNR: [f64; 2] = [6.0, 25.0];

fn head(family: u8, channels: u8, table: &[u8]) -> Vec<u8> {
    let mut h = b"OpusHead\x01".to_vec();
    h.push(channels);
    h.extend((PRE_SKIP as u16).to_le_bytes());
    h.extend([0; 6]);
    h.push(family);
    h.extend(table);
    h
}

fn player(head: &[u8], layout: Layout) -> Player {
    let info = TrackInfo {
        codec_private: head,
        codec_delay_ns: Some(6_500_000),
        seek_pre_roll_ns: Some(80 * MS as u64),
        channels: Some(head[9].into()),
        sampling_frequency: Some(48_000.0),
        timestamp_scale_ns: MS as u64,
    };
    let track = OpusTrack::new(&info).unwrap();
    assert_eq!(track.issues(), []);
    let config = Config {
        layout,
        ..Config::default()
    };
    Player::new(AudioPipeline::new(track, config).unwrap(), 4800)
}

struct Vector {
    /// Packets with the number of samples before each.
    packets: Vec<(Vec<u8>, i64)>,
    /// Position after the last sample to be heard.
    end: i64,
    /// Interleaved official audio, and the same without phase inversion, which
    /// is the reference for mono.
    audio: [Vec<f64>; 2],
}

impl Vector {
    fn read(dir: &str, number: usize) -> Self {
        let read = |suffix| {
            let path = format!("{dir}/testvector{number:02}{suffix}");
            std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
        };
        let data = read(".bit");
        let mut rest = &data[..];
        let (mut packets, mut samples) = (Vec::new(), 0);
        while rest.len() >= 8 {
            let len = u32::from_be_bytes(*rest.first_chunk().unwrap()) as usize;
            let (packet, tail) = rest[8..].split_at(len);
            packets.push((packet.to_vec(), samples));
            samples += i64::from(Packet::parse(packet).unwrap().samples());
            rest = tail;
        }
        let audio = |path| {
            let audio = read(path);
            let audio = audio.as_chunks().0.iter();
            audio.map(|&b| i16::from_le_bytes(b).into()).collect()
        };
        let last: &(Vec<u8>, i64) = packets.last().unwrap();
        Self {
            end: samples - PRE_SKIP - DISCARD.min(samples - last.1),
            packets,
            audio: [".dec", "m.dec"].map(audio),
        }
    }

    /// Packet `i` with a block timestamp in whole milliseconds.
    fn timestamp(&self, i: usize) -> i64 {
        (self.packets[i].1 + 24) / 48 * MS
    }

    /// Supplies packets while there is room, then the end.
    fn supply(&self, player: &mut Player, next: &mut usize, mut lost: impl FnMut(usize) -> bool) {
        let epoch = player.pipeline().epoch();
        while let Some((data, _)) = self.packets.get(*next) {
            if !lost(*next) {
                let last = *next + 1 == self.packets.len();
                let packet = EncodedPacket {
                    data,
                    timestamp_ns: Some(self.timestamp(*next)),
                    discard_ns: if last { DISCARD * 62_500 / 3 } else { 0 },
                };
                match player.push(epoch, &packet) {
                    Ok(arrival) => assert!(!arrival.is_dropped(), "{arrival:?}"),
                    Err(e) => return assert_eq!(e, PipelineError::Full),
                }
            }
            *next += 1;
        }
        if !player.pipeline().is_finished() {
            let _ = player.finish(epoch);
        }
    }

    /// Official audio at a position, mixed to the outputs.
    fn at(&self, position: i64, channels: usize) -> [f64; 2] {
        let i = 2 * (position + PRE_SKIP) as usize;
        if channels == 1 {
            [(self.audio[1][i] + self.audio[1][i + 1]) / 2.0, 0.0]
        } else {
            [self.audio[0][i], self.audio[0][i + 1]]
        }
    }
}

#[derive(Default)]
struct Error {
    signal: f64,
    noise: f64,
}

impl Error {
    fn add(&mut self, got: f32, want: f64) {
        self.signal += want * want;
        self.noise += (f64::from(got) * 32768.0 - want).powi(2);
    }

    fn snr(&self) -> f64 {
        10.0 * (self.signal / self.noise.max(1e-9)).log10()
    }
}

/// Plays to the end. Returns the audio from position 0 on.
fn play(vector: &Vector, player: &mut Player, lost: impl Fn(usize) -> bool) -> Vec<f32> {
    let channels = player.pipeline().channels();
    let mut heard = Vec::new();
    let (mut next, mut now, mut consumed) = (0, 0i64, 0);
    let mut block = vec![0.0; BLOCK * channels];
    while player.state(now) != PlayerState::Ended {
        vector.supply(player, &mut next, &lost);
        let r = player.render(&mut block);
        heard.extend(&block[..r.frames * channels]);
        consumed += BLOCK as u64;
        now += BLOCK as i64 * 62_500 / 3;
        player.report(consumed, now);
        assert_eq!(player.clock(now).position as usize, heard.len() / channels);
        assert!(heard.len() < vector.audio[0].len());
    }
    assert_eq!(player.underruns(), 0);
    heard
}

fn verify(dir: &str, number: usize) -> String {
    let mut report = String::new();
    let vector = Vector::read(dir, number);
    let end = vector.end;

    let plain = [(Layout::Stereo, 2), (Layout::Mono, 1)].map(|(layout, channels)| {
        let mut player = player(&head(0, 2, &[]), layout);
        let heard = play(&vector, &mut player, |_| false);
        assert_eq!(heard.len() as i64, end * channels as i64);
        // One sample more or less must show, or the comparison proves nothing.
        let snr = [-1, 0, 1].map(|shift| {
            let mut error = Error::default();
            for (i, frame) in heard.chunks(channels).enumerate().skip(1) {
                let want = vector.at(i as i64 + shift, channels);
                frame.iter().zip(want).for_each(|(a, b)| error.add(*a, b));
            }
            error.snr()
        });
        let _ = writeln!(
            report,
            "{number:02} {layout:?}: {end} samples, SNR {:.1} dB, {:.1} and {:.1} if one sample off",
            snr[1], snr[0], snr[2]
        );
        assert!(snr[1] > MIN_SNR, "{report}");
        assert!(snr[1] > snr[0] + 6.0 && snr[1] > snr[2] + 6.0, "{report}");
        heard
    });

    // Seeks to forty places, compared over 100 ms.
    let mut player = player(&head(0, 2, &[]), Layout::Stereo);
    let mut errors = [0; 2].map(|_| Error::default());
    for i in 1..=40 {
        // Some targets are at a packet and some are not.
        let target = (end - 4800) * (i * 7 % 41) / 41;
        let plan = player.seek(target * 62_500 / 3 + 1, 0).unwrap();
        assert_eq!(plan.target, target);
        let first = (0..vector.packets.len())
            .rev()
            .find(|&i| vector.timestamp(i) <= plan.decode_from_ns)
            .unwrap();
        // Containers seek to clusters, so there are some packets too many.
        let many = i as usize % 2;
        let mut next = first.saturating_sub(many * 100);
        vector.supply(&mut player, &mut next, |_| false);
        let mut heard = [0.0; 9600];
        assert_eq!(player.render(&mut heard).frames, 4800);
        player.report(4800, 0);
        assert_eq!(player.clock(0).position, target + 4800);
        for (i, frame) in heard.chunks(2).enumerate() {
            let want = vector.at(target + i as i64, 2);
            let error = &mut errors[many];
            frame.iter().zip(want).for_each(|(a, b)| error.add(*a, b));
        }
    }
    let snr = errors.map(|e| e.snr());
    let _ = writeln!(
        report,
        "{number:02} after seeks: SNR {:.1} dB with 80 ms of preroll, {:.1} dB with 200 ms",
        snr[0], snr[1]
    );
    assert!(
        snr[0] > MIN_SEEK_SNR[0] && snr[1] > MIN_SEEK_SNR[1],
        "{report}"
    );

    // Every tenth packet is lost, except for the last.
    let mut player = self::player(&head(0, 2, &[]), Layout::Stereo);
    let last = vector.packets.len() - 1;
    let heard = play(&vector, &mut player, |i| i % 10 == 9 && i != last);
    let stats = player.pipeline().stats();
    let _ = writeln!(
        report,
        "{number:02} with losses: {} samples lost, {} concealed",
        stats.lost, stats.concealed
    );
    assert_eq!(heard.len() as i64, 2 * end, "{report}");
    assert!(heard.iter().all(|x| x.abs() <= 1.0));

    // 5.1 with this vector in all four streams.
    let table = [4, 2, 0, 4, 1, 2, 3, 5];
    let surround = Vector {
        packets: vector.packets.iter().map(|p| (four(&p.0), p.1)).collect(),
        end,
        audio: Default::default(),
    };
    let mut player = self::player(&head(1, 6, &table), Layout::Wave);
    let (mut next, mut position, mut peak) = (0, 0, 0.0f32);
    let mut block = [0.0; 6 * BLOCK];
    while player.state(0) != PlayerState::Ended {
        surround.supply(&mut player, &mut next, |_| false);
        let r = player.render(&mut block);
        for frame in block.chunks(6).take(r.frames) {
            // FL FR FC LFE BL BR, exactly as heard alone. Mono streams are the
            // mean of a stereo packet, which here is made before resampling.
            let (l, r) = (plain[0][2 * position], plain[0][2 * position + 1]);
            assert_eq!([frame[0], frame[1], frame[4], frame[5]], [l, r, l, r]);
            assert_eq!(frame[2], frame[3]);
            peak = peak.max((frame[2] - plain[1][position]).abs());
            position += 1;
        }
        player.report(position as u64 + BLOCK as u64, 0);
        assert!(position as i64 <= end);
    }
    assert_eq!(position as i64, end);
    // Half of the least step of 16 bits.
    let peak = peak * 32768.0;
    let _ = writeln!(
        report,
        "{number:02} 5.1: stereo pairs as heard alone, center and LFE within {peak:.3} LSB"
    );
    assert!(peak < 0.5, "{report}");

    let modes = [Mode::Silk, Mode::Hybrid, Mode::Celt].map(|mode| {
        let packets = vector.packets.iter();
        packets
            .filter(|p| Packet::parse(&p.0).unwrap().toc.mode() == mode)
            .count()
    });
    let _ = writeln!(
        report,
        "{number:02} SILK, Hybrid and CELT packets: {modes:?}"
    );
    report
}

/// A packet of four streams with the same contents.
fn four(data: &[u8]) -> Vec<u8> {
    let packet = Packet::parse(data).unwrap();
    let length = |n: usize| {
        if n < 252 {
            vec![n as u8]
        } else {
            let first = 252 + n % 4;
            vec![first as u8, ((n - first) / 4) as u8]
        }
    };
    // Self-delimited with code 3 and variable frame sizes (RFC 6716 appendix
    // B).
    let mut one = vec![data[0] | 3, 0x80 | packet.frames().len() as u8];
    for frame in packet.frames() {
        one.extend(length(frame.len()));
    }
    for frame in packet.frames() {
        one.extend(*frame);
    }
    let mut all = one.repeat(3);
    all.extend(data);
    all
}

fn main() {
    let dir = std::env::args().nth(1).expect("vector directory");
    let threads: Vec<_> = (1..=12)
        .map(|number| {
            let dir = dir.clone();
            std::thread::spawn(move || verify(&dir, number))
        })
        .collect();
    let mut failed = false;
    for thread in threads {
        match thread.join() {
            Ok(report) => print!("{report}"),
            Err(_) => failed = true,
        }
    }
    assert!(!failed);
    println!("playback of all vectors verified");
}
