//! Behavior across packets: damage, loss, recovery and changes of mode. The
//! expected audio comes from the layer decoders, driven by hand.

use super::super::celt::Random;
use super::super::silk::{hybrid_packet, packet as silk_packet, Layout};
use super::*;

fn bytes(config: u8, stereo: bool, random: &mut Random, len: usize) -> Vec<u8> {
    let mut data = vec![config << 3 | u8::from(stereo) << 2];
    data.extend((0..len).map(|_| random.below(256) as u8));
    data
}

fn decode(d: &mut Decoder, data: &[u8]) -> Frame {
    let mut out = vec![Vec::new(); d.channels];
    d.decode(&Packet::parse(data).unwrap(), &mut out).unwrap();
    out.resize(2, vec![]);
    [out.remove(0), out.remove(0)]
}

fn conceal(d: &mut Decoder, samples: usize) -> Frame {
    let mut out = vec![Vec::new(); d.channels];
    d.conceal(samples, &mut out).unwrap();
    out.resize(2, vec![]);
    [out.remove(0), out.remove(0)]
}

fn recover(d: &mut Decoder, data: &[u8]) -> Frame {
    let mut out = vec![Vec::new(); d.channels];
    d.recover(&Packet::parse(data).unwrap(), &mut out).unwrap();
    out.resize(2, vec![]);
    [out.remove(0), out.remove(0)]
}

/// Redundant CELT frame of a one-frame packet, `None` if damaged.
fn redundancy(data: &[u8]) -> Option<Option<(bool, usize)>> {
    let (toc, data) = (Toc(data[0]), &data[1..]);
    if toc.mode() == Mode::Celt {
        return Some(None);
    }
    let mut dec = RangeDecoder::new(data);
    let coded = 1 + usize::from(toc.is_stereo());
    let ms = toc.frame_samples() as usize / 48;
    SilkDecoder::default()
        .decode(&mut dec, silk_rate(toc), ms, coded, Layer::Regular)
        .unwrap();
    find_redundancy(&mut dec, toc.mode(), data.len()).ok()
}

/// A random packet that decodes, with the given place of a redundant frame.
fn pick(random: &mut Random, configs: &[u8], channels: usize, place: Option<bool>) -> Vec<u8> {
    loop {
        let config = configs[random.below(configs.len())];
        let stereo = random.below(2) == 0;
        let data = match place {
            // Random bytes would nearly never have the flag, which is 1/4096.
            Some(beginning) if Toc(config << 3).mode() == Mode::Hybrid => {
                let regular = [[true, stereo]];
                let layout = Layout {
                    rate: Rate::Wb,
                    milliseconds: [10, 20][usize::from(config % 2)],
                    channels: 1 + usize::from(stereo),
                    regular: &regular,
                    redundant: &[],
                    seeds: [random.below(1 << 30) as u64, 0],
                    mid_only: false,
                };
                hybrid_packet(&layout, beginning, config > 13)
            }
            _ => {
                let len = 40 + random.below(200);
                bytes(config, stereo, random, len)
            }
        };
        if redundancy(&data).is_some_and(|r| r.map(|r| r.0) == place) {
            let mut d = Decoder::new(channels).unwrap();
            decode(&mut d, &data);
            if d.final_range().is_some() {
                return data;
            }
        }
    }
}

const SILK_WB: [u8; 4] = [8, 9, 10, 11];
const HYBRID: [u8; 4] = [12, 13, 14, 15];
const CELT: [u8; 6] = [18, 21, 23, 27, 30, 31];

/// The part of a frame that a layer decodes alone, on the given history.
fn silk_part(silk: &mut Decoder, data: &[u8]) -> Frame {
    let toc = Toc(data[0]);
    let mut dec = RangeDecoder::new(&data[1..]);
    let coded = 1 + usize::from(toc.is_stereo());
    let ms = toc.frame_samples() as usize / 48;
    let rate = silk_rate(toc);
    let signals = silk
        .silk
        .decode(&mut dec, rate, ms, coded, Layer::Regular)
        .unwrap();
    let mut out = [vec![], vec![]];
    silk.resample(rate, signals, &mut out);
    out
}

fn split(samples: &[f32], channels: usize) -> Frame {
    let mut out = [vec![], vec![]];
    for (c, out) in out.iter_mut().enumerate().take(channels) {
        out.extend(samples.iter().skip(c).step_by(channels));
    }
    out
}

