//! From denormalized MDCT coefficients to output samples (section 4.3.7):
//! inverse MDCT, weighted overlap-add, post-filter, then de-emphasis.
//!
//! Output has the scale of the coefficients. It is not clipped or converted.
//! Short block `b` of `m`, in order of time, has the coefficients
//! `b, b + m, b + 2 * m, ...`.

use super::super::OpusError;
use super::filter::{crossfade, Comb, Deemphasis};
use super::mdct::{InverseMdct, OVERLAP};
use super::{window, FrameSize, PostFilter};

const LONGEST: usize = 960;
/// Larger coefficients are refused. The stages together amplify by less than
/// 2^16, so sums cannot overflow and state always stays finite.
const LIMIT: f32 = (1u128 << 100) as f32;

#[derive(Debug, Clone)]
struct Channel {
    /// Tail of the last block, waiting for the next frame.
    overlap: [f32; OVERLAP],
    /// Past post-filter output, then room for the current frame.
    filtered: Vec<f32>,
    deemphasis: Deemphasis,
}

impl Channel {
    fn new() -> Self {
        Self {
            overlap: [0.0; OVERLAP],
            filtered: vec![0.0; Comb::HISTORY + LONGEST],
            deemphasis: Deemphasis::default(),
        }
    }
}

/// Synthesis state for one CELT stream with a fixed number of output channels.
#[derive(Debug, Clone)]
pub struct Synthesis {
    /// Indexed by `FrameSize::lm`.
    transforms: [InverseMdct; 4],
    window: [f32; OVERLAP],
    channels: Vec<Channel>,
    /// The filter at the start of the next frame, and the one that replaces it
    /// over the first 120 samples. They differ only after a 2.5 ms frame.
    post_filter: [Option<Comb>; 2],
    block: Vec<f32>,
}

impl Synthesis {
    /// Fails unless there are one or two channels.
    pub fn new(channels: usize) -> Result<Self, OpusError> {
        if !(1..=2).contains(&channels) {
            return Err(OpusError::CoderParameter);
        }
        Ok(Self {
            transforms: [
                InverseMdct::new(120)?,
                InverseMdct::new(240)?,
                InverseMdct::new(480)?,
                InverseMdct::new(960)?,
            ],
            window: window(),
            channels: (0..channels).map(|_| Channel::new()).collect(),
            post_filter: [None; 2],
            block: vec![0.0; LONGEST + OVERLAP],
        })
    }

    /// Clears all history. The caller decides when, by section 4.5.2:
    ///
    /// - Without redundancy, reset before the first Hybrid or CELT-only frame
    ///   after any change of operating mode.
    /// - SILK-only or Hybrid to CELT-only with redundancy: reset before the
    ///   redundant CELT frame, and not again before the CELT-only frame after.
    /// - CELT-only to SILK-only or Hybrid with redundancy: do not reset for the
    ///   redundant CELT frame. It continues from the CELT-only history.
    ///
    /// Changes of frame size, bandwidth or coded channels within a mode are
    /// not mode changes and keep the history.
    pub fn reset(&mut self) {
        self.post_filter = [None; 2];
        for channel in &mut self.channels {
            channel.overlap.fill(0.0);
            channel.filtered.fill(0.0);
            channel.deemphasis.reset();
        }
    }

    /// Continues the signal over a gap. This is not normative: the last pitch
    /// period repeats and halves in level every 20 ms. It is up to 6 dB weaker
    /// where the signal hardly resembles its last period. The overlaps on both
    /// sides are formed as if the continuation had been coded.
    pub fn conceal(&mut self, output: &mut [f32]) -> Result<(), OpusError> {
        let count = self.channels.len();
        let n = output.len() / count;
        if n == 0 || n > LONGEST || n * count != output.len() || !n.is_multiple_of(OVERLAP) {
            return Err(OpusError::CoderParameter);
        }
        let w = &self.window;
        let step = (-1.0f32 / LONGEST as f32).exp2();
        for (c, channel) in self.channels.iter_mut().enumerate() {
            let start = Comb::HISTORY;
            let past = std::array::from_fn(|i| channel.filtered[i]);
            let (period, likeness) = best_period(&past);
            let level = likeness.clamp(0.5, 1.0);
            let decay = step.powi(period as i32);
            let next = &mut self.block[..n + OVERLAP];
            for i in 0..next.len() {
                next[i] = decay
                    * match i.checked_sub(period) {
                        Some(past) => next[past],
                        None => level * channel.filtered[start - period + i],
                    };
            }
            let last = OVERLAP - 1;
            let tail: [f32; OVERLAP] = std::array::from_fn(|i| {
                w[last - i] * (w[last - i] * next[n + i] + w[i] * next[n + last - i])
            });
            let head: [f32; OVERLAP] = std::array::from_fn(|i| {
                channel.overlap[i] + w[i] * (w[i] * next[i] - w[last - i] * next[last - i])
            });
            next[..OVERLAP].copy_from_slice(&head);
            channel.overlap = tail;
            channel.filtered[start..start + n].copy_from_slice(&next[..n]);
            channel.filtered.copy_within(n..start + n, 0);
            channel.deemphasis.process(&mut next[..n]);
            for (out, &s) in output.iter_mut().skip(c).step_by(count).zip(&*next) {
                *out = s;
            }
        }
        self.post_filter = [None; 2];
        Ok(())
    }

