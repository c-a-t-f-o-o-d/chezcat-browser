//! The pipeline against a plain `StreamDecoder` that gets the same packets.

use super::super::super::celt::Random;
use super::super::super::silk::{hybrid_packet, packet as silk_packet, Layout as Silk, Rate};
use super::super::super::{Decoder, OpusHead};
use super::super::track::{head_bytes, TrackInfo};
use super::*;

const MS: i64 = 1_000_000;

fn track(head: &[u8]) -> OpusTrack {
    OpusTrack::new(&TrackInfo {
        codec_private: head,
        codec_delay_ns: None,
        seek_pre_roll_ns: Some(80_000_000),
        channels: None,
        sampling_frequency: None,
        timestamp_scale_ns: 1_000_000,
    })
    .unwrap()
}

fn config(layout: Layout) -> Config {
    Config {
        layout,
        ..Config::default()
    }
}

/// One frame with arbitrary contents.
fn frame(config: u8, stereo: bool, random: &mut Random, len: usize) -> Vec<u8> {
    let mut data = vec![config << 3 | u8::from(stereo) << 2];
    data.extend((0..len).map(|_| random.below(256) as u8));
    data
}

/// Joins one-frame packets of several streams.
fn multistream(streams: &[Vec<u8>]) -> Vec<u8> {
    let (last, others) = streams.split_last().unwrap();
    let mut data = Vec::new();
    for packet in others {
        assert!(packet.len() <= 252);
        data.extend([packet[0], packet.len() as u8 - 1]);
        data.extend(&packet[1..]);
    }
    data.extend(last);
    data
}

struct Stream {
    head: Vec<u8>,
    /// Packets with the number of samples before each.
    packets: Vec<(Vec<u8>, i64)>,
    samples: i64,
}

impl Stream {
    /// Frames of all modes and durations if `config` is `None`.
    fn new(head: Vec<u8>, count: usize, seed: u64, config: Option<u8>) -> Self {
        let mut random = Random::new(seed);
        let info = OpusHead::parse(&head).unwrap();
        let (mut packets, mut samples) = (Vec::new(), 0);
        for _ in 0..count {
            let config = config.unwrap_or(random.below(32) as u8);
            let streams: Vec<_> = (0..info.streams)
                .map(|_| {
                    let len = 40 + random.below(80);
                    let stereo = random.below(2) == 0;
                    frame(config, stereo, &mut random, len)
                })
                .collect();
            let data = multistream(&streams);
            let duration = first_duration(&data).unwrap();
            packets.push((data, samples));
            samples += duration;
        }
        Self {
            head,
            packets,
            samples,
        }
    }

    fn stereo(count: usize, seed: u64, config: Option<u8>) -> Self {
        Self::new(head_bytes(0, 2, &[], 312, 0), count, seed, config)
    }

    fn pipeline(&self, layout: Layout) -> AudioPipeline {
        AudioPipeline::new(track(&self.head), config(layout)).unwrap()
    }

    /// A packet with a timestamp in whole milliseconds.
    fn packet(&self, i: usize) -> EncodedPacket<'_> {
        let (data, at) = &self.packets[i];
        EncodedPacket {
            data,
            timestamp_ns: Some((at + 24).div_euclid(48) * MS),
            discard_ns: 0,
        }
    }

    /// Limited samples of the whole stream without its pre-skip.
    fn reference(&self) -> Vec<f32> {
        let mut decoder = StreamDecoder::new(OpusHead::parse(&self.head).unwrap()).unwrap();
        let packets = self.packets.iter();
        let mut all: Vec<f32> = packets
            .flat_map(|p| decoder.decode(&p.0).unwrap())
            .collect();
        limit(&mut all);
        all
    }
}

fn limit(samples: &mut [f32]) {
    samples.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0));
}

/// Reads all there is, which must be one stretch. Returns its start.
fn read_all(p: &mut AudioPipeline) -> (i64, Vec<f32>) {
    let mut out = vec![9.0; p.available() as usize * p.channels()];
    let first = p.position().unwrap_or(i64::MIN);
    if !out.is_empty() {
        let chunk = p.read(&mut out).unwrap();
        assert_eq!(chunk.frames * p.channels(), out.len());
        assert_eq!(chunk.position, first);
    }
    (first, out)
}

fn push(p: &mut AudioPipeline, packet: &EncodedPacket<'_>) -> Arrival {
    p.push(p.epoch(), packet).unwrap()
}

#[test]
fn every_way_of_reading_gives_the_same_samples() {
    // Gain and pre-skip are applied once, as by the plain decoder.
    let heads = [
        head_bytes(0, 1, &[], 312, 500),
        head_bytes(0, 2, &[], 11_971, -300),
        head_bytes(1, 6, &[4, 2, 0, 4, 1, 2, 3, 5], 312, 0),
        head_bytes(255, 3, &[2, 1, 2, 255, 0], 0, 0),
    ];
    std::thread::scope(|scope| {
        for (i, head) in heads.into_iter().enumerate() {
            scope.spawn(move || portions(&Stream::new(head, 150, i as u64, None)));
        }
    });
}

fn portions(stream: &Stream) {
    let want = stream.reference();
    let mut random = Random::new(77);
    for largest in [1500, 7000] {
        let mut p = stream.pipeline(Layout::Source);
        let mut got: Vec<f32> = Vec::new();
        let mut next = 0;
        let mut full = 0;
        let mut out = vec![0.0; largest * p.channels()];
        while !p.is_drained() {
            // Fill up now and then, else only top up.
            while random.below(4) != 0 && next <= stream.packets.len() {
                let epoch = p.epoch();
                let result = if next == stream.packets.len() {
                    p.finish(epoch).map(|()| Arrival::Continued)
                } else {
                    p.push(epoch, &stream.packet(next))
                };
                match result {
                    Ok(arrival) => assert!(!arrival.is_dropped()),
                    Err(e) => {
                        assert_eq!(e, PipelineError::Full);
                        full += 1;
                        break;
                    }
                }
                next += 1;
            }
            let frames = random.below(largest);
            let part = &mut out[..frames * p.channels()];
            if let Some(chunk) = p.read(part) {
                assert_eq!(chunk.position as usize * p.channels(), got.len());
                got.extend(&part[..chunk.frames * p.channels()]);
            }
        }
        assert!(largest > 1500 || full > 0);
        assert!(got == want);
        assert_eq!(p.stats().decoded, 150);
        assert_eq!(p.stats().lost, 0);
    }
}

#[test]
fn a_full_pipeline_changes_nothing() {
    let stream = Stream::stereo(200, 1, None);
    let mut p = stream.pipeline(Layout::Stereo);
    let mut next = 0;
    while p.push(p.epoch(), &stream.packet(next)).is_ok() {
        next += 1;
    }
    let before = (p.stats(), p.available(), p.memory());
    for _ in 0..3 {
        let again = p.push(p.epoch(), &stream.packet(next));
        assert_eq!(again, Err(PipelineError::Full));
    }
    assert_eq!((p.stats(), p.available(), p.memory()), before);
    let (_, mut got) = read_all(&mut p);
    for i in next..next + 5 {
        assert_eq!(push(&mut p, &stream.packet(i)), Arrival::Continued);
    }
    got.extend(read_all(&mut p).1);
    assert!(got[..] == stream.reference()[..got.len()]);
}