fn celt_part(celt: &mut CeltDecoder, data: &[u8], config: &FrameConfig, channels: usize) -> Frame {
    let mut out = vec![0.0; config.size().samples() * channels];
    let mut dec = RangeDecoder::new(data);
    celt.decode(&mut dec, config, data.len(), &mut out).unwrap();
    split(&out, channels)
}

#[test]
fn a_rejected_frame_equals_a_lost_one() {
    // By mode of the last good frame and mode of the damaged one.
    let mut seen = [[0; 3]; 3];
    let total: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8u64).map(|s| scope.spawn(move || reject(s))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    for part in total {
        for (seen, part) in seen.as_flattened_mut().iter_mut().zip(part.as_flattened()) {
            *seen += part;
        }
    }
    assert_eq!(seen, [[48; 3]; 3]);
}

fn reject(stream: u64) -> [[usize; 3]; 3] {
    let mut random = Random::new(900 + stream);
    let channels = 1 + stream as usize % 2;
    let mut seen = [[0; 3]; 3];
    let mut a = Decoder::new(channels).unwrap();
    let mut b = a.clone();
    let lead = [&SILK_WB[..], &HYBRID, &CELT];
    for round in 0..54 {
        let place = [None, Some(false), Some(true)][round / 3 % 3].filter(|_| round % 3 != 2);
        let good = pick(&mut random, lead[round % 3], channels, place);
        assert_eq!(decode(&mut a, &good), decode(&mut b, &good));
        // Search on copies for damage, then apply it to one decoder and an
        // announced loss to the other.
        let kind = round / 3 % 3;
        let damaged = (0..200).find_map(|_| {
            let config = lead[kind][random.below(lead[kind].len())];
            let len = 200 + random.below(800);
            let data = bytes(config, random.below(2) == 0, &mut random, len);
            let mut probe = a.clone();
            decode(&mut probe, &data);
            probe.final_range().is_none().then_some(data)
        });
        let damaged = damaged.expect("a damaged frame");
        seen[round % 3][kind] += 1;
        let samples = Toc(damaged[0]).frame_samples() as usize;
        assert_eq!(decode(&mut a, &damaged), conceal(&mut b, samples));
        assert_eq!(a.final_range(), None);
        for _ in 0..2 {
            let configs = lead[random.below(3)];
            let next = pick(&mut random, configs, channels, None);
            assert_eq!(decode(&mut a, &next), decode(&mut b, &next));
            assert_eq!(a.final_range(), b.final_range());
        }
    }
    seen
}

#[test]
fn damage_inside_a_packet_costs_only_that_frame() {
    let mut random = Random::new(41);
    for round in 0..20 {
        let config = HYBRID[round % 4];
        let mut single = Decoder::new(2).unwrap();
        let mut whole = vec![config << 3 | 4 | 3, 3];
        let mut want = [vec![], vec![]];
        for damaged in [false, true, false] {
            let frame = (0..500)
                .map(|_| bytes(config, true, &mut random, 300))
                .find(|frame| {
                    let mut probe = single.clone();
                    decode(&mut probe, frame);
                    probe.final_range().is_none() == damaged
                })
                .unwrap();
            let part = if damaged {
                conceal(&mut single, Toc(frame[0]).frame_samples() as usize)
            } else {
                decode(&mut single, &frame)
            };
            want.iter_mut().zip(part).for_each(|(w, p)| w.extend(p));
            whole.extend(&frame[1..]);
        }
        let mut d = Decoder::new(2).unwrap();
        assert_eq!(decode(&mut d, &whole), want);
        assert_eq!(d.final_range(), single.final_range());
    }
}

#[test]
fn zero_samples_of_loss_change_nothing() {
    for channels in [1, 2] {
        let mut random = Random::new(77);
        let mut a = Decoder::new(channels).unwrap();
        let mut b = a.clone();
        let modes = [&SILK_WB[..], &HYBRID, &CELT];
        for i in 0..120 {
            // Includes the warmed state after a redundant frame at the end.
            let place = (i % 3 == 0).then_some(false);
            let configs = if place.is_some() {
                modes[random.below(2)]
            } else {
                modes[random.below(3)]
            };
            let data = pick(&mut random, configs, channels, place);
            assert_eq!(decode(&mut a, &data), decode(&mut b, &data));
            if i % 7 == 6 {
                assert_eq!(conceal(&mut a, 240), conceal(&mut b, 240));
            }
            let range = a.final_range();
            assert_eq!(conceal(&mut a, 0), [vec![], vec![]]);
            assert_eq!(a.final_range(), range);
        }
        let mut wrong = vec![Vec::new(); 3];
        assert!(a.conceal(0, &mut wrong).is_err());
    }
    let mut silk = SilkDecoder::default();
    assert!(silk.conceal(0).is_none());
}

