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
    for malformed in [false, true] {
        let mut p = stream.pipeline(Layout::Stereo);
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