#[test]
fn padding_is_discarded_at_either_end() {
    let stream = Stream::stereo(10, 2, Some(31));
    let want = stream.reference();
    // 2.5 ms at the end, as nanoseconds that are no whole samples.
    for (ns, samples) in [(2_500_000, 120), (10_000, 0), (20_000_000, 960), (MS, 48)] {
        let mut p = stream.pipeline(Layout::Stereo);
        for i in 0..10 {
            let mut packet = stream.packet(i);
            packet.discard_ns = if i == 9 { ns } else { 0 };
            push(&mut p, &packet);
        }
        p.finish(p.epoch()).unwrap();
        let (at, got) = read_all(&mut p);
        assert_eq!((at, got.len()), (0, want.len() - 2 * samples));
        assert!(got[..] == want[..got.len()]);
        assert!(p.is_drained());
    }
    // More than a packet cannot be discarded.
    let mut p = stream.pipeline(Layout::Stereo);
    let mut packet = stream.packet(0);
    packet.discard_ns = i64::MAX;
    push(&mut p, &packet);
    assert_eq!(p.available(), 0);
    packet = stream.packet(1);
    packet.discard_ns = i64::MIN;
    push(&mut p, &packet);
    assert_eq!(p.available(), 0);
    // At the beginning of a packet the rest keeps its place.
    push(&mut p, &stream.packet(2));
    let mut packet = stream.packet(3);
    packet.discard_ns = -2_500_000;
    push(&mut p, &packet);
    let (at, got) = read_all(&mut p);
    let place = |sample: usize| 2 * (sample - 312);
    assert_eq!((at, got.len()), (0, place(3840)));
    let hole = |r: std::ops::Range<usize>| got[place(r.start)..place(r.end)].iter();
    assert!(got[..place(1920)].iter().all(|x| *x == 0.0));
    assert!(hole(1920..2880).eq(&want[place(1920)..place(2880)]));
    assert!(hole(2880..3000).all(|x| *x == 0.0));
    assert!(hole(3000..3840).eq(&want[place(3000)..place(3840)]));
}

#[test]
fn seeks_start_exactly_at_the_target() {
    let stream = Stream::stereo(400, 3, None);
    std::thread::scope(|scope| {
        for thread in 0..10 {
            let stream = &stream;
            scope.spawn(move || seeks(stream, thread));
        }
    });
}

/// Successive seeks in one pipeline.
fn seeks(stream: &Stream, thread: u64) {
    let mut random = Random::new(thread);
    let mut p = stream.pipeline(Layout::Stereo);
    for round in 0..6 {
        let last = stream.samples - 312;
        let target = match round {
            0 => 0,
            1 => 100,
            2 => last + 5000,
            _ => random.below(last as usize) as i64,
        };
        let plan = p.seek(ns_from_samples(target).unwrap()).unwrap();
        assert_eq!((p.available(), p.position()), (0, None));
        // The last packet that is not too late, or a few earlier ones.
        let first = (0..400)
            .rev()
            .find(|&i| stream.packet(i).timestamp_ns.unwrap() <= plan.decode_from_ns)
            .unwrap();
        let mut decoder = StreamDecoder::untrimmed(OpusHead::parse(&stream.head).unwrap()).unwrap();
        let mut start = None;
        let mut want = Vec::new();
        for i in first.saturating_sub(random.below(20))..400 {
            let arrival = match p.push(plan.epoch, &stream.packet(i)) {
                Ok(arrival) => arrival,
                Err(e) => {
                    assert_eq!(e, PipelineError::Full);
                    break;
                }
            };
            if arrival == Arrival::Skipped {
                assert!(i <= first && start.is_none());
                continue;
            }
            if start.is_none() {
                assert_eq!(arrival, Arrival::Started { converged: true });
                start = Some(stream.packets[i].1 - 312);
            }
            want.extend(decoder.decode(&stream.packets[i].0).unwrap());
        }
        limit(&mut want);
        let Some(start) = start else {
            // Everything ends before the preroll of a target behind the end.
            assert!(round == 2 && p.available() == 0);
            continue;
        };
        assert!(start <= (target - 3840).max(-312));
        let (at, got) = read_all(&mut p);
        if target >= last {
            assert!(got.is_empty());
            continue;
        }
        assert_eq!(at, target);
        assert!(got[..] == want[2 * (target - start) as usize..], "{round}");
        // From the beginning there is no difference at all.
        if start == -312 {
            assert!(got[..] == stream.reference()[2 * target as usize..][..got.len()]);
        }
    }
}

#[test]
fn a_seek_back_to_the_start_repeats_it_exactly() {
    // One mode at a time, since a change of mode also resets the decoder.
    let mut p = Stream::stereo(1, 0, None).pipeline(Layout::Stereo);
    for config in [9, 15, 31] {
        let stream = Stream::stereo(40, 15, Some(config));
        let want = stream.reference();
        for round in 0..4 {
            assert_eq!(p.seek(0).unwrap().decode_from_ns, 0);
            for i in 0..5 + 7 * round {
                push(&mut p, &stream.packet(i));
            }
            let (at, got) = read_all(&mut p);
            assert_eq!(at, 0);
            assert!(got[..] == want[..got.len()], "{config} {round}");
        }
    }
    // 80 ms before the target, as a timestamp that includes the pre-skip.
    let plan = p.seek(1000 * MS).unwrap();
    assert_eq!((plan.target, plan.decode_from_ns), (48_000, 926_500_000));
    assert_eq!(p.seek(-5).unwrap().target, 0);
}

#[test]
fn overlapping_packets_add_only_what_is_new() {
    let stream = Stream::stereo(3, 16, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &stream.packet(0));
    let early = EncodedPacket {
        timestamp_ns: Some(5 * MS),
        ..stream.packet(1)
    };
    assert_eq!(push(&mut p, &early), Arrival::Overlapping);
    let (at, got) = read_all(&mut p);
    let want = stream.reference();
    // The second packet starts 5 ms after the first and is 20 ms long.
    assert_eq!((at, got.len()), (0, 2 * (960 + 240 - 312)));
    let (first, second) = got.split_at(2 * (960 - 312));
    assert!(first == &want[..first.len()]);
    let end = 2 * (1920 - 312);
    assert!(second == &want[end - 2 * 240..end]);
}