#[test]
fn stream_decoder_refuses_unusable_headers() {
    let good = OpusHead {
        version: 1,
        channels: 3,
        pre_skip: 0,
        input_sample_rate: 48_000,
        output_gain_q8: 0,
        mapping_family: 1,
        streams: 2,
        coupled_streams: 1,
        mapping: ChannelMapping::Table(vec![0, 2, 1]),
    };
    assert!(StreamDecoder::new(good.clone()).is_ok());
    let refused = |change: &dyn Fn(&mut OpusHead)| {
        let mut head = good.clone();
        change(&mut head);
        StreamDecoder::new(head).err().unwrap()
    };
    // Each of these used to panic or misroute later.
    let index = OpusError::MappingIndex {
        channel: 2,
        index: 3,
    };
    let table = |t: &[u8]| ChannelMapping::Table(t.to_vec());
    assert_eq!(refused(&|h| h.mapping = table(&[0, 2, 3])), index);
    let shape = OpusError::MappingShape;
    assert_eq!(refused(&|h| h.mapping = table(&[0, 1])), shape);
    assert_eq!(refused(&|h| h.mapping = table(&[0, 1, 2, 0])), shape);
    let matrix = |n| ChannelMapping::Demixing(vec![1; n]);
    assert_eq!(refused(&|h| h.mapping = matrix(9)), shape);
    let ambisonic = |h: &mut OpusHead, n| {
        h.mapping_family = 3;
        h.mapping = matrix(n);
    };
    assert_eq!(refused(&|h| ambisonic(h, 10)), shape);
    assert!(matches!(
        refused(&|h| h.streams = 0),
        OpusError::StreamCount { .. }
    ));
    assert_eq!(
        refused(&|h| h.mapping_family = 200),
        OpusError::MappingFamily(200)
    );
    // An unknown family parses as far as allowed and stops here.
    let mut raw = b"OpusHead\x01\x02\0\0\0\0\0\0\0\0\xf0".to_vec();
    raw.extend([1, 1, 0, 1]);
    let head = OpusHead::parse(&raw).unwrap();
    assert_eq!(
        StreamDecoder::new(head).err(),
        Some(OpusError::MappingFamily(240))
    );
}

#[test]
fn each_output_keeps_its_filter_history_when_channels_change() {
    // Different sides, so that a copied or cleared history would show.
    let mut random = Random::new(5);
    for (rate, khz) in [(Rate::Nb, 8), (Rate::Mb, 12), (Rate::Wb, 16)] {
        let mut d = Decoder::new(2).unwrap();
        let mut mix = Decoder::new(1).unwrap();
        let (mut got, mut mono) = ([vec![], vec![]], [vec![], vec![]]);
        let mut input = [vec![], vec![], vec![]];
        for coded in [2, 1, 2, 2, 1, 1, 2, 1] {
            let signals: Vec<Vec<f32>> = (0..coded)
                .map(|_| (0..10 * khz).map(|_| random.signed()).collect())
                .collect();
            let (left, right) = (&signals[0], &signals[coded - 1]);
            input[0].extend(left);
            input[1].extend(right);
            input[2].extend(left.iter().zip(right).map(|(l, r)| 0.5 * (l + r)));
            d.resample(rate, signals.clone(), &mut got);
            mix.resample(rate, signals, &mut mono);
        }
        for (input, got) in input.iter().zip([&got[0], &got[1], &mono[0]]) {
            let mut want = Vec::new();
            Resampler::new(rate).process(input, &mut want);
            assert_eq!(&want, got, "{rate:?}");
        }
    }
}

#[test]
fn celt_after_another_mode_starts_afresh_or_from_the_redundant_frame() {
    let mut random = Random::new(11);
    for round in 0..60 {
        let channels = 1 + round % 2;
        let before = [&SILK_WB[..], &HYBRID][round / 2 % 2];
        let mut d = Decoder::new(channels).unwrap();
        for _ in 0..3 {
            decode(&mut d, &pick(&mut random, before, channels, None));
        }
        let mut celt = CeltDecoder::new(channels).unwrap();
        if round % 3 > 0 {
            let last = pick(&mut random, before, channels, Some(false));
            let got = decode(&mut d, &last);
            let (_, len) = redundancy(&last).unwrap().unwrap();
            let config = FrameConfig::redundant(Toc(last[0]));
            let extra = celt_part(&mut celt, &last[last.len() - len..], &config, channels);
            // The fade ends on the redundant frame alone.
            for (got, extra) in got.iter().zip(&extra).take(channels) {
                let (a, b) = (got[got.len() - 1], extra[2 * FADE - 1]);
                assert!((a - b).abs() <= 1e-3 * (1.0 + b.abs()), "{a} {b}");
            }
            if round % 3 == 2 {
                // A loss discards the prepared state. The next mode is new.
                conceal(&mut d, 960);
                celt.reset();
            }
        }
        for _ in 0..3 {
            let next = pick(&mut random, &CELT, channels, None);
            let config = FrameConfig::from_toc(Toc(next[0])).unwrap();
            let want = celt_part(&mut celt, &next[1..], &config, channels);
            assert_eq!(decode(&mut d, &next), want, "round {round}");
        }
    }
}