    /// Synthesizes one frame into interleaved `output`.
    ///
    /// Each spectrum has `size.samples()` coefficients, zero where nothing is
    /// coded. A single spectrum feeds every channel. A silent frame is all
    /// zeros. The post-filter that the frame signals takes over from sample
    /// 120 on, which for the shortest size is the start of the next frame.
    /// On error neither the state nor `output` is modified.
    pub fn process(
        &mut self,
        size: FrameSize,
        transient: bool,
        spectra: &[&[f32]],
        post_filter: Option<PostFilter>,
        output: &mut [f32],
    ) -> Result<(), OpusError> {
        let n = size.samples();
        let count = self.channels.len();
        let valid = |s: &&[f32]| s.len() == n && s.iter().all(|x| x.abs() <= LIMIT);
        if !(spectra.len() == 1 || spectra.len() == count)
            || !spectra.iter().all(valid)
            || output.len() != n * count
        {
            return Err(OpusError::CoderParameter);
        }
        let target = post_filter
            .map(|f| Comb::new(f).ok_or(OpusError::CoderParameter))
            .transpose()?;
        let [first, second] = self.post_filter;

        let (transform, blocks) = if transient {
            (&mut self.transforms[0], n / 120)
        } else {
            (&mut self.transforms[size.lm() as usize], 1)
        };
        for (c, channel) in self.channels.iter_mut().enumerate() {
            let spectrum = spectra[c.min(spectra.len() - 1)];
            let block = &mut self.block[..n + OVERLAP];
            block.fill(0.0);
            block[..OVERLAP].copy_from_slice(&channel.overlap);
            let len = n / blocks;
            for b in 0..blocks {
                let span = b * len..(b + 1) * len + OVERLAP;
                transform.add_block(spectrum, b, blocks, &mut block[span]);
            }
            channel.overlap.copy_from_slice(&block[n..]);

            let start = Comb::HISTORY;
            let filtered = &mut channel.filtered[..start + n];
            filtered[start..].copy_from_slice(&block[..n]);
            let middle = start + OVERLAP;
            crossfade(&mut filtered[..middle], start, first, second, &self.window);
            if n > OVERLAP {
                let end = middle + OVERLAP;
                crossfade(&mut filtered[..end], middle, second, target, &self.window);
                if let Some(comb) = target {
                    comb.run(filtered, end);
                }
            }
            // De-emphasis must not feed back into the post-filter history.
            let samples = &mut block[..n];
            samples.copy_from_slice(&filtered[start..]);
            filtered.copy_within(n.., 0);
            channel.deemphasis.process(samples);
            for (out, &s) in output.iter_mut().skip(c).step_by(count).zip(&*samples) {
                *out = s;
            }
        }
        self.post_filter = [if n > OVERLAP { target } else { second }, target];
        Ok(())
    }
}

/// The lag from 2.5 ms to 10.7 ms at which a signal resembles itself most, and
/// the normalized correlation there. Searches means of four samples first.
fn best_period(signal: &[f32; Comb::HISTORY]) -> (usize, f32) {
    const STEP: usize = 4;
    let coarse: [f32; Comb::HISTORY / STEP] =
        std::array::from_fn(|i| signal[STEP * i..][..STEP].iter().sum());
    let (near, _) = best_lag(&coarse, OVERLAP / STEP, coarse.len() / 2);
    let half = signal.len() / 2;
    let first = (STEP * near).saturating_sub(STEP).max(OVERLAP);
    best_lag(signal, first, (STEP * near + STEP).min(half))
}