#[test]
fn nothing_from_before_a_seek_survives() {
    let stream = Stream::stereo(50, 4, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    let old = p.epoch();
    push(&mut p, &stream.packet(0));
    let mut out = [0.0; 200];
    let chunk = p.read(&mut out).unwrap();
    assert!(p.is_current(&chunk));
    let plan = p.seek(0).unwrap();
    assert!(!p.is_current(&chunk));
    let stale = Err(PipelineError::Stale);
    assert_eq!(p.push(old, &stream.packet(1)), stale);
    assert_eq!(p.finish(old), Err(PipelineError::Stale));
    push(&mut p, &stream.packet(0));
    let chunk = p.read(&mut out).unwrap();
    assert!(p.is_current(&chunk));
    // A discontinuity refuses old packets, but what is queued stays valid.
    let epoch = p.discontinuity().unwrap();
    assert!(p.is_current(&chunk));
    assert_eq!(p.push(plan.epoch, &stream.packet(1)), stale);
    assert_eq!(
        p.push(epoch, &stream.packet(1)),
        Ok(Arrival::Started { converged: true })
    );
}

#[test]
fn an_ended_pipeline_opens_again_for_a_seek_but_not_after_cancellation() {
    let stream = Stream::stereo(50, 5, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    for i in 0..20 {
        push(&mut p, &stream.packet(i));
    }
    p.finish(p.epoch()).unwrap();
    assert!(!p.is_drained());
    let more = p.push(p.epoch(), &stream.packet(20));
    assert_eq!(more, Err(PipelineError::Finished));
    assert_eq!(p.finish(p.epoch()), Err(PipelineError::Finished));
    read_all(&mut p);
    assert!(p.is_drained());
    let plan = p.seek(0).unwrap();
    assert!(!p.is_drained());
    p.push(plan.epoch, &stream.packet(0)).unwrap();
    assert!(p.memory() > 100_000);

    let chunk = p.read(&mut [0.0; 2]).unwrap();
    p.cancel();
    assert_eq!((p.memory(), p.available(), p.is_drained()), (0, 0, true));
    assert!(!p.is_current(&chunk));
    assert_eq!(p.read(&mut [0.0; 2]), None);
    let cancelled = PipelineError::Cancelled;
    assert_eq!(p.push(plan.epoch, &stream.packet(1)), Err(cancelled));
    assert_eq!(p.finish(plan.epoch), Err(cancelled));
    assert_eq!(p.seek(0), Err(cancelled));
    assert_eq!(p.discontinuity(), Err(cancelled));
    let error = p.replace_track(track(&stream.head)).unwrap_err();
    assert_eq!(error, PipelineTrackError::Pipeline(cancelled));
}

#[test]
fn losses_are_concealed_in_place() {
    // Longer and longer gaps. The oracle conceals 120 ms and recovers the last
    // frame, and everything between is silent.
    let stream = Stream::stereo(600, 6, None);
    let mut random = Random::new(6);
    let mut p = stream.pipeline(Layout::Stereo);
    let mut decoder = StreamDecoder::untrimmed(OpusHead::parse(&stream.head).unwrap()).unwrap();
    let mut want: Vec<f32> = Vec::new();
    let mut got = Vec::new();
    let (mut lost, mut concealed) = (0, 0);
    let mut i = 0;
    while i < 600 {
        let (data, at) = &stream.packets[i];
        let missing = *at as usize - want.len() / 2;
        // Gaps below half a packet cannot be told from jitter.
        let arrival = push(&mut p, &stream.packet(i));
        if missing > 0 {
            assert_eq!(arrival, Arrival::AfterLoss(missing as i64));
            let packets = decoder.split(data).unwrap();
            let end = missing.min(packets[0].toc.frame_samples() as usize);
            let middle = (missing - end).min(5760);
            let mut part = Vec::new();
            if middle > 0 {
                decoder.conceal_into(middle, &mut part).unwrap();
                if middle + end < missing {
                    fade_out(&mut part, 2);
                }
            }
            part.resize(2 * (missing - end), 0.0);
            decoder.recover_into(&packets, end, &mut part).unwrap();
            want.extend(part);
            lost += missing;
            concealed += middle + end;
        }
        want.extend(decoder.decode(data).unwrap());
        got.extend(read_all(&mut p).1);
        // Lose whole packets that are long enough together.
        let resume = i + 2 + random.below(1 + i / 20);
        i += 1;
        if random.below(3) == 0 && resume < 600 {
            let gap = stream.packets[resume].1 - stream.packets[i].1;
            if gap > 480 && gap < MAX_AHEAD {
                i = resume;
            }
        }
    }
    limit(&mut want);
    assert!(lost > concealed && concealed > 100_000);
    assert_eq!(got.len(), want.len() - 624);
    assert!(got[..] == want[624..]);
    let stats = p.stats();
    assert_eq!(
        (stats.lost, stats.concealed),
        (lost as u64, concealed as u64)
    );
}

#[test]
fn redundant_copies_repair_a_loss() {
    // Each packet repeats the SILK frame before it, so the only trace of a loss
    // is a wrong prediction where the copy was read.
    let full = [[true; 2]];
    let packets: Vec<_> = (0..4)
        .map(|i| {
            silk_packet(&Silk {
                rate: Rate::Wb,
                milliseconds: 20,
                channels: 2,
                regular: &full,
                redundant: if i == 0 { &[] } else { &full },
                seeds: [40 + i, 39 + i],
                mid_only: true,
            })
        })
        .collect();
    let stream = Stream {
        head: head_bytes(0, 2, &[], 0, 0),
        packets: packets.into_iter().zip([0, 960, 1920, 2880]).collect(),
        samples: 3840,
    };
    // Without concealment too, since a copy is real audio.
    for (malformed, conceal) in [(false, 5760), (true, 5760), (false, 0), (true, 0)] {
        let config = Config {
            conceal,
            ..config(Layout::Stereo)
        };
        let mut p = AudioPipeline::new(track(&stream.head), config).unwrap();
        for i in 0..4 {
            if i == 2 {
                // A second frame that is not there.
                let bad = [stream.packets[2].0[0] | 2, 200];
                let bad = EncodedPacket {
                    data: &bad,
                    ..stream.packet(2)
                };
                if malformed {
                    assert!(matches!(push(&mut p, &bad), Arrival::Malformed(_)));
                }
                continue;
            }
            push(&mut p, &stream.packet(i));
        }
        let (_, got) = read_all(&mut p);
        assert!(got == stream.reference());
        assert_eq!((p.stats().lost, p.stats().concealed), (960, 960));
        assert_eq!(p.stats().malformed, u64::from(malformed));
    }
}

#[test]
fn unreadable_packets_keep_their_time() {
    let stream = Stream::stereo(10, 8, Some(31));
    let untimed = |i: usize| EncodedPacket {
        timestamp_ns: None,
        ..stream.packet(i)
    };
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &untimed(0));
    let empty = EncodedPacket::default();
    let error = super::super::super::OpusError::EmptyPacket;
    assert_eq!(push(&mut p, &empty), Arrival::Malformed(error));
    assert_eq!(push(&mut p, &untimed(2)), Arrival::AfterLoss(960));
    let huge = vec![31 << 3 | 3; MAX_STREAM_BYTES + 1];
    let huge = EncodedPacket {
        data: &huge,
        ..empty
    };
    assert_eq!(push(&mut p, &huge), Arrival::TooLarge);
    p.finish(p.epoch()).unwrap();
    // The last one is concealed at the end.
    assert_eq!(p.available(), 4 * 960 - 312);
    assert_eq!(p.stats().malformed, 2);
}

#[test]
fn damaged_frames_are_counted() {
    let stream = Stream::stereo(1, 8, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &stream.packet(0));
    assert_eq!(p.damaged_frames(), 0);
    // Cut off so much that the redundant frame is longer than the rest.
    let whole = hybrid_packet(
        &Silk {
            rate: Rate::Wb,
            milliseconds: 20,
            channels: 2,
            regular: &[[true; 2]],
            redundant: &[],
            seeds: [1, 0],
            mid_only: true,
        },
        true,
        false,
    );
    for len in 2..=whole.len() {
        let packet = EncodedPacket {
            data: &whole[..len],
            ..EncodedPacket::default()
        };
        push(&mut p, &packet);
        read_all(&mut p);
    }
    assert!(p.damaged_frames() > 0);
    assert_eq!(p.stats().malformed, 0);
    let count = p.damaged_frames();
    p.append_track(track(&stream.head)).unwrap();
    assert_eq!(p.damaged_frames(), count);
}

#[test]
fn late_starts_and_holes_are_silent() {
    let stream = Stream::stereo(10, 9, Some(31));
    let shifted = |i: usize, ms: i64| EncodedPacket {
        timestamp_ns: stream.packet(i).timestamp_ns.map(|t| t + ms * MS),
        ..stream.packet(i)
    };
    // Audio that begins after 5 s, and a seek into the time before it.
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &shifted(0, 5000));
    let (at, got) = read_all(&mut p);
    assert_eq!((at, got.len()), (0, 2 * (240_000 + 648)));
    assert!(got[..480_000].iter().all(|x| *x == 0.0));
    assert!(got[480_000..] == stream.reference()[..2 * 648]);
    p.seek(1000 * MS).unwrap();
    push(&mut p, &shifted(0, 5000));
    assert_eq!((p.position(), p.available()), (Some(48_000), 192_648));
    // Much later there is no point in waiting.
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &shifted(0, 3_600_000));
    assert_eq!((p.position(), p.available()), (Some(172_800_000), 648));
}