#[test]
fn silk_after_celt_starts_afresh_behind_the_redundant_frame() {
    let mut random = Random::new(12);
    for round in 0..40 {
        let channels = 1 + round % 2;
        let mut d = Decoder::new(channels).unwrap();
        decode(&mut d, &pick(&mut random, &SILK_WB, channels, None));
        let mut celt = CeltDecoder::new(channels).unwrap();
        for _ in 0..3 {
            let data = pick(&mut random, &CELT, channels, None);
            let config = FrameConfig::from_toc(Toc(data[0])).unwrap();
            celt_part(&mut celt, &data[1..], &config, channels);
            decode(&mut d, &data);
        }
        let assisted = round % 4 < 2;
        let first = pick(&mut random, &SILK_WB, channels, assisted.then_some(true));
        let mut silk = Decoder::new(channels).unwrap();
        let alone = silk_part(&mut silk, &first);
        let got = decode(&mut d, &first);
        if assisted {
            let (_, len) = redundancy(&first).unwrap().unwrap();
            let config = FrameConfig::redundant(Toc(first[0]));
            let extra = celt_part(&mut celt, &first[first.len() - len..], &config, channels);
            assert_faded(&got, &extra, &alone, channels);
        } else {
            assert_eq!(got, alone);
        }
        let next = pick(&mut random, &SILK_WB, channels, None);
        assert_eq!(decode(&mut d, &next), silk_part(&mut silk, &next));
    }
}

/// Checks a frame that a redundant one at its beginning fades into.
fn assert_faded(got: &Frame, extra: &Frame, alone: &Frame, channels: usize) {
    let window = window();
    for ((got, extra), alone) in got.iter().zip(extra).zip(alone).take(channels) {
        assert_eq!(got[..FADE], extra[..FADE]);
        assert_eq!(got[2 * FADE..], alone[2 * FADE..]);
        for i in 0..FADE {
            let w = window[i] * window[i];
            let want = w * alone[FADE + i] + (1.0 - w) * extra[FADE + i];
            assert!((got[FADE + i] - want).abs() < 1e-5 * (1.0 + want.abs()));
        }
    }
}

#[test]
fn hybrid_after_celt_resets_both_layers_behind_the_redundant_frame() {
    let mut random = Random::new(17);
    for round in 0..40 {
        let channels = 1 + round % 2;
        let mut d = Decoder::new(channels).unwrap();
        decode(&mut d, &pick(&mut random, &HYBRID, channels, None));
        let mut celt = CeltDecoder::new(channels).unwrap();
        for _ in 0..3 {
            let data = pick(&mut random, &CELT, channels, None);
            let config = FrameConfig::from_toc(Toc(data[0])).unwrap();
            celt_part(&mut celt, &data[1..], &config, channels);
            decode(&mut d, &data);
        }
        let first = pick(&mut random, &HYBRID, channels, Some(true));
        let toc = Toc(first[0]);
        let (_, len) = redundancy(&first).unwrap().unwrap();
        let config = FrameConfig::redundant(toc);
        let extra = celt_part(&mut celt, &first[first.len() - len..], &config, channels);

        // Both layers from nothing, the CELT one in what the suffix leaves.
        let mut alone = silk_part(&mut Decoder::new(channels).unwrap(), &first);
        let mut dec = RangeDecoder::new(&first[1..]);
        let samples = toc.frame_samples() as usize;
        let coded = 1 + usize::from(toc.is_stereo());
        SilkDecoder::default()
            .decode(&mut dec, Rate::Wb, samples / 48, coded, Layer::Regular)
            .unwrap();
        find_redundancy(&mut dec, Mode::Hybrid, first.len() - 1).unwrap();
        let config = FrameConfig::from_toc(toc).unwrap();
        let mut out = vec![0.0; samples * channels];
        CeltDecoder::new(channels)
            .unwrap()
            .decode(&mut dec, &config, first.len() - 1 - len, &mut out)
            .unwrap();
        for (alone, high) in alone.iter_mut().zip(split(&out, channels)) {
            alone.iter_mut().zip(high).for_each(|(y, x)| *y += x);
        }
        assert_faded(&decode(&mut d, &first), &extra, &alone, channels);
    }
}