/// The best lag from `first` to `last` for the second half of a signal.
fn best_lag(signal: &[f32], first: usize, last: usize) -> (usize, f32) {
    let half = signal.len() / 2;
    let recent = &signal[half..];
    let energy: f32 = recent.iter().map(|x| x * x).sum::<f32>() + 1e-20;
    let score = |lag: usize| {
        let past = &signal[half - lag..signal.len() - lag];
        let (mut cross, mut power) = (0.0f32, 1e-20f32);
        for (a, b) in recent.iter().zip(past) {
            cross += a * b;
            power += b * b;
        }
        cross / (power * energy).sqrt()
    };
    (first..=last)
        .map(|lag| (lag, score(lag)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((last, 0.0))
}

#[cfg(test)]
mod tests {
    use super::super::test_oracle::{forward, synthesize, Comb as Model, Frame, Random, TAPS};
    use super::*;

    const SIZES: [FrameSize; 4] = [
        FrameSize::Ms2_5,
        FrameSize::Ms5,
        FrameSize::Ms10,
        FrameSize::Ms20,
    ];

    fn post_filter(period: u16, gain: f32, tapset: u8) -> (PostFilter, Model) {
        let taps = TAPS[usize::from(tapset)];
        (
            PostFilter {
                period,
                gain,
                tapset,
            },
            (usize::from(period), f64::from(gain), taps),
        )
    }

    /// Runs one mono stream through the decoder and the model.
    #[derive(Default)]
    struct Stream {
        frames: Vec<Frame>,
        inputs: Vec<(FrameSize, bool, Option<PostFilter>)>,
    }

    impl Stream {
        fn push(
            &mut self,
            size: FrameSize,
            transient: bool,
            spectrum: Vec<f32>,
            target: Option<(PostFilter, Model)>,
        ) {
            let blocks = if transient { size.samples() / 120 } else { 1 };
            self.frames.push(Frame {
                block: size.samples() / blocks,
                blocks,
                spectrum,
                target: target.map(|f| f.1),
            });
            self.inputs.push((size, transient, target.map(|f| f.0)));
        }

        fn decode(&self) -> Vec<f32> {
            let mut synthesis = Synthesis::new(1).unwrap();
            let mut all = Vec::new();
            for (f, &(size, transient, target)) in self.frames.iter().zip(&self.inputs) {
                let mut out = vec![0.0; size.samples()];
                synthesis
                    .process(size, transient, &[&f.spectrum], target, &mut out)
                    .unwrap();
                all.extend(out);
            }
            all
        }

        fn check(&self, tolerance: f64) {
            let got = self.decode();
            let want = synthesize(&self.frames);
            assert_eq!(got.len(), want.len());
            for (i, (&a, b)) in got.iter().zip(want).enumerate() {
                assert!((f64::from(a) - b).abs() < tolerance, "{i}: {a} {b}");
            }
        }
    }

    fn noise(random: &mut Random, n: usize) -> Vec<f32> {
        (0..n).map(|_| random.signed()).collect()
    }

    #[test]
    fn random_sizes_transients_and_filters_match_the_model() {
        let mut random = Random::new(3);
        let mut stream = Stream::default();
        for _ in 0..80 {
            let size = SIZES[random.below(4)];
            let n = size.samples();
            let target = (random.below(4) > 0).then(|| {
                post_filter(
                    15 + random.below(1008) as u16,
                    3.0 * (1 + random.below(8)) as f32 / 32.0,
                    random.below(3) as u8,
                )
            });
            let spectrum = noise(&mut random, n);
            stream.push(size, random.below(2) == 0, spectrum, target);
        }
        stream.check(1e-3);
    }

    #[test]
    fn all_size_and_block_changes_reconstruct_the_signal() {
        // The forward transform and de-emphasis inverse are test-only. Every
        // ordered pair of the eight frame shapes occurs. The first 120 samples
        // lack a preceding block and are skipped.
        let shapes: Vec<_> = SIZES
            .iter()
            .flat_map(|&s| [(s, false), (s, true)])
            .collect();
        let order: Vec<_> = shapes
            .iter()
            .flat_map(|&a| shapes.iter().flat_map(move |&b| [a, b]))
            .collect();
        let total: usize = order.iter().map(|f| f.0.samples()).sum();
        let mut random = Random::new(4);
        let mut input: Vec<f64> = (0..total + 120)
            .map(|_| f64::from(random.signed()))
            .collect();
        // Impulses on and beside frame edges, where overlap errors would show.
        for i in [120, 239, 240, 241, 359, 360] {
            input[i] += 50.0;
        }
        let flat: Vec<f64> = (0..total + 120)
            .map(|i| {
                input[i]
                    - if i > 0 {
                        0.850_006_103_5 * input[i - 1]
                    } else {
                        0.0
                    }
            })
            .collect();
        let mut stream = Stream::default();
        let mut start = 0;
        for (size, transient) in order {
            let n = size.samples();
            let blocks = if transient { n / 120 } else { 1 };
            let mut spectrum = vec![0.0; n];
            for b in 0..blocks {
                let part = forward(&flat, start + b * 120, n / blocks);
                for (k, x) in part.into_iter().enumerate() {
                    spectrum[k * blocks + b] = x as f32;
                }
            }
            stream.push(size, transient, spectrum, None);
            start += n;
        }
        // The missing first overlap leaves a de-emphasis tail that decays by
        // 0.85 per sample, so compare once it is far below the tolerance.
        for (i, (&a, b)) in stream.decode().iter().zip(&input).enumerate().skip(320) {
            assert!((f64::from(a) - b).abs() < 1e-4, "{i}: {a} {b}");
        }
    }

    #[test]
    fn isolated_impulses_reconstruct_at_unit_height() {
        for size in SIZES {
            for transient in [false, true] {
                let n = size.samples();
                let blocks = if transient { n / 120 } else { 1 };
                for at in [n, n + 1, n + 59, n + 60, n + 119, 2 * n - 1] {
                    let mut input = vec![0.0; 3 * n + 120];
                    input[at] = 1.0;
                    let mut synthesis = Synthesis::new(1).unwrap();
                    let mut got = Vec::new();
                    for frame in 0..3 {
                        let mut spectrum = vec![0.0; n];
                        for b in 0..blocks {
                            let part = forward(&input, frame * n + b * 120, n / blocks);
                            for (k, x) in part.into_iter().enumerate() {
                                spectrum[k * blocks + b] = x as f32;
                            }
                        }
                        let mut out = vec![0.0; n];
                        synthesis
                            .process(size, transient, &[&spectrum], None, &mut out)
                            .unwrap();
                        got.extend(out);
                    }
                    for (i, &x) in got.iter().enumerate() {
                        let want = if i < at {
                            0.0
                        } else {
                            0.850_006_103_5f64.powi((i - at) as i32)
                        };
                        assert!((f64::from(x) - want).abs() < 2e-6, "{n} {at} {i}: {x}");
                    }
                }
            }
        }
    }

    #[test]
    fn short_blocks_are_ordered_in_time() {
        for size in SIZES {
            let blocks = size.samples() / 120;
            for b in 0..blocks {
                let mut spectrum = vec![0.0; size.samples()];
                for k in 0..120 {
                    spectrum[k * blocks + b] = 1.0;
                }
                let mut out = vec![0.0; size.samples()];
                let mut s = Synthesis::new(1).unwrap();
                s.process(size, true, &[&spectrum], None, &mut out).unwrap();
                assert!(out[..b * 120].iter().all(|&x| x == 0.0));
                assert!(out[b * 120..(b + 1) * 120].iter().any(|&x| x.abs() > 0.1));
            }
        }
    }

    #[test]
    fn overlap_is_released_by_silence_and_cleared_by_reset() {
        let mut random = Random::new(5);
        let spectrum = noise(&mut random, 960);
        let mut s = Synthesis::new(1).unwrap();
        let mut long = vec![0.0; 960];
        let mut tail = [0.0; 120];
        let zeros = [0.0; 120];
        s.process(FrameSize::Ms20, false, &[&spectrum], None, &mut long)
            .unwrap();
        s.process(FrameSize::Ms2_5, false, &[&zeros], None, &mut tail)
            .unwrap();
        assert!(tail.iter().any(|&x| x.abs() > 0.1));

        let (filter, _) = post_filter(15, 0.75, 0);
        s.process(
            FrameSize::Ms20,
            false,
            &[&spectrum],
            Some(filter),
            &mut long,
        )
        .unwrap();
        s.reset();
        s.process(FrameSize::Ms2_5, false, &[&zeros], None, &mut tail)
            .unwrap();
        assert_eq!(tail, zeros);
        let mut fresh = vec![0.0; 960];
        s.reset();
        s.process(FrameSize::Ms20, false, &[&spectrum], None, &mut long)
            .unwrap();
        Synthesis::new(1)
            .unwrap()
            .process(FrameSize::Ms20, false, &[&spectrum], None, &mut fresh)
            .unwrap();
        assert_eq!(long, fresh);
    }

    #[test]
    fn longest_period_reads_the_whole_history() {
        // With period 1022 the outer tap reaches back 1024 samples. Until the
        // filter output repeats, filtering and de-emphasis are one linear
        // system, so the added signal is a tapped delay of the dry output.
        const T: usize = 1022;
        let (filter, _) = post_filter(T as u16, 0.75, 0);
        for size in SIZES {
            let n = size.samples();
            let mut dry = Vec::new();
            let mut wet = Vec::new();
            for (out, on) in [(&mut dry, None), (&mut wet, Some(filter))] {
                let mut s = Synthesis::new(1).unwrap();
                // Let the switch-on finish in silence, then send one frame.
                let mut frame = vec![0.0; n];
                let zeros = vec![0.0; n];
                for _ in 0..2 {
                    s.process(size, false, &[&zeros], on, &mut frame).unwrap();
                }
                let mut spectrum = zeros.clone();
                spectrum[..60].fill(1.0);
                for i in 0..(T - 2 + n).div_ceil(n) + 1 {
                    let input = if i == 0 { &spectrum } else { &zeros };
                    s.process(size, false, &[input], on, &mut frame).unwrap();
                    out.extend_from_slice(&frame);
                }
            }
            assert_eq!(dry[..T - 2], wet[..T - 2]);
            // At 960 samples the dry frame still masks so small a difference.
            assert!(n == 960 || dry[T - 2] != wet[T - 2]);
            for i in T - 2..dry.len().min(2 * (T - 2)) {
                let y = |d: usize| if i >= d { f64::from(dry[i - d]) } else { 0.0 };
                let [g0, g1, g2] = TAPS[0];
                let want = g0 * y(T) + g1 * (y(T - 1) + y(T + 1)) + g2 * (y(T - 2) + y(T + 2));
                let got = f64::from(wet[i]) - f64::from(dry[i]);
                assert!((got - 0.75 * want).abs() < 2e-5, "{n} {i}: {got} {want}");
            }
        }
    }

    #[test]
    fn short_frames_delay_the_post_filter() {
        // A 2.5 ms frame leaves its filter to the next frame, which first
        // changes to that filter and then to its own.
        let mut random = Random::new(10);
        let x = post_filter(40, 0.75, 1);
        let y = post_filter(77, 0.5, 2);
        let first = noise(&mut random, 120);
        let mut plain = Stream::default();
        plain.push(FrameSize::Ms2_5, false, first.clone(), None);
        let mut stream = Stream::default();
        stream.push(FrameSize::Ms2_5, false, first, Some(x));
        assert_eq!(stream.decode(), plain.decode());
        let second = noise(&mut random, 240);
        stream.push(FrameSize::Ms5, true, second, Some(y));
        stream.push(FrameSize::Ms20, false, vec![0.0; 960], None);
        stream.check(1e-4);
    }

    #[test]
    fn concealment_continues_a_tone() {
        // Lose one frame of a steady tone. The lost samples and the overlap
        // with the frame after must follow the original.
        let n = 960;
        let tone = |i: usize| (std::f64::consts::TAU * i as f64 / 171.0).sin();
        let flat: Vec<f64> = (0..6 * n)
            .map(|i| {
                tone(i)
                    - if i > 0 {
                        0.850_006_103_5 * tone(i - 1)
                    } else {
                        0.0
                    }
            })
            .collect();
        let mut s = Synthesis::new(1).unwrap();
        for frame in 0..5 {
            let mut out = vec![0.0; n];
            if frame == 3 {
                s.conceal(&mut out).unwrap();
            } else {
                let spectrum: Vec<f32> = forward(&flat, frame * n, n)
                    .into_iter()
                    .map(|x| x as f32)
                    .collect();
                s.process(FrameSize::Ms20, false, &[&spectrum], None, &mut out)
                    .unwrap();
            }
            if frame == 3 || frame == 4 {
                // The level may fall by a half over the lost frame.
                let from = if frame == 3 { 0 } else { 180 };
                let to = if frame == 3 { 240 } else { n };
                for (i, x) in out.iter().enumerate().take(to).skip(from) {
                    let want = tone(frame * n + i);
                    let slack = if frame == 3 { 0.35 } else { 0.01 };
                    assert!(
                        (f64::from(*x) - want).abs() < slack,
                        "{frame} {i}: {x} {want}"
                    );
                }
            }
        }
        assert!(s.conceal(&mut [0.0; 100]).is_err());
        assert!(s.conceal(&mut []).is_err());
    }

    #[test]
    fn longest_period_survives_every_size_change() {
        let mut random = Random::new(8);
        let mut stream = Stream::default();
        for (i, a) in SIZES.iter().enumerate() {
            for b in &SIZES[i..] {
                for size in [a, b, a] {
                    let spectrum = noise(&mut random, size.samples());
                    stream.push(*size, false, spectrum, Some(post_filter(1022, 0.75, 0)));
                }
            }
        }
        stream.check(1e-4);
    }

    #[test]
    fn channels_keep_separate_history() {
        let mut random = Random::new(6);
        let mut stereo = Synthesis::new(2).unwrap();
        let mut mono = [Synthesis::new(1).unwrap(), Synthesis::new(1).unwrap()];
        for i in 0..24 {
            let size = SIZES[random.below(4)];
            let n = size.samples();
            let transient = random.below(2) == 0;
            let spectra = [noise(&mut random, n), noise(&mut random, n)];
            let (filter, _) = post_filter(15 + 40 * i, 0.5, (i % 3) as u8);
            // Every third frame has one coded channel that feeds both.
            let coded = if i % 3 == 2 { 1 } else { 2 };
            let refs: Vec<&[f32]> = spectra[..coded].iter().map(Vec::as_slice).collect();
            let mut both = vec![0.0; 2 * n];
            stereo
                .process(size, transient, &refs, Some(filter), &mut both)
                .unwrap();
            for (c, mono) in mono.iter_mut().enumerate() {
                let mut out = vec![0.0; n];
                mono.process(size, transient, &[refs[c % coded]], Some(filter), &mut out)
                    .unwrap();
                assert!(both.iter().skip(c).step_by(2).eq(&out));
            }
        }
    }

    #[test]
    fn invalid_input_changes_nothing() {
        let mut random = Random::new(7);
        let good = noise(&mut random, 240);
        let (filter, _) = post_filter(100, 0.5, 1);
        let mut s = Synthesis::new(1).unwrap();
        let mut reference = Synthesis::new(1).unwrap();
        let mut out = vec![0.0; 240];
        let mut want = vec![0.0; 240];
        for s in [&mut s, &mut reference] {
            s.process(FrameSize::Ms5, false, &[&good], Some(filter), &mut out)
                .unwrap();
        }
        let before = out.clone();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
            let mut spectrum = good.clone();
            spectrum[239] = bad;
            assert!(s
                .process(FrameSize::Ms5, false, &[&spectrum], None, &mut out)
                .is_err());
        }
        let bad_filter = PostFilter {
            period: 14,
            ..filter
        };
        assert!(s
            .process(FrameSize::Ms5, false, &[&good], Some(bad_filter), &mut out)
            .is_err());
        for spectra in [&[][..], &[&good[1..]], &[&good, &good]] {
            assert!(s
                .process(FrameSize::Ms5, false, spectra, None, &mut out)
                .is_err());
        }
        assert!(s
            .process(FrameSize::Ms5, false, &[&good], None, &mut out[1..])
            .is_err());
        assert_eq!(out, before);
        s.process(FrameSize::Ms5, false, &[&good], None, &mut out)
            .unwrap();
        reference
            .process(FrameSize::Ms5, false, &[&good], None, &mut want)
            .unwrap();
        assert_eq!(out, want);
        assert!(Synthesis::new(0).is_err() && Synthesis::new(3).is_err());
    }

    #[test]
    fn largest_accepted_input_stays_finite() {
        let mut s = Synthesis::new(1).unwrap();
        let (filter, _) = post_filter(15, 0.75, 0);
        for transient in [false, true] {
            for _ in 0..8 {
                let mut out = vec![0.0; 960];
                s.process(
                    FrameSize::Ms20,
                    transient,
                    &[&[LIMIT; 960]],
                    Some(filter),
                    &mut out,
                )
                .unwrap();
                assert!(out.iter().all(|x| x.is_finite()));
            }
        }
    }
}