#[test]
fn discontinuities_and_tracks_follow_each_other() {
    let stream = Stream::stereo(10, 10, Some(31));
    let mono = Stream::new(head_bytes(0, 1, &[], 100, 0), 10, 11, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    push(&mut p, &stream.packet(0));
    p.discontinuity().unwrap();
    let mut packet = stream.packet(1);
    packet.timestamp_ns = Some(7_000 * MS);
    push(&mut p, &packet);
    p.append_track(track(&mono.head)).unwrap();
    push(&mut p, &mono.packet(0));
    let mut out = [0.0; 4000];
    let mut chunks = Vec::new();
    while let Some(chunk) = p.read(&mut out) {
        assert!(p.is_current(&chunk));
        chunks.push((chunk.position, chunk.frames));
        if chunk.position == 0 && chunks.len() == 3 {
            // Mono on both sides.
            let want: Vec<_> = mono.reference()[..860]
                .iter()
                .flat_map(|x| [*x; 2])
                .collect();
            assert!(out[..1720] == want);
        }
    }
    assert_eq!(chunks, [(0, 648), (336_000 - 312, 960), (0, 860)]);

    // With the layout of the source the number of channels may only change
    // together with the queue.
    let mut p = stream.pipeline(Layout::Source);
    push(&mut p, &stream.packet(0));
    let refused = p.append_track(track(&mono.head));
    assert_eq!(refused, Err(TrackError::ChannelChange.into()));
    assert_eq!((p.available(), p.epoch()), (648, Epoch(0)));
    p.replace_track(track(&mono.head)).unwrap();
    assert_eq!((p.available(), p.channels()), (0, 1));
    push(&mut p, &mono.packet(0));
    assert!(read_all(&mut p).1 == mono.reference()[..860]);
}

#[test]
fn surround_is_mixed_with_headroom() {
    let head = head_bytes(1, 6, &[4, 2, 0, 4, 1, 2, 3, 5], 0, 2000);
    let stream = Stream::new(head, 20, 13, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    let mut decoder = StreamDecoder::new(OpusHead::parse(&stream.head).unwrap()).unwrap();
    let mixer = Mixer::new(p.track().head(), Layout::Stereo).unwrap();
    let mut want = Vec::new();
    let mut loudest = 0.0f32;
    for i in 0..20 {
        push(&mut p, &stream.packet(i));
        let mut all = decoder.decode(&stream.packets[i].0).unwrap();
        loudest = all.iter().fold(loudest, |a, x| a.max(x.abs()));
        want.extend(&*mixer.mix(&mut all, &mut Vec::new()));
    }
    assert!(loudest > 1.0, "{loudest}");
    limit(&mut want);
    assert!(read_all(&mut p).1 == want);
}

#[test]
fn a_mix_that_overflows_is_silent() {
    let stream = Stream::new(head_bytes(2, 4, &[4, 0, 0, 1, 2, 3], 0, 0), 1, 1, Some(31));
    let mut p = stream.pipeline(Layout::Stereo);
    p.pcm = vec![f32::MAX, f32::MAX, 0.0, 0.0, 1.0, f32::NAN, 0.0, 0.0];
    p.pcm
        .extend([f32::MAX, -f32::MAX, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    p.pcm.iter_mut().take(2).for_each(|x| *x *= 4.0);
    p.queue_pcm(0, 0, 4);
    let (_, got) = read_all(&mut p);
    assert_eq!(got, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.5]);
    assert_eq!(p.stats().not_finite, 4);
}

#[test]
fn a_mono_mix_equals_mono_decoding() {
    let stream = Stream::stereo(100, 14, None);
    let mut p = stream.pipeline(Layout::Mono);
    let mut mono = Decoder::new(1).unwrap();
    let mut want = [Vec::new()];
    for (i, (data, _)) in stream.packets.iter().enumerate() {
        let packet = Packet::parse(data).unwrap();
        mono.decode(&packet, &mut want).unwrap();
        push(&mut p, &stream.packet(i));
        let start = want[0].len() - packet.samples() as usize;
        let (at, got) = read_all(&mut p);
        let want = &want[0][start.max(312)..];
        assert_eq!((at, got.len()), (start.max(312) as i64 - 312, want.len()));
        for (a, b) in got.iter().zip(want) {
            assert!((a - b.clamp(-1.0, 1.0)).abs() < 1e-4, "{a} {b}");
        }
    }
}

#[test]
fn small_buffers_are_refused() {
    let small = Config {
        capacity: Config::default().min_capacity() - 1,
        ..Config::default()
    };
    let head = head_bytes(0, 2, &[], 0, 0);
    let error = AudioPipeline::new(track(&head), small).unwrap_err();
    assert_eq!(error, TrackError::Capacity);
    let huge = Config {
        conceal: usize::MAX,
        ..small
    };
    assert!(AudioPipeline::new(track(&head), huge).is_err());
    let unnamed = head_bytes(255, 2, &[1, 1, 0, 1], 0, 0);
    let error = AudioPipeline::new(track(&unnamed), Config::default()).unwrap_err();
    assert_eq!(error, TrackError::Layout);
}

#[test]
fn the_smallest_buffer_never_blocks() {
    // The worst case is 120 ms behind a long gap.
    std::thread::scope(|scope| {
        for conceal in [0, 100, 960, 5760, 20_000] {
            scope.spawn(move || smallest(conceal));
        }
    });
}

fn smallest(conceal: usize) {
    let head = head_bytes(0, 2, &[], 0, 0);
    let mut c = Config {
        conceal,
        ..Config::default()
    };
    c.capacity = c.min_capacity();
    let mut p = AudioPipeline::new(track(&head), c).unwrap();
    for i in 0..20 {
        // Two frames of 60 ms.
        let data = [11 << 3 | 1, 1, 2, 3, 4, 5, 6];
        let packet = EncodedPacket {
            data: &data,
            timestamp_ns: Some(i * 1000 * MS),
            discard_ns: 0,
        };
        push(&mut p, &packet);
        let (_, got) = read_all(&mut p);
        assert_eq!(got.len(), 2 * if i == 0 { 5760 } else { 48_000 });
    }
}

#[test]
fn arbitrary_use_keeps_every_promise() {
    std::thread::scope(|scope| {
        for seed in 0..8 {
            scope.spawn(move || arbitrary_use(seed));
        }
    });
}

fn arbitrary_use(seed: u64) {
    let mut random = Random::new(seed);
    let stream = Stream::stereo(300, seed, None);
    let mono = Stream::new(head_bytes(0, 1, &[], 5000, 1000), 300, seed, None);
    let mut now = &stream;
    let mut p = stream.pipeline(Layout::Stereo);
    let mut next = 0;
    let mut out = vec![0.0; 20_000];
    // End of the last chunk, unless positions may jump now.
    let mut expected: Option<i64> = Some(0);
    for _ in 0..6000 {
        match random.below(60) {
            0 => {
                let target = random.below(now.samples as usize) as i64;
                let plan = p.seek(ns_from_samples(target).unwrap()).unwrap();
                next = (0..300)
                    .rev()
                    .find(|&i| now.packet(i).timestamp_ns.unwrap() <= plan.decode_from_ns)
                    .unwrap();
                expected = Some(target);
            }
            1 => {
                p.discontinuity().unwrap();
                next = random.below(300);
                expected = None;
            }
            2 => {
                now = if random.below(2) == 0 { &stream } else { &mono };
                p.replace_track(track(&now.head)).unwrap();
                (next, expected) = (0, Some(0));
            }
            3 => {
                now = if random.below(2) == 0 { &stream } else { &mono };
                p.append_track(track(&now.head)).unwrap();
                (next, expected) = (0, None);
            }
            4 => {
                let _ = p.finish(p.epoch());
            }
            5 => p.set_volume(random.below(3) as f32),
            6..=8 => next += random.below(5),
            9 => next = next.saturating_sub(random.below(3)),
            10..=35 => {
                next %= 300;
                let mut packet = now.packet(next);
                let mut data = packet.data.to_vec();
                let mut far = false;
                match random.below(20) {
                    0 => data.truncate(random.below(4)),
                    1 => data[0] = random.below(256) as u8,
                    2 => packet.timestamp_ns = None,
                    3 => {
                        packet.timestamp_ns = Some(random.below(1 << 40) as i64);
                        far = true;
                    }
                    4 => packet.discard_ns = random.below(1 << 26) as i64 - (1 << 25),
                    _ => {}
                }
                packet.data = &data;
                match p.push(p.epoch(), &packet) {
                    Ok(arrival) => {
                        let start = matches!(arrival, Arrival::Started { .. });
                        if arrival == Arrival::Jumped || (start && far) {
                            expected = None;
                        }
                        next += 1;
                    }
                    Err(e) => assert!(matches!(e, PipelineError::Full | PipelineError::Finished)),
                }
            }
            _ => {
                let frames = random.below(4000);
                if let Some(chunk) = p.read(&mut out[..2 * frames]) {
                    assert!(chunk.frames <= frames && p.is_current(&chunk));
                    assert!(expected.is_none_or(|e| e == chunk.position || chunk.frames == 0));
                    let samples = &out[..2 * chunk.frames];
                    assert!(samples.iter().all(|x| x.abs() <= 1.0));
                    if expected.is_some() {
                        expected = Some(chunk.position + chunk.frames as i64);
                    }
                }
            }
        }
        assert!(p.memory() < 2 * 4 * 48_000 + 200_000, "{}", p.memory());
    }
    let stats = p.stats();
    assert!(stats.decoded > 1000 && stats.lost > 0 && stats.malformed > 0);
    assert_eq!(stats.not_finite, 0);
}

#[test]
fn a_late_start_is_heard_when_its_timestamp_says() {
    let stream = Stream::stereo(10, 40, Some(31));
    let want = stream.reference();
    for ms in [0, 1, 2, 3, 4, 5, 7, 1000] {
        for seek in [false, ms < 3] {
            let mut p = stream.pipeline(Layout::Stereo);
            if seek {
                p.seek(0).unwrap();
            }
            for i in 0..10 {
                let mut packet = stream.packet(i);
                packet.timestamp_ns = packet.timestamp_ns.map(|at| at + ms * MS);
                push(&mut p, &packet);
            }
            let (at, got) = read_all(&mut p);
            let (silence, audio) = got.split_at(96 * ms as usize);
            assert_eq!(at, 0);
            assert!(silence.iter().all(|x| *x == 0.0), "{ms} ms");
            assert!(audio == want, "{ms} ms");
        }
    }
}

#[test]
fn repeated_packets_are_never_heard_twice() {
    let stream = Stream::stereo(10, 41, Some(31));
    let want = stream.reference();
    for ns in [0, 2_500_000, 10 * MS, 15 * MS, 20 * MS] {
        let mut p = stream.pipeline(Layout::Stereo);
        for i in 0..10 {
            let mut packet = stream.packet(i);
            packet.discard_ns = if i == 9 { ns } else { 0 };
            push(&mut p, &packet);
            let before = (p.available(), p.stats().decoded);
            assert_eq!(push(&mut p, &packet), Arrival::Duplicate, "{ns} {i}");
            assert_eq!((p.available(), p.stats().decoded), before);
        }
        p.finish(p.epoch()).unwrap();
        let (_, got) = read_all(&mut p);
        let discarded = 2 * samples_from_ns(ns) as usize;
        assert!(got[..] == want[..want.len() - discarded]);
    }
}

#[test]
fn unreadable_packets_at_the_end_keep_their_time() {
    let stream = Stream::stereo(20, 42, Some(31));
    // That these are two frames of 20 ms can still be read.
    let damaged = [31 << 3 | 1, 0];
    for conceal in [0, 100, 480, 5760] {
        for (count, timed) in [
            (1, true),
            (3, false),
            (40, true),
            (1000, true),
            (1000, false),
        ] {
            let mut p = AudioPipeline::new(
                track(&stream.head),
                Config {
                    conceal,
                    ..config(Layout::Stereo)
                },
            )
            .unwrap();
            for i in 0..20 {
                push(&mut p, &stream.packet(i));
            }
            let good = stream.samples - 312;
            let (_, before) = read_all(&mut p);
            assert_eq!(before.len() as i64, 2 * good);
            for i in 0..count {
                let packet = EncodedPacket {
                    data: &damaged,
                    timestamp_ns: timed.then_some((10 + i) * 40 * MS),
                    discard_ns: 0,
                };
                assert!(matches!(push(&mut p, &packet), Arrival::Malformed(_)));
            }
            p.finish(p.epoch()).unwrap();
            let lost = 1920 * count;
            let concealed = lost.min(conceal as i64 / 120 * 120);
            let (at, after) = read_all(&mut p);
            assert_eq!(
                (at, after.len() as i64),
                (good, 2 * lost),
                "{conceal} {count}"
            );
            let (sound, silence) = after.split_at(2 * concealed as usize);
            assert_eq!(sound.iter().any(|x| *x != 0.0), concealed > 0);
            assert!(silence.iter().all(|x| *x == 0.0));
            let stats = p.stats();
            assert_eq!(
                (stats.lost, stats.concealed),
                (lost as u64, concealed as u64)
            );
            assert!(p.is_drained());
        }
    }
}

/// An unreadable packet of 20 ms.
fn unreadable(ms: i64) -> EncodedPacket<'static> {
    EncodedPacket {
        data: &[31 << 3 | 3],
        timestamp_ns: Some(ms * MS),
        discard_ns: 0,
    }
}

#[test]
fn unreadable_packets_at_the_end_count_once_and_without_padding() {
    let stream = Stream::stereo(10, 43, Some(31));
    // Times and discarded milliseconds of packets after 200 ms of audio, and
    // the milliseconds that they add.
    type Case<'a> = (&'a [(i64, i64)], i64);
    let cases: [Case; 8] = [
        (&[(200, 0), (200, 0), (220, 0), (220, 0)], 40),
        (&[(200, 0), (220, 10), (220, 10)], 30),
        (&[(200, 20)], 0),
        // Others are missing before them.
        (&[(260, 0)], 80),
        (&[(200, 0), (300, 5)], 115),
        // Copies of packets that were heard.
        (&[(180, 0), (100, 0)], 0),
        (&[(180, 0), (200, 0)], 20),
        // A timestamp far away says nothing.
        (&[(200, 0), (90_000, 0)], 40),
    ];
    for (packets, ms) in cases {
        let mut p = stream.pipeline(Layout::Stereo);
        for i in 0..10 {
            push(&mut p, &stream.packet(i));
        }
        for &(at, discard) in packets {
            let packet = EncodedPacket {
                discard_ns: discard * MS,
                ..unreadable(at)
            };
            assert!(matches!(push(&mut p, &packet), Arrival::Malformed(_)));
        }
        p.finish(p.epoch()).unwrap();
        assert_eq!(p.available() as i64, 9600 - 312 + 48 * ms, "{packets:?}");
        assert_eq!(p.stats().lost as i64, 48 * ms);
    }
    // A damaged copy of the last packet, half of which was padding.
    let mut p = stream.pipeline(Layout::Stereo);
    for i in 0..10 {
        let mut packet = stream.packet(i);
        packet.discard_ns = if i == 9 { 10 * MS } else { 0 };
        push(&mut p, &packet);
    }
    push(&mut p, &unreadable(180));
    p.finish(p.epoch()).unwrap();
    assert_eq!((p.available(), p.stats().lost), (9600 - 480 - 312, 0));
    // A readable copy of an unreadable packet is welcome.
    let mut p = stream.pipeline(Layout::Stereo);
    for i in 0..10 {
        push(&mut p, &unreadable(20 * i as i64));
        let arrival = push(&mut p, &stream.packet(i));
        assert!(matches!(
            arrival,
            Arrival::Started { .. } | Arrival::Continued
        ));
    }
    assert!(read_all(&mut p).1 == stream.reference());
}

#[test]
fn unreadable_packets_without_audio_before_them_are_silent() {
    let stream = Stream::stereo(40, 44, Some(31));
    // A whole track, which is as long as its timestamps say. Nothing tells how
    // long the last packet is.
    let end = 39 * 960 - 312;
    let mut p = stream.pipeline(Layout::Stereo);
    for i in 0..40 {
        push(&mut p, &unreadable(20 * i));
    }
    p.finish(p.epoch()).unwrap();
    let (at, got) = read_all(&mut p);
    assert_eq!((at, got.len() as i64), (0, 2 * end));
    assert!(got.iter().all(|x| *x == 0.0));
    // The end of a track after a seek, without a trace of what was heard before.
    for i in 0..38 {
        p.seek(0).unwrap();
        push(&mut p, &stream.packet(0));
        let target = 20 * i * MS + 7 * MS;
        p.seek(target).unwrap();
        let lost = p.stats().lost as i64;
        for i in 0..40 {
            push(&mut p, &unreadable(20 * i));
        }
        p.finish(p.epoch()).unwrap();
        let (at, got) = read_all(&mut p);
        let left = end - samples_from_ns(target);
        assert_eq!((at, got.len() as i64), (samples_from_ns(target), 2 * left));
        // What was passed over on the way does not count.
        assert_eq!(p.stats().lost as i64 - lost, left);
        assert!(got.iter().all(|x| *x == 0.0));
    }
    // The first packets of a track. The others stay where they are, and what is
    // left of the pre-skip is not taken from them.
    for bad in 1..5 {
        let mut p = stream.pipeline(Layout::Stereo);
        for i in 0..40 {
            if i < bad {
                push(&mut p, &unreadable(20 * i as i64));
            } else {
                push(&mut p, &stream.packet(i));
            }
        }
        let (at, got) = read_all(&mut p);
        let silent = 2 * (960 * bad - 312);
        assert_eq!((at, got.len()), (0, 2 * (40 * 960 - 312)));
        assert!(got[..silent].iter().all(|x| *x == 0.0));
        assert!(got[silent..silent + 600].iter().any(|x| *x != 0.0));
    }
}

#[test]
fn pre_skip_is_left_out_whatever_happens_to_the_first_packet() {
    // 80 ms of pre-skip in packets of 20 ms.
    let stream = Stream::new(head_bytes(0, 2, &[], 3840, 0), 40, 45, Some(31));
    for first in [None, Some(1), Some(6)] {
        for bad in 0..3 {
            for ms in 0..3 {
                let mut p = stream.pipeline(Layout::Stereo);
                let supply = |p: &mut AudioPipeline, from: usize| {
                    for i in from..20 {
                        let packet = if i < bad {
                            unreadable(0)
                        } else {
                            stream.packet(i)
                        };
                        let at = Some((20 * i as i64 + ms) * MS);
                        push(
                            p,
                            &EncodedPacket {
                                timestamp_ns: at,
                                ..packet
                            },
                        );
                    }
                };
                if let Some(first) = first {
                    // Playback began in the middle, before a seek to the start.
                    supply(&mut p, first);
                    p.seek(0).unwrap();
                }
                supply(&mut p, 0);
                let (at, got) = read_all(&mut p);
                let start = 96 * ms as usize;
                assert_eq!((at, got.len()), (0, start + 2 * 16 * 960));
                assert!(got[..start].iter().all(|x| *x == 0.0));
                if bad == 0 {
                    assert!(got[start..] == stream.reference()[..got.len() - start]);
                }
            }
        }
    }
}

/// 200 ms of audio, then these packets with their discarded nanoseconds, then
/// the end. Returns what follows the audio, and the pipeline.
fn after_audio(
    stream: &Stream,
    conceal: usize,
    packets: &[EncodedPacket<'_>],
) -> (Vec<f32>, AudioPipeline) {
    let config = Config {
        conceal,
        ..config(Layout::Stereo)
    };
    let mut p = AudioPipeline::new(track(&stream.head), config).unwrap();
    for i in 0..10 {
        push(&mut p, &stream.packet(i));
    }
    assert_eq!(read_all(&mut p).1.len(), 2 * (9600 - 312));
    for packet in packets {
        push(&mut p, packet);
    }
    p.finish(p.epoch()).unwrap();
    (read_all(&mut p).1, p)
}

#[test]
fn a_repeated_packet_is_known_however_little_of_it_is_left() {
    let stream = Stream::stereo(11, 46, Some(31));
    for damaged in [true, false] {
        for discard_ns in [19_500_000, 19_979_167, 19_000_000, 10 * MS, 0, -19_500_000] {
            let packet = EncodedPacket {
                discard_ns,
                ..if damaged {
                    unreadable(200)
                } else {
                    stream.packet(10)
                }
            };
            let once = after_audio(&stream, 5760, &[packet]).0;
            let kept = 960 - samples_from_ns(discard_ns).max(0);
            assert_eq!(once.len() as i64, 2 * kept);
            for count in 2..5 {
                let (again, p) = after_audio(&stream, 5760, &vec![packet; count]);
                assert!(again == once, "{damaged} {discard_ns} {count}");
                let lost = 960 - samples_from_ns(discard_ns).abs();
                assert_eq!(p.stats().lost as i64, if damaged { lost } else { 0 });
            }
            // A damaged and a readable copy in either order.
            if discard_ns >= 0 {
                let other = EncodedPacket {
                    discard_ns,
                    ..if damaged {
                        stream.packet(10)
                    } else {
                        unreadable(200)
                    }
                };
                let (both, _) = after_audio(&stream, 5760, &[packet, other]);
                let good = if damaged { other } else { packet };
                let good = after_audio(&stream, 5760, &[good]).0;
                assert!(both == good, "{damaged} {discard_ns}");
            }
        }
    }
}

#[test]
fn nothing_is_heard_where_a_damaged_packet_has_leading_padding() {
    let stream = Stream::stereo(12, 47, Some(31));
    for conceal in [0, 480, 5760] {
        for lead in [1, 120, 480, 959, 960] {
            let discard_ns = -ns_from_samples(lead).unwrap();
            let bad = EncodedPacket {
                discard_ns,
                ..unreadable(200)
            };
            let good = EncodedPacket {
                discard_ns,
                ..stream.packet(10)
            };
            let lead = 2 * lead as usize;
            // At the end, once and twice, and like a readable packet.
            let readable = after_audio(&stream, conceal, &[good]).0;
            for packets in [&[bad][..], &[bad, bad]] {
                let (got, p) = after_audio(&stream, conceal, packets);
                let what = format!("{conceal} {lead}");
                assert_eq!(got.len(), readable.len(), "{what}");
                assert_eq!(got.len(), if lead == 1920 { 0 } else { 1920 }, "{what}");
                if lead < 1920 {
                    assert!(got[..lead].iter().all(|x| *x == 0.0), "{what}");
                    let heard = lead < 2 * conceal;
                    assert_eq!(got[lead..].iter().any(|x| *x != 0.0), heard, "{what}");
                }
                assert_eq!(p.stats().lost as usize, (1920 - lead) / 2);
                assert_eq!(
                    p.stats().concealed as usize,
                    conceal.min(960).saturating_sub(lead / 2)
                );
            }
            // Before another packet, which stays in its place.
            for last in [stream.packet(11), unreadable(220)] {
                let (got, _) = after_audio(&stream, conceal, &[bad, last]);
                assert_eq!(got.len(), 2 * 1920);
                assert!(got[..lead].iter().all(|x| *x == 0.0), "{conceal} {lead}");
            }
        }
    }
}

#[test]
fn nothing_is_queued_for_discarded_packets_at_the_end() {
    // All of these are discarded, at the end or from the beginning, and their
    // timestamps count them. Whether they can be read does not matter.
    let stream = Stream::stereo(14, 49, Some(31));
    for readable in 0..16 {
        for lead in 0..16 {
            let mut p = stream.pipeline(Layout::Stereo);
            for i in 0..14 {
                let k = i.max(10) - 10;
                let mut packet = stream.packet(i);
                if i >= 10 {
                    if readable >> k & 1 == 0 {
                        packet = unreadable(20 * i as i64);
                    }
                    packet.discard_ns = if lead >> k & 1 == 1 {
                        -20 * MS
                    } else {
                        20 * MS
                    };
                }
                push(&mut p, &packet);
            }
            p.finish(p.epoch()).unwrap();
            assert_eq!(p.available(), 9600 - 312, "{readable} {lead}");
            assert_eq!(p.stats().lost, 0);
        }
    }
}

#[test]
fn short_packets_with_padding_are_told_apart_by_their_bytes() {
    // Four or more packets of 2.5 ms share each tick of 10 ms.
    let stream = Stream::stereo(200, 50, Some(28));
    for discard in [60, -60] {
        let head = head_bytes(0, 2, &[], 0, 0);
        let track = OpusTrack::new(&TrackInfo {
            codec_private: &head,
            codec_delay_ns: None,
            seek_pre_roll_ns: None,
            channels: None,
            sampling_frequency: None,
            timestamp_scale_ns: 10_000_000,
        });
        let mut p = AudioPipeline::new(track.unwrap(), config(Layout::Stereo)).unwrap();
        let kept = 120 - discard.max(0);
        for (i, (data, _)) in (0..).zip(&stream.packets) {
            let packet = EncodedPacket {
                data,
                timestamp_ns: Some(kept * i / 480 * 10 * MS),
                discard_ns: ns_from_samples(discard).unwrap(),
            };
            assert!(!push(&mut p, &packet).is_dropped(), "{discard} {i}");
            assert_eq!(push(&mut p, &packet), Arrival::Duplicate, "{discard} {i}");
        }
        assert_eq!(p.available() as i64, 200 * kept);
    }
}

#[test]
fn discarded_samples_are_not_lost_even_without_audio_before_them() {
    // Two packets without their first 10 ms, in which the pre-skip lies, and one
    // that keeps 10 ms.
    let mut p = Stream::stereo(1, 51, Some(31)).pipeline(Layout::Stereo);
    // That these last 40 ms can still be read.
    let damaged = [31 << 3 | 1, 0];
    for (i, ms) in [-10, -10, 30].into_iter().enumerate() {
        let packet = EncodedPacket {
            data: &damaged,
            timestamp_ns: Some(40 * i as i64 * MS),
            discard_ns: ms * MS,
        };
        push(&mut p, &packet);
    }
    p.finish(p.epoch()).unwrap();
    assert_eq!(p.available(), 2 * 1920 + 480 - 312);
    let stats = p.stats();
    let lost = 2 * (1920 - 480) + 480;
    assert_eq!((stats.lost, stats.concealed), (lost, 0));
}

/// One packet of a made up track.
#[derive(Clone)]
struct Item {
    good: Vec<u8>,
    bad: Vec<u8>,
    timestamp_ns: Option<i64>,
    discard_ns: i64,
}

/// Packets with every kind of discarded samples, and where these must be.
struct Track {
    items: Vec<Item>,
    /// Position of the first sample of each packet.
    starts: Vec<i64>,
    /// Discarded samples that have a position.
    silent: Vec<std::ops::Range<i64>>,
    /// End of the audio.
    end: i64,
}

impl Track {
    /// `counted` tells whether timestamps count samples discarded at the end.
    fn new(seed: u64, counted: bool) -> Self {
        let mut random = Random::new(seed);
        // CELT frames of one duration, or of any.
        let fixed = (!seed.is_multiple_of(5)).then(|| random.below(4));
        let (mut at, mut end) = (-312i64, -312i64);
        let mut t = Self {
            items: vec![],
            starts: vec![],
            silent: vec![],
            end,
        };
        let mut laced = 0;
        for _ in 0..60 {
            let size = fixed.unwrap_or_else(|| random.below(4));
            let duration = 120 << size;
            let mut stream = |stereo| frame(28 + size as u8, stereo, &mut random, 30);
            let pair = [stream(true), stream(false)];
            let steps = duration / 120;
            let part = 120 * (1 + random.below(steps as usize) as i64);
            let discard = match random.below(6) {
                0 => part,
                1 => -part,
                _ => 0,
            };
            // Nothing but the first frame of a block has a timestamp.
            let first = laced == 0;
            laced = if first { random.below(4) } else { laced - 1 };
            // At the end of a block or at its beginning.
            let discard = match discard {
                d if d > 0 && laced > 0 => 0,
                d if d < 0 && !first => 0,
                d => d,
            };
            t.items.push(Item {
                good: multistream(&pair),
                // The second stream is missing.
                bad: multistream(&[pair[0].clone(), vec![]]),
                timestamp_ns: first.then_some((at + 312 + 24).div_euclid(48) * MS),
                discard_ns: ns_from_samples(discard).unwrap(),
            });
            t.starts.push(at);
            let audio = at - discard.min(0)..at + duration - discard.max(0);
            t.silent.push(at..audio.start);
            if !audio.is_empty() {
                end = audio.end;
            }
            at = audio.end.max(at);
            if discard > 0 && counted {
                t.silent.push(audio.end..audio.end + discard);
                at += discard;
            }
        }
        t.end = end;
        t
    }
}

#[test]
fn damaged_packets_take_the_time_of_readable_ones() {
    std::thread::scope(|scope| {
        for thread in 0..8 {
            scope.spawn(move || (0..25).for_each(|i| damaged(8 * i + thread)));
        }
    });
}

fn damaged(seed: u64) {
    let counted = seed.is_multiple_of(2);
    let t = Track::new(seed, counted);
    let mut random = Random::new(seed + 1000);
    let head = head_bytes(1, 3, &[2, 1, 0, 2, 1], 312, 0);
    for bad in [0, 20, 60, 100] {
        let conceal = [0, 480, 5760][random.below(3)];
        let config = Config {
            conceal,
            capacity: 200_000,
            ..config(Layout::Source)
        };
        let mut p = AudioPipeline::new(track(&head), config).unwrap();
        // From the start, then after seeks.
        for round in 0..4 {
            let mut target = 0;
            let mut first = 0;
            if round > 0 {
                target = random.below(t.end.max(1) as usize) as i64;
                let plan = p.seek(ns_from_samples(target).unwrap()).unwrap();
                assert_eq!(plan.target, target);
                let before = |i: &usize| {
                    let at = t.items[*i].timestamp_ns;
                    at.is_some_and(|at| at <= plan.decode_from_ns)
                };
                first = (0..t.items.len()).rev().find(before).unwrap_or(0);
            }
            let what = format!("seed {seed}, {bad}% damaged, round {round}, conceal {conceal}");
            let mut i = first;
            while i < t.items.len() {
                // Whole blocks come twice.
                let next = (i + 1..t.items.len()).find(|&k| t.items[k].timestamp_ns.is_some());
                let block = i..next.unwrap_or(t.items.len());
                let good: Vec<bool> = block.clone().map(|_| random.below(100) >= bad).collect();
                for copy in 0..1 + usize::from(random.below(4) == 0) {
                    for (item, good) in t.items[block.clone()].iter().zip(&good) {
                        let packet = EncodedPacket {
                            data: if *good { &item.good } else { &item.bad },
                            timestamp_ns: item.timestamp_ns,
                            discard_ns: item.discard_ns,
                        };
                        let arrival = push(&mut p, &packet);
                        let malformed = matches!(arrival, Arrival::Malformed(_));
                        assert_eq!(malformed, !good, "{what}");
                        assert!(
                            copy == 0 || arrival.is_dropped() || arrival == Arrival::Skipped,
                            "{what}: {arrival:?}"
                        );
                    }
                }
                i = block.end;
            }
            p.finish(p.epoch()).unwrap();
            assert!(conceal > 0 || p.stats().concealed == 0, "{what}");
            let (at, got) = read_all(&mut p);
            let frames = got.len() as i64 / 3;
            assert_eq!((at, at + frames), (target, t.end), "{what}");
            for range in &t.silent {
                let range = range.start.clamp(at, t.end)..range.end.clamp(at, t.end);
                let part = &got[3 * (range.start - at) as usize..3 * (range.end - at) as usize];
                assert!(part.iter().all(|x| *x == 0.0), "{what}: {range:?}");
            }
        }
    }
}

#[test]
fn nothing_is_made_up_without_concealment() {
    // CELT has no copies of earlier frames.
    let stream = Stream::stereo(12, 48, Some(31));
    for conceal in [0, 119] {
        let config = Config {
            conceal,
            ..config(Layout::Stereo)
        };
        let mut p = AudioPipeline::new(track(&stream.head), config).unwrap();
        for i in (0..12).filter(|i| i % 5 < 3) {
            push(&mut p, &stream.packet(i));
        }
        let (_, heard) = read_all(&mut p);
        assert_eq!(heard.len(), 2 * (12 * 960 - 312));
        for first in [3, 8] {
            let lost = &heard[2 * (first * 960 - 312)..][..2 * 1920];
            assert!(lost.iter().all(|x| *x == 0.0));
        }
        assert_eq!((p.stats().lost, p.stats().concealed), (4 * 960, 0));
    }
}

#[test]
fn only_the_channels_of_a_stream_with_a_copy_are_recovered() {
    let full = [[true; 2]];
    let head = head_bytes(1, 3, &[2, 1, 0, 1, 2], 0, 0);
    for conceal in [0, 119, 120, 5760] {
        let config = Config {
            conceal,
            ..config(Layout::Source)
        };
        let mut p = AudioPipeline::new(track(&head), config).unwrap();
        let mut rng = Random::new(51);
        for i in [0, 1, 3] {
            let a = silk_packet(&Silk {
                rate: Rate::Wb,
                milliseconds: 20,
                channels: 2,
                regular: &full,
                redundant: if i == 0 { &[] } else { &full },
                seeds: [40 + i, 39 + i],
                mid_only: true,
            });
            let b = frame(31, false, &mut rng, 80);
            let d = multistream(&[a, b]);
            let packet = EncodedPacket {
                data: &d,
                timestamp_ns: Some(i as i64 * 20 * MS),
                discard_ns: 0,
            };
            push(&mut p, &packet);
        }
        let (_, got) = read_all(&mut p);
        let gap = &got[3 * 1920..3 * 2880];
        let counts = [0, 1, 2].map(|i| {
            let channel = gap.iter().skip(i).step_by(3);
            channel.filter(|v| **v != 0.0).count()
        });
        assert!(counts[0] > 900 && counts[1] > 900, "{counts:?}");
        if conceal < 120 {
            assert_eq!(counts[2], 0);
        } else {
            assert!(counts[2] > 900);
        }
        assert_eq!((p.stats().lost, p.stats().concealed), (960, 960));
    }
}

/// One packet with all frames of some one-frame packets of the same kind, for
/// the last stream or `delimited` for one before it.
fn pack(frames: &[Vec<u8>], delimited: bool) -> Vec<u8> {
    let length = |n: usize| match n {
        0..=251 => vec![n as u8],
        _ => vec![252 + (n % 4) as u8, ((n - 252) / 4) as u8],
    };
    let count = frames.len() as u8;
    let mut data = vec![frames[0][0]];
    if count > 1 {
        data[0] |= 3;
        data.push(0x80 | count);
    }
    let told = frames.len() - usize::from(!delimited);
    data.extend(frames[..told].iter().flat_map(|f| length(f.len() - 1)));
    data.extend(frames.iter().flat_map(|f| &f[1..]));
    data
}

/// Frames for 20 or 60 ms of a stream, some with copies of what was before.
fn any_frames(random: &mut Random, channels: usize, long: bool, whole: bool) -> Vec<Vec<u8>> {
    let stereo = channels == 2;
    let kind = random.below(if whole { 3 } else { 5 });
    let (milliseconds, count): (usize, _) = match (kind, long) {
        (1 | 2, false) | (2, true) => (20, if long { 3 } else { 1 }),
        (1, true) => (60, 1),
        (0, _) => (20, if long { 3 } else { 1 }),
        _ => (10, if long { 6 } else { 2 }),
    };
    let rate = [Rate::Nb, Rate::Wb][random.below(2)];
    let mut one = || {
        let parts = milliseconds.div_ceil(20);
        let regular = vec![[true, stereo]; parts];
        let copies: Vec<_> = (0..parts)
            .map(|_| [random.below(3) > 0, stereo && random.below(2) == 0])
            .collect();
        let silk = Silk {
            rate: if kind == 2 { Rate::Wb } else { rate },
            milliseconds,
            channels,
            regular: &regular,
            redundant: if random.below(3) == 0 { &[] } else { &copies },
            seeds: [random.below(999) as u64, random.below(999) as u64],
            mid_only: random.below(2) == 0,
        };
        match kind {
            0 => frame(31, stereo, random, 80),
            4 => frame(30, stereo, random, 60),
            2 => hybrid_packet(&silk, random.below(2) == 0, true),
            _ => silk_packet(&silk),
        }
    };
    (0..count).map(|_| one()).collect()
}

#[test]
fn every_stream_of_a_packet_sounds_as_if_it_was_alone() {
    // What one stream lacks or has changes nothing for the others, neither in a
    // gap nor behind it.
    let head = head_bytes(255, 4, &[3, 1, 0, 1, 2, 3], 0, 0);
    let mut kinds = [0; 4];
    for seed in 0..60 {
        let mut random = Random::new(seed);
        // With concealment a loss is filled in steps of the longest frame.
        let conceal = [0, 0, 5760][seed as usize % 3];
        let config = Config {
            conceal,
            ..config(Layout::Source)
        };
        let new = |head: &[u8]| AudioPipeline::new(track(head), config).unwrap();
        let mut together = new(&head);
        let mut alone = [2, 1, 1].map(|n| new(&head_bytes(0, n, &[], 0, 0)));
        let mut at = 0;
        for _ in 0..60 {
            let long = conceal == 0 && random.below(3) == 0;
            let streams = [2, 1, 1].map(|n| any_frames(&mut random, n, long, conceal > 0));
            let timestamp_ns = Some(at * MS);
            at += if long { 60 } else { 20 };
            if random.below(3) == 0 {
                continue;
            }
            let mut data = Vec::new();
            let before = [&together, &alone[0], &alone[1], &alone[2]].map(|p| p.stats().concealed);
            for (i, frames) in streams.iter().enumerate() {
                data.extend(pack(frames, i < 2));
                let packet = EncodedPacket {
                    data: &pack(frames, false),
                    timestamp_ns,
                    discard_ns: 0,
                };
                assert!(!push(&mut alone[i], &packet).is_dropped());
            }
            let packet = EncodedPacket {
                data: &data,
                timestamp_ns,
                discard_ns: 0,
            };
            let arrival = push(&mut together, &packet);
            assert!(!arrival.is_dropped());
            let after = [&together, &alone[0], &alone[1], &alone[2]].map(|p| p.stats().concealed);
            let filled = [0, 1, 2, 3].map(|i| after[i] - before[i]);
            assert_eq!(filled[0], *filled[1..].iter().max().unwrap());
            if conceal == 0 && matches!(arrival, Arrival::AfterLoss(_)) {
                kinds[filled[1..].iter().filter(|n| **n > 0).count()] += 1;
            }
            let (position, got) = read_all(&mut together);
            for (i, p) in alone.iter_mut().enumerate() {
                let (first, channels) = ([0, 2, 3][i], p.channels());
                let (start, want) = read_all(p);
                assert_eq!((start, want.len()), (position, got.len() / 4 * channels));
                let own = got.chunks(4).flat_map(|f| &f[first..first + channels]);
                assert!(own.eq(&want), "{seed} {conceal} {at} {i}");
            }
        }
    }
    assert!(kinds.iter().all(|n| *n > 4), "{kinds:?}");
}

#[test]
fn damaged_packets_with_different_bytes_keep_their_time() {
    // 0.25 ms are left of each, so rounding gives them the same timestamp. That
    // of the next readable packet counts what is discarded, or not.
    let stream = Stream::stereo(12, 52, Some(31));
    let bad = [[31 << 3 | 3], [30 << 3 | 3], [31 << 3 | 7]];
    for conceal in [0, 5760] {
        for (sent, count) in [(vec![0, 0, 0], 1), (vec![0, 1, 1], 2), (vec![0, 1, 2], 3)] {
            for (next, counted) in [(200, 0), (201, 0), (220, 948)] {
                let what = (conceal, &sent, next);
                let config = Config {
                    conceal,
                    ..config(Layout::Stereo)
                };
                let mut p = AudioPipeline::new(track(&stream.head), config).unwrap();
                for i in 0..10 {
                    push(&mut p, &stream.packet(i));
                }
                read_all(&mut p);
                for i in &sent {
                    let packet = EncodedPacket {
                        data: &bad[*i],
                        timestamp_ns: Some(200 * MS),
                        discard_ns: 19_750_000,
                    };
                    assert!(matches!(push(&mut p, &packet), Arrival::Malformed(_)));
                }
                let good = EncodedPacket {
                    timestamp_ns: Some(next * MS),
                    ..stream.packet(10)
                };
                let lost = 12 * count + counted;
                assert_eq!(push(&mut p, &good), Arrival::AfterLoss(lost), "{what:?}");
                let (start, got) = read_all(&mut p);
                assert_eq!((start, got.len() as i64), (9288, 2 * (lost + 960)));
                assert_eq!(p.stats().lost as i64, 12 * count, "{what:?}");
            }
        }
    }
}