#[test]
fn silk_bandwidth_change_runs_through_two_redundant_frames() {
    // The first redundant frame starts CELT afresh, the second continues it.
    let mut random = Random::new(18);
    let narrow = [0, 1, 2, 3, 4, 5, 6, 7];
    for round in 0..40 {
        let channels = 1 + round % 2;
        let (from, to) = if round % 4 < 2 {
            (&narrow[..], &SILK_WB[..])
        } else {
            (&SILK_WB[..], &narrow[..])
        };
        let mut d = Decoder::new(channels).unwrap();
        decode(&mut d, &pick(&mut random, from, channels, None));
        let mut celt = CeltDecoder::new(channels).unwrap();
        let mut suffix = |data: &[u8]| {
            let (_, len) = redundancy(data).unwrap().unwrap();
            let config = FrameConfig::redundant(Toc(data[0]));
            celt_part(&mut celt, &data[data.len() - len..], &config, channels)
        };
        let last = pick(&mut random, from, channels, Some(false));
        suffix(&last);
        decode(&mut d, &last);
        let first = pick(&mut random, to, channels, Some(true));
        let extra = suffix(&first);
        let mut silk = Decoder::new(channels).unwrap();
        let alone = silk_part(&mut silk, &first);
        assert_faded(&decode(&mut d, &first), &extra, &alone, channels);
        let next = pick(&mut random, &[Toc(first[0]).config()], channels, None);
        assert_eq!(decode(&mut d, &next), silk_part(&mut silk, &next));
    }
}

#[test]
fn hybrid_and_wideband_silk_share_one_silk_history() {
    // No reset in either direction, and the high band rings out into SILK.
    let mut random = Random::new(13);
    for round in 0..40 {
        let channels = 1 + round % 2;
        let mut d = Decoder::new(channels).unwrap();
        let mut silk = d.clone();
        let mut celt = CeltDecoder::new(channels).unwrap();
        let mut last = None;
        for i in 0..8 {
            let configs = [&SILK_WB, &HYBRID][(round >> (i % 4)) & 1];
            let data = pick(&mut random, configs, channels, None);
            let (toc, mode) = (Toc(data[0]), Toc(data[0]).mode());
            let mut want = silk_part(&mut silk, &data);
            let high = if mode == Mode::Hybrid {
                if last == Some(Mode::Silk) {
                    celt = CeltDecoder::new(channels).unwrap();
                }
                let mut dec = RangeDecoder::new(&data[1..]);
                let coded = 1 + usize::from(toc.is_stereo());
                let samples = toc.frame_samples() as usize;
                SilkDecoder::default()
                    .decode(&mut dec, Rate::Wb, samples / 48, coded, Layer::Regular)
                    .unwrap();
                find_redundancy(&mut dec, mode, data.len() - 1).unwrap();
                let mut out = vec![0.0; samples * channels];
                let config = FrameConfig::from_toc(toc).unwrap();
                celt.decode(&mut dec, &config, data.len() - 1, &mut out)
                    .unwrap();
                split(&out, channels)
            } else if last == Some(Mode::Hybrid) {
                let mut out = vec![0.0; FADE * channels];
                celt.release(&mut out).unwrap();
                split(&out, channels)
            } else {
                [vec![], vec![]]
            };
            for (want, high) in want.iter_mut().zip(&high) {
                want.iter_mut().zip(high).for_each(|(y, x)| *y += x);
            }
            assert_eq!(decode(&mut d, &data), want, "round {round} frame {i}");
            last = Some(mode);
        }
    }
}

#[test]
fn a_reset_hides_any_earlier_loss() {
    let mut random = Random::new(14);
    for round in 0..60 {
        let channels = 1 + round % 2;
        let modes = [&SILK_WB[..], &HYBRID, &CELT];
        let to_celt = round / 2 % 2 == 0;
        let (from, to) = if to_celt {
            (modes[round / 4 % 2], modes[2])
        } else {
            (modes[2], modes[round / 4 % 2])
        };
        let mut lossy = Decoder::new(channels).unwrap();
        for _ in 0..3 {
            decode(&mut lossy, &pick(&mut random, from, channels, None));
            conceal(&mut lossy, FADE * (1 + random.below(48)));
        }
        let mut fresh = Decoder::new(channels).unwrap();
        for i in 0..3 {
            let data = pick(&mut random, to, channels, None);
            let want = decode(&mut fresh, &data);
            assert_eq!(decode(&mut lossy, &data), want, "round {round} frame {i}");
        }
    }
}

