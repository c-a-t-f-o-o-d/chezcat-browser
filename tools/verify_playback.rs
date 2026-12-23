//! Plays the official Opus test vectors (RFC 8251) as `A_OPUS` tracks, from
//! track metadata and packets to a simulated sound device, and compares what
//! is heard with the official audio at the reported positions.
//! Build with rustc --edition 2021 -O tools/verify_playback.rs
//! Run with the directory that holds testvector01.bit and the other files.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;

use opus::playback::*;
use opus::{Mode, OpusHead, Packet, StreamDecoder};
use std::collections::BTreeMap;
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
/// The same for the first 100 ms after seeks, all together, with the preroll of
/// 80 ms that is asked for and with 200 ms. Any decoder takes this long to
/// converge.
const MIN_SEEK_SNR: [f64; 2] = [6.0, 25.0];
/// What each seek alone may still cost from 700 ms after its target on, in dB.
const MAX_LATE_LOSS: f64 = 0.1;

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

    report += &verify_seeks(&vector, number, &plain[0]);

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

    // Left and right are alike in the last vector, which would prove nothing.
    if number < 12 {
        report += &verify_channels(&vector, number, 3 + number % 6);
    }

    // 5.1 with this vector in all four streams.
    let table = [4, 2, 0, 4, 1, 2, 3, 5];
    let surround = Vector {
        packets: vector
            .packets
            .iter()
            .map(|p| (join(&[&p.0[..]; 4]), p.1))
            .collect(),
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

/// Seeks to forty places, each of which must be right by itself.
fn verify_seeks(vector: &Vector, number: usize, continuous: &[f32]) -> String {
    const FRAMES: usize = 43_200;
    let end = vector.end;
    let mut player = player(&head(0, 2, &[]), Layout::Stereo);
    let mut errors = [0; 2].map(|_| Error::default());
    let (mut worst, mut judged) = (f64::MIN, 0);
    for i in 1..=40 {
        // Some targets are at a packet and some are not.
        let target = (end - FRAMES as i64) * (i * 7 % 41) / 41;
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
        // No more than there is, or the player would fade out.
        let frames = FRAMES.min(player.pipeline().available() as usize);
        assert!(frames >= 36_000, "{frames}");
        let mut heard = vec![0.0; 2 * frames];
        assert_eq!(player.render(&mut heard).frames, frames);
        player.report(frames as u64, 0);
        assert_eq!(player.clock(0).position, target + frames as i64);

        // The same bits as from a decoder that starts with the first packet that
        // was used, cut at the target.
        let decoded = player.pipeline().stats().decoded as usize;
        let first = next - (decoded - judged);
        judged = decoded;
        let start = vector.packets[first].1 - PRE_SKIP;
        assert!(start <= (target - 3840).max(-PRE_SKIP));
        let info = OpusHead::parse(&head(0, 2, &[])).unwrap();
        let mut plain = StreamDecoder::untrimmed(info).unwrap();
        let mut want = Vec::new();
        for (data, _) in &vector.packets[first..next] {
            want.extend(plain.decode(data).unwrap());
        }
        let want = want[2 * (target - start) as usize..].iter();
        assert!(
            heard
                .iter()
                .copied()
                .eq(want.take(2 * frames).map(|x| x.clamp(-1.0, 1.0))),
            "{number:02} seek {i}"
        );

        // Official audio at the same place.
        for (i, frame) in heard.chunks(2).enumerate().take(4800) {
            let want = vector.at(target + i as i64, 2);
            let error = &mut errors[many];
            frame.iter().zip(want).for_each(|(a, b)| error.add(*a, b));
        }
        let range = 33_600..frames;
        let snr = |audio: &[f32], shift: i64| {
            let mut error = Error::default();
            for i in range.clone() {
                let want = vector.at(target + i as i64 + shift, 2);
                let frame = &audio[2 * i..2 * i + 2];
                frame.iter().zip(want).for_each(|(a, b)| error.add(*a, b));
            }
            error.snr()
        };
        // Quiet places have little SNR in 16 bits, however they are reached.
        let without = snr(&continuous[2 * target as usize..], 0);
        let snr = [-1, 0, 1].map(|shift| snr(&heard, shift));
        worst = worst.max(without - snr[1]);
        assert!(
            snr[1] > snr[0] && snr[1] > snr[2],
            "{number:02} seek {i}: {snr:?}"
        );
    }
    let snr = errors.map(|e| e.snr());
    let report = format!(
        "{number:02} after each of 40 seeks: same bits as a decoder that starts there, SNR after 700 ms at most {worst:.1} dB below playback without a seek; first 100 ms {:.1} dB with 80 ms of preroll, {:.1} dB with 200 ms\n",
        snr[0], snr[1]
    );
    assert!(worst < MAX_LATE_LOSS, "{report}");
    assert!(
        snr[0] > MIN_SEEK_SNR[0] && snr[1] > MIN_SEEK_SNR[1],
        "{report}"
    );
    report
}

/// Coupled streams, mapping table, speakers in the order of RFC 7845 section
/// 5.1.1.2, and what each adds to the left side of a stereo mix according to
/// figures 4 to 9 there, for 3 to 8 channels.
type Surround = (u8, &'static [u8], &'static str, &'static [f32]);
const SURROUND: [Surround; 6] = [
    (1, &[0, 2, 1], "FL FC FR", &[0.585786, 0.414214, 0.0]),
    (
        2,
        &[0, 1, 2, 3],
        "FL FR BL BR",
        &[0.422650, 0.0, 0.366025, 0.211325],
    ),
    (
        2,
        &[0, 4, 1, 2, 3],
        "FL FC FR BL BR",
        &[0.650802, 0.460186, 0.0, 0.563611, 0.325401],
    ),
    (
        2,
        &[0, 4, 1, 2, 3, 5],
        "FL FC FR BL BR LFE",
        &[0.529067, 0.374107, 0.0, 0.458186, 0.264534, 0.374107],
    ),
    (
        3,
        &[0, 6, 1, 2, 3, 4, 5],
        "FL FC FR SL SR BC LFE",
        &[
            0.455310, 0.321953, 0.0, 0.394310, 0.227655, 0.278819, 0.321953,
        ],
    ),
    (
        3,
        &[0, 6, 1, 2, 3, 4, 5, 7],
        "FL FC FR SL SR BL BR LFE",
        &[
            0.388631, 0.274804, 0.0, 0.336565, 0.194316, 0.336565, 0.194316, 0.274804,
        ],
    ),
];
/// In the report of a vector that tells whether mono avoids phase inversion.
const INVERTED: &str = ", mono without phase inversion";
/// Speakers of WAVE files in the order of their mask bits.
const WAVE: &str = "FL FR FC LFE BL BR BC SL SR";

/// Surround sound with different audio in every channel. Each output channel has
/// to be the right one, and none of the others.
fn verify_channels(vector: &Vector, number: usize, channels: usize) -> String {
    let (coupled, table, speakers, left) = SURROUND[channels - 3];
    let streams = channels - usize::from(coupled);
    let speakers: Vec<&str> = speakers.split(' ').collect();
    // Each stream has its own order of the packets with the same duration.
    let count = vector.packets.len();
    let samples = |i: usize| Packet::parse(&vector.packets[i].0).unwrap().samples();
    let mut same: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    (0..count).for_each(|i| same.entry(samples(i)).or_default().push(i));
    let mut orders = vec![vec![0; count]; streams];
    for all in same.values() {
        for (at, &i) in all.iter().enumerate() {
            for (stream, order) in orders.iter_mut().enumerate() {
                order[i] = all[(at + stream * all.len() / streams) % all.len()];
            }
        }
    }
    let packets = (0..count).map(|i| {
        let parts: Vec<&[u8]> = orders.iter().map(|o| &vector.packets[o[i]].0[..]).collect();
        (join(&parts), vector.packets[i].1)
    });
    let last = i64::from(samples(count - 1));
    let end = vector.packets[count - 1].1 + last - PRE_SKIP;
    let surround = Vector {
        packets: packets.collect(),
        end: end - DISCARD.min(last),
        audio: Default::default(),
    };

    // Each stream by itself gives one or two of the decoded channels, with or
    // without phase inversion.
    let [source, upright] = [true, false].map(|inversion| {
        let mut alone: Vec<Vec<f32>> = Vec::new();
        for (stream, order) in orders.iter().enumerate() {
            let own = if stream < usize::from(coupled) { 2 } else { 1 };
            let info = OpusHead::parse(&head(0, own as u8, &[])).unwrap();
            let mut decoder = StreamDecoder::new(info).unwrap();
            decoder.set_phase_inversion(inversion);
            let audio: Vec<f32> = order
                .iter()
                .flat_map(|&k| decoder.decode(&vector.packets[k].0).unwrap())
                .collect();
            alone.extend((0..own).map(|c| audio.iter().skip(c).step_by(own).copied().collect()));
        }
        let channels = table.iter().map(|&i| alone[usize::from(i)].clone());
        channels.collect::<Vec<_>>()
    });
    for (i, a) in source.iter().enumerate() {
        assert!(source[..i].iter().all(|b| a != b), "channels are alike");
    }

    let h = head(
        1,
        channels as u8,
        &[&[streams as u8, coupled], table].concat(),
    );
    let frames = surround.end as usize;
    // The right side of a mix is the left one with the sides exchanged.
    let other = |name: &str| match name.split_at(1) {
        ("F" | "S" | "B", "L") => format!("{}R", &name[..1]),
        ("F" | "S" | "B", "R") => format!("{}L", &name[..1]),
        _ => name.to_string(),
    };
    let mirror = speakers.iter().map(|name| {
        let place = speakers.iter().position(|s| *s == other(name));
        left[place.unwrap()]
    });
    let right: Vec<f32> = mirror.collect();
    let mut inverted = false;
    for layout in [Layout::Source, Layout::Wave, Layout::Stereo, Layout::Mono] {
        let mut player = player(&h, layout);
        let heard = play_all(&surround, &mut player);
        let outputs = player.pipeline().channels();
        assert_eq!(heard.len(), frames * outputs, "{layout:?}");
        let is = |output: usize, want: &dyn Fn(usize) -> f32, limit: f32| {
            let got = heard.iter().skip(output).step_by(outputs);
            got.enumerate()
                .all(|(i, x)| (x - want(i).clamp(-1.0, 1.0)).abs() <= limit)
        };
        match layout {
            Layout::Source | Layout::Wave => {
                assert_eq!(outputs, channels);
                let order: Vec<&str> = if layout == Layout::Wave {
                    let used = WAVE.split(' ').filter(|s| speakers.contains(s));
                    used.collect()
                } else {
                    speakers.clone()
                };
                for (output, name) in order.iter().enumerate() {
                    for (speaker, audio) in speakers.iter().zip(&source) {
                        let same = is(output, &|i| audio[i], 0.0);
                        assert_eq!(same, speaker == name, "{layout:?} {output} {speaker}");
                    }
                }
            }
            Layout::Stereo => {
                for output in 0..2 {
                    for side in [left, &right] {
                        let mix = |i: usize| source.iter().zip(side).map(|(a, w)| a[i] * w).sum();
                        let same = is(output, &mix, 2e-5);
                        assert_eq!(same, (side == left) == (output == 0), "{output}");
                    }
                }
            }
            Layout::Mono => {
                assert_eq!(outputs, 1);
                // The mean of both sides, from streams without phase inversion.
                let weights = left.iter().zip(&right).map(|(l, r)| (l + r) / 2.0);
                let weights: Vec<f32> = weights.collect();
                let mix = |audio: &[Vec<f32>], weights: &[f32]| -> Vec<f32> {
                    let sum = |i| {
                        audio
                            .iter()
                            .zip(weights)
                            .map(|(a, w): (_, &f32)| a[i] * w)
                            .sum()
                    };
                    (0..frames).map(sum).collect()
                };
                let want = mix(&upright, &weights);
                assert!(is(0, &|i| want[i], 2e-5), "{number:02} mono of {channels}");
                // Everything that is wrong must differ by more than that.
                let wrong = |name: String, audio: &[Vec<f32>], weights: &[f32]| {
                    let got = mix(audio, weights);
                    assert!(!is(0, &|i| got[i], 2e-5), "{name} passes for {channels}");
                };
                wrong("silence".into(), &upright, &vec![0.0; channels]);
                wrong(
                    "plain mean".into(),
                    &upright,
                    &vec![1.0 / channels as f32; channels],
                );
                wrong("left side".into(), &upright, left);
                wrong("right side".into(), &upright, &right);
                for i in 0..channels {
                    for (name, factor) in
                        [("missing", 0.0), ("inverted", -1.0), ("1% louder", 1.01)]
                    {
                        let mut weights = weights.clone();
                        weights[i] *= factor;
                        wrong(format!("{} {name}", speakers[i]), &upright, &weights);
                    }
                    for k in 0..i {
                        if weights[i] != weights[k] {
                            let mut weights = weights.clone();
                            weights.swap(i, k);
                            wrong(
                                format!("{} for {}", speakers[i], speakers[k]),
                                &upright,
                                &weights,
                            );
                        }
                    }
                }
                // Where the streams use phase inversion it must be off.
                let cancelled = mix(&source, &weights);
                inverted = want
                    .iter()
                    .zip(&cancelled)
                    .any(|(a, b)| (a - b).abs() > 1e-3);
                assert!(!inverted || !is(0, &|i| cancelled[i], 2e-5));
            }
        }
    }
    let phase = if inverted { INVERTED } else { "" };
    format!("{number:02} {channels} different channels: each one in its place, stereo and mono mix as in RFC 7845{phase}\n")
}

/// Plays to the end and returns all samples.
fn play_all(vector: &Vector, player: &mut Player) -> Vec<f32> {
    let channels = player.pipeline().channels();
    let mut heard = Vec::new();
    let (mut next, mut written) = (0, 0);
    let mut block = vec![0.0; BLOCK * channels];
    while player.state(0) != PlayerState::Ended {
        vector.supply(player, &mut next, |_| false);
        let r = player.render(&mut block);
        heard.extend(&block[..r.frames * channels]);
        written += BLOCK as u64;
        player.report(written, 0);
        assert!(heard.len() <= vector.end as usize * channels);
    }
    heard
}

/// One packet of several streams from a packet of each.
fn join(parts: &[&[u8]]) -> Vec<u8> {
    let length = |n: usize| {
        if n < 252 {
            vec![n as u8]
        } else {
            let first = 252 + n % 4;
            vec![first as u8, ((n - first) / 4) as u8]
        }
    };
    let (last, others) = parts.split_last().unwrap();
    let mut all = Vec::new();
    for data in others {
        // Self-delimited with code 3 and variable frame sizes (RFC 6716
        // appendix B).
        let packet = Packet::parse(data).unwrap();
        all.extend([data[0] | 3, 0x80 | packet.frames().len() as u8]);
        for frame in packet.frames() {
            all.extend(length(frame.len()));
        }
        for frame in packet.frames() {
            all.extend(*frame);
        }
    }
    all.extend(*last);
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
    let mut inverted = 0;
    for thread in threads {
        match thread.join() {
            Ok(report) => {
                inverted += usize::from(report.contains(INVERTED));
                print!("{report}");
            }
            Err(_) => failed = true,
        }
    }
    assert!(!failed);
    assert!(
        inverted > 0,
        "no vector tells whether phase inversion is off"
    );
    println!("playback of all vectors verified");
}