const FULL: [[bool; 2]; 3] = [[true; 2]; 3];
const MID: [[bool; 2]; 3] = [[true, false]; 3];

fn energy(frame: &Frame) -> f64 {
    let all = frame.iter().flatten();
    all.map(|&x| f64::from(x).powi(2)).sum()
}

#[test]
fn recovery_of_a_whole_frame_is_exact() {
    // The second packet repeats all symbols of the first in its LBRR frames.
    for case in 0..96u64 {
        let ms = [10, 20, 40, 60][case as usize % 4];
        let frames = usize::div_ceil(ms, 20);
        let channels = 1 + case as usize / 4 % 2;
        let coded = if channels == 2 && case / 8 % 2 == 0 {
            FULL
        } else {
            MID
        };
        let regular = if channels == 2 { FULL } else { MID };
        let layout = Layout {
            rate: [Rate::Nb, Rate::Mb, Rate::Wb][case as usize / 16 % 3],
            milliseconds: ms,
            channels,
            regular: &regular[..frames],
            redundant: &[],
            seeds: [3 * case, 0],
            mid_only: true,
        };
        let intro = silk_packet(&layout);
        let lost = silk_packet(&Layout {
            regular: &coded[..frames],
            seeds: [3 * case + 1, 0],
            ..layout
        });
        let next = silk_packet(&Layout {
            redundant: &coded[..frames],
            seeds: [3 * case + 2, 3 * case + 1],
            ..layout
        });
        for outputs in [1, 2] {
            let mut a = Decoder::new(outputs).unwrap();
            let mut b = a.clone();
            assert_eq!(decode(&mut a, &intro), decode(&mut b, &intro));
            let want = decode(&mut a, &lost);
            assert!(energy(&want) > 1e-6, "case {case}");
            assert_eq!(recover(&mut b, &next), want, "case {case}");
            assert_eq!(b.final_range(), None);
            assert_eq!(decode(&mut b, &next), decode(&mut a, &next));
            assert_eq!(b.final_range(), a.final_range());
        }
    }
}

#[test]
fn recovery_fills_uncovered_frames_by_concealment() {
    // LBRR covers a part of a 60 ms frame. Before that part the result must be
    // plain concealment, and the part itself a 20 ms recovery.
    for case in 0..48u64 {
        let channels = 1 + case as usize % 2;
        let on = [true, channels == 2];
        let off = [false; 2];
        let gap = 1 + case as usize / 2 % 2;
        let mut long = [on; 3];
        long[..gap].fill(off);
        let layout = Layout {
            rate: [Rate::Nb, Rate::Mb, Rate::Wb][case as usize / 4 % 3],
            milliseconds: 60,
            channels,
            regular: &[on; 3],
            redundant: &[],
            seeds: [2 * case, 0],
            mid_only: false,
        };
        let intro = silk_packet(&layout);
        let partial = silk_packet(&Layout {
            redundant: &long,
            seeds: [500 + case, 2 * case + 1],
            ..layout
        });
        let rest = 60 - 20 * gap;
        let short = silk_packet(&Layout {
            milliseconds: rest,
            regular: &[on; 3][gap..],
            redundant: &[on; 3][gap..],
            seeds: [600 + case, 2 * case + 1],
            ..layout
        });
        let mut a = Decoder::new(2).unwrap();
        decode(&mut a, &intro);
        let mut b = a.clone();
        let got = recover(&mut a, &partial);
        let mut want = [vec![], vec![]];
        for _ in 0..gap {
            let part = conceal(&mut b, 960);
            want.iter_mut().zip(part).for_each(|(w, p)| w.extend(p));
        }
        let part = recover(&mut b, &short);
        want.iter_mut().zip(part).for_each(|(w, p)| w.extend(p));
        assert_eq!(got, want, "case {case}");
    }
}

#[test]
fn recovery_of_one_channel_conceals_the_other() {
    // Either the mid frame alone survives, with a side that existed, or the
    // side frame alone.
    let mut differs = 0;
    for case in 0..40u64 {
        let layout = Layout {
            rate: Rate::Wb,
            milliseconds: 40,
            channels: 2,
            regular: &FULL[..2],
            redundant: &[],
            seeds: [case, 0],
            mid_only: false,
        };
        let intro = silk_packet(&layout);
        let mid = Layout {
            redundant: &MID[..2],
            seeds: [100 + case, 200 + case],
            ..layout
        };
        let mut d = Decoder::new(2).unwrap();
        decode(&mut d, &intro);
        // The gap is filled one SILK frame at a time.
        let mut copy = d.clone();
        let mut plain = conceal(&mut copy, 960);
        let more = conceal(&mut copy, 960);
        plain.iter_mut().zip(more).for_each(|(p, m)| p.extend(m));
        let kept = recover(&mut d.clone(), &silk_packet(&mid));
        let absent = recover(
            &mut d.clone(),
            &silk_packet(&Layout {
                mid_only: true,
                ..mid
            }),
        );
        let side = recover(
            &mut d.clone(),
            &silk_packet(&Layout {
                redundant: &[[false, true]; 2],
                ..mid
            }),
        );
        // The mid signal is the mean of the outputs unless they clip.
        let mean = |f: &Frame| -> Vec<f32> {
            let pairs = f[0].iter().zip(&f[1]);
            pairs.map(|(l, r)| 0.5 * (l + r)).collect()
        };
        let quiet = |f: &Frame| f.iter().flatten().all(|x| x.abs() < 0.9);
        if quiet(&kept) && quiet(&absent) {
            for (a, b) in mean(&kept).iter().zip(mean(&absent)) {
                assert!((a - b).abs() < 1e-4, "case {case}");
            }
        }
        if quiet(&plain) && quiet(&side) {
            for (a, b) in mean(&plain).iter().zip(mean(&side)) {
                assert!((a - b).abs() < 1e-4, "case {case}");
            }
        }
        differs += usize::from(kept != absent && side != plain);
    }
    assert!(differs > 30, "{differs}");
}

#[test]
fn recovery_without_a_usable_copy_is_concealment() {
    let mut random = Random::new(15);
    let layout = |rate, seed| Layout {
        rate,
        milliseconds: 20,
        channels: 1,
        regular: &MID[..1],
        redundant: &[],
        seeds: [seed, 0],
        mid_only: false,
    };
    for seed in 0..12 {
        // Even when the next packet has another audio bandwidth.
        for (from, to) in [(Rate::Nb, Rate::Wb), (Rate::Wb, Rate::Wb)] {
            let mut a = Decoder::new(2).unwrap();
            decode(&mut a, &silk_packet(&layout(from, seed)));
            let mut b = a.clone();
            let next = silk_packet(&layout(to, 50 + seed));
            let got = recover(&mut a, &next);
            assert!(energy(&got) > 0.0);
            assert_eq!(got, conceal(&mut b, 960));
            assert_eq!(decode(&mut a, &next), decode(&mut b, &next));
        }
        // After CELT there is no SILK history to continue.
        let mut a = Decoder::new(2).unwrap();
        decode(&mut a, &pick(&mut random, &CELT, 2, None));
        let mut b = a.clone();
        let next = silk_packet(&Layout {
            redundant: &MID[..1],
            ..layout(Rate::Wb, seed)
        });
        assert_eq!(recover(&mut a, &next), conceal(&mut b, 960));
        assert_eq!(decode(&mut a, &next), decode(&mut b, &next));
    }
}

#[test]
fn concealment_starts_smoothly_and_fades() {
    // Steps between samples across a loss stay within those of the signal,
    // and each further 20 ms is no louder than the loudest before.
    let mut random = Random::new(16);
    for round in 0..60 {
        let channels = 1 + round % 2;
        let configs = [&SILK_WB[..], &HYBRID, &CELT][round / 2 % 3];
        let mut d = Decoder::new(channels).unwrap();
        let mut good = [vec![], vec![]];
        for _ in 0..4 {
            let part = decode(&mut d, &pick(&mut random, configs, channels, None));
            good.iter_mut().zip(part).for_each(|(g, p)| g.extend(p));
        }
        let gap: Vec<Frame> = (0..25).map(|_| conceal(&mut d, 960)).collect();
        for c in 0..channels {
            let step = |x: &[f32]| x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            let edge = [*good[c].last().unwrap(), gap[0][c][0]];
            assert!(step(&edge) <= 1.5 * step(&good[c]), "round {round}");
            let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let loudest = peak(&good[c]);
            assert!(peak(&gap[0][c]) <= 2.0 * loudest, "round {round}");
            assert!(peak(&gap[24][c]) <= 1e-3 * loudest, "round {round}");
        }
    }
}

#[test]
fn a_copy_without_concealment_holds_only_what_was_sent() {
    let mut random = Random::new(77);
    let first = pick(&mut random, &[11], 1, None);
    // Which of three SILK frames of 20 ms have a copy.
    for copied in 1..8 {
        let copies = [0, 1, 2].map(|i| [copied >> i & 1 == 1, false]);
        let next = silk_packet(&Layout {
            rate: Rate::Wb,
            milliseconds: 60,
            channels: 1,
            regular: &[[true, false]; 3],
            redundant: &copies,
            seeds: [5, 6],
            mid_only: false,
        });
        let next = Packet::parse(&next).unwrap();
        let mut d = Decoder::new(1).unwrap();
        decode(&mut d, &first);
        let mut out = [Vec::new()];
        // The same for all streams, with a longer loss.
        let mut all = plain(1);
        all.streams[0] = d.clone();
        let mut long = Vec::new();
        assert_eq!(all.recover_copies_into(&[next], 3360, &mut long), Ok(2880));
        assert_eq!(d.recover_copy(&next, false, &mut out), Ok(true));
        assert_eq!(out[0].len(), 2880);
        assert!(long[..480].iter().all(|x| *x == 0.0));
        assert!(long[480..] == out[0]);
        for (i, part) in out[0].chunks(960).enumerate() {
            // The resampler ends the sound before it.
            let sound = part[240..].iter().any(|x| x.abs() > 1e-6);
            assert_eq!(sound, copies[i][0], "{copied} {i}");
        }
    }
}

/// A decoder for one stream without gain or trimming.
fn plain(channels: u8) -> StreamDecoder {
    let mut data = b"OpusHead\x01".to_vec();
    data.extend([channels, 0, 0, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    StreamDecoder::untrimmed(OpusHead::parse(&data).unwrap()).unwrap()
}

#[test]
fn a_side_channel_without_a_copy_is_silent_without_concealment() {
    // The same as if the copy said that there is no side channel.
    let layout = |mid_only| Layout {
        rate: Rate::Wb,
        milliseconds: 20,
        channels: 2,
        regular: &[[true, true]],
        redundant: &[[true, false]],
        seeds: [5, 6],
        mid_only,
    };
    let mut d = Decoder::new(2).unwrap();
    decode(&mut d, &silk_packet(&layout(true)));
    let [absent, lost] = [true, false].map(|mid_only| silk_packet(&layout(mid_only)));
    let run = |data: &[u8], conceal| {
        let mut out = vec![Vec::new(); 2];
        let packet = Packet::parse(data).unwrap();
        let copied = d.clone().recover_copy(&packet, conceal, &mut out);
        assert_eq!(copied, Ok(true));
        out
    };
    assert!(run(&lost, false) == run(&absent, false));
    assert!(run(&lost, true) != run(&absent, true));
}

#[test]
fn a_copy_without_concealment_has_no_high_band() {
    let mut random = Random::new(78);
    for channels in [1, 2] {
        let hybrid = pick(&mut random, &[15], channels, Some(false));
        let coded = 1 + usize::from(Toc(hybrid[0]).is_stereo());
        let full = [[true, coded == 2]];
        let next = silk_packet(&Layout {
            rate: Rate::Wb,
            milliseconds: 20,
            channels: coded,
            regular: &full,
            redundant: &full,
            seeds: [5, 6],
            mid_only: true,
        });
        let next = Packet::parse(&next).unwrap();
        let mut d = Decoder::new(channels).unwrap();
        decode(&mut d, &hybrid);
        // The same copy after a frame that never had a high band.
        let mut low = d.clone();
        low.mode = Some(Mode::Silk);
        let run = |d: &mut Decoder, conceal| {
            let mut out = vec![Vec::new(); channels];
            assert_eq!(d.recover_copy(&next, conceal, &mut out), Ok(true));
            out
        };
        let want = run(&mut low, true);
        assert!(run(&mut d.clone(), true) != want);
        assert!(run(&mut d, false) == want);
    }
}

#[test]
fn a_stream_without_a_copy_keeps_its_state() {
    let mut random = Random::new(79);
    let mut d = Decoder::new(2).unwrap();
    for config in [11, 15, 31] {
        let data = pick(&mut random, &[config], 2, None);
        decode(&mut d, &data);
        let next = pick(&mut random, &[31], 2, None);
        let mut other = d.clone();
        let mut out = vec![Vec::new(); 2];
        let next = Packet::parse(&next).unwrap();
        assert_eq!(other.recover_copy(&next, false, &mut out), Ok(false));
        assert!(out.iter().all(Vec::is_empty));
        assert_eq!(other.final_range(), d.final_range());
        assert!(decode(&mut other, &data) == decode(&mut d, &data));
    }
}
