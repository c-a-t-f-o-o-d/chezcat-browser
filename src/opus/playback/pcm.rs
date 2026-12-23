//! Channel conversion and the last steps before a sound device.

use super::super::OpusHead;
use super::track::TrackError;
use std::f32::consts::FRAC_1_SQRT_2;

/// Order and number of output channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The channels of the track in their own order. For mapping family 1 that
    /// is the Vorbis order (RFC 7845 section 5.1.1.2).
    Source,
    /// The channels of families 0 and 1 in the order of WAVE files.
    Wave,
    /// Left and right. More channels are mixed with the matrices of RFC 7845
    /// section 5.1.1.5 and RFC 8486 section 4.
    Stereo,
    /// The mean of left and right.
    Mono,
}

/// Where each WAVE channel is in Vorbis order, for 1 to 8 channels.
const WAVE: [&[usize]; 8] = [
    &[0],
    &[0, 1],
    &[0, 2, 1],
    &[0, 1, 2, 3],
    &[0, 2, 1, 3, 4],
    &[0, 2, 1, 5, 3, 4],
    &[0, 2, 1, 6, 5, 3, 4],
    &[0, 2, 1, 7, 5, 6, 3, 4],
];

/// Converts interleaved samples from the channels of a track to a layout.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Mixer {
    inputs: usize,
    /// For each output the inputs and their weights.
    rows: Vec<Vec<(usize, f32)>>,
    /// Whether nothing changes.
    identity: bool,
}

impl Mixer {
    pub fn new(head: &OpusHead, layout: Layout) -> Result<Self, TrackError> {
        let n = usize::from(head.channels);
        // Families 0 and 1 name their channels.
        let speakers = head.mapping_family <= 1;
        let single = |i: usize| vec![(i, 1.0)];
        let rows: Vec<_> = match layout {
            Layout::Source => (0..n).map(single).collect(),
            Layout::Wave if speakers => WAVE[n - 1].iter().copied().map(single).collect(),
            Layout::Wave => return Err(TrackError::Layout),
            Layout::Stereo => stereo(head)?.into(),
            Layout::Mono if speakers && n == 1 => vec![single(0)],
            Layout::Mono => {
                let mut row = vec![0.0; n];
                for (i, weight) in stereo(head)?.into_iter().flatten() {
                    row[i] += weight / 2.0;
                }
                let row = row.into_iter().enumerate();
                vec![row.filter(|(_, w)| *w != 0.0).collect()]
            }
        };
        let identity = rows.len() == n && rows.iter().enumerate().all(|(i, r)| *r == [(i, 1.0)]);
        Ok(Self {
            inputs: n,
            rows,
            identity,
        })
    }

    pub fn outputs(&self) -> usize {
        self.rows.len()
    }

    /// Mixes whole frames, in the memory of `mixed` if there is a change.
    pub fn mix<'a>(&self, samples: &'a mut [f32], mixed: &'a mut Vec<f32>) -> &'a mut [f32] {
        if self.identity {
            return samples;
        }
        mixed.clear();
        for frame in samples.chunks_exact(self.inputs) {
            for row in &self.rows {
                mixed.push(row.iter().map(|&(i, w)| w * frame[i]).sum());
            }
        }
        mixed
    }
}

/// Weights for left and right.
fn stereo(head: &OpusHead) -> Result<[Vec<(usize, f32)>; 2], TrackError> {
    let n = usize::from(head.channels);
    let half = 0.5;
    let near = 3f32.sqrt() / 2.0;
    let center = FRAC_1_SQRT_2;
    // Weights of each kind of speaker for left and right.
    let (fl, fr, fc) = ((1.0, 0.0), (0.0, 1.0), (center, center));
    let (sl, sr) = ((near, half), (half, near));
    let (rc, lfe) = ((near * center, near * center), fc);
    let speakers = match (head.mapping_family, n) {
        (0 | 1, 1) => return Ok([vec![(0, 1.0)], vec![(0, 1.0)]]),
        (0 | 1, 2) => vec![fl, fr],
        (1, 3) => vec![fl, fc, fr],
        (1, 4) => vec![fl, fr, sl, sr],
        (1, 5) => vec![fl, fc, fr, sl, sr],
        (1, 6) => vec![fl, fc, fr, sl, sr, lfe],
        (1, 7) => vec![fl, fc, fr, sl, sr, rc, lfe],
        (1, 8) => vec![fl, fc, fr, sl, sr, sl, sr, lfe],
        (2 | 3, _) => {
            // An integral order has a square number of channels. Two more are
            // plain stereo. The first two of the others are named W and Y.
            let plain = n.isqrt().pow(2) != n;
            let sphere = if plain { n - 2 } else { n };
            let share = if plain { 0.25 } else { 0.5 };
            let mut rows = [vec![(0, share)], vec![(0, share)]];
            for (side, row) in rows.iter_mut().enumerate() {
                if sphere > 1 {
                    row.push((1, if side == 0 { share } else { -share }));
                }
                if plain {
                    row.push((sphere + side, 0.5));
                }
            }
            return Ok(rows);
        }
        _ => return Err(TrackError::Layout),
    };
    // Each row adds up to 1 for up to four channels, and to 2 for more.
    let sum: f32 = speakers.iter().map(|s| s.0).sum();
    let scale = if n <= 4 { 1.0 } else { 2.0 } / sum;
    let row = |weights: &mut dyn Iterator<Item = f32>| {
        let weights = weights.enumerate().filter(|(_, w)| *w != 0.0);
        weights.map(|(i, w)| (i, w * scale)).collect()
    };
    Ok([
        row(&mut speakers.iter().map(|s| s.0)),
        row(&mut speakers.iter().map(|s| s.1)),
    ])
}

/// Volume that changes over 5 ms, without a click.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Volume {
    now: f32,
    target: f32,
    /// Frames left until `now` reaches `target`.
    left: u16,
    /// Whether anything has been heard at `now`.
    used: bool,
}

impl Volume {
    const RAMP: u16 = 240;

    pub fn new() -> Self {
        Self {
            now: 1.0,
            target: 1.0,
            left: 0,
            used: false,
        }
    }

    /// Ignores anything but finite numbers from 0 up.
    pub fn set(&mut self, volume: f32) {
        if volume.is_finite() && volume >= 0.0 && volume != self.target {
            self.target = volume;
            self.left = if self.used { Self::RAMP } else { 0 };
        }
    }

    /// Applies the volume to whole frames and limits them to -1 to 1.
    pub fn finish(&mut self, samples: &mut [f32], channels: usize) {
        self.used |= !samples.is_empty();
        let ramp = samples.len().min(usize::from(self.left) * channels);
        let (ramp, rest) = samples.split_at_mut(ramp);
        for frame in ramp.chunks_exact_mut(channels) {
            self.now += (self.target - self.now) / f32::from(self.left);
            self.left -= 1;
            frame.iter_mut().for_each(|x| *x = limit(*x * self.now));
        }
        if self.left == 0 {
            self.now = self.target;
        }
        if self.now == 1.0 {
            rest.iter_mut().for_each(|x| *x = limit(*x));
        } else {
            rest.iter_mut().for_each(|x| *x = limit(*x * self.now));
        }
    }
}

/// Frames of a fade: 2.5 ms.
pub(super) const FADE: usize = 120;

/// Raises the beginning of a signal from zero.
pub(super) fn fade_in(samples: &mut [f32], channels: usize) {
    for (i, frame) in samples.chunks_exact_mut(channels).take(FADE).enumerate() {
        frame.iter_mut().for_each(|x| *x *= i as f32 / FADE as f32);
    }
}

/// Lowers the end of a signal to zero.
pub(super) fn fade_out(samples: &mut [f32], channels: usize) {
    let frames = samples.len() / channels;
    let end = &mut samples[frames.saturating_sub(FADE) * channels..];
    for (i, frame) in end.chunks_exact_mut(channels).rev().enumerate() {
        frame.iter_mut().for_each(|x| *x *= i as f32 / FADE as f32);
    }
}

fn limit(x: f32) -> f32 {
    x.clamp(-1.0, 1.0)
}

/// Replaces samples that are no numbers or infinite by silence. Returns how
/// many there were.
pub(super) fn sanitize(samples: &mut [f32]) -> u64 {
    let mut count = 0;
    for x in samples.iter_mut().filter(|x| !x.is_finite()) {
        *x = 0.0;
        count += 1;
    }
    count
}

/// Converts samples to 16 bits, rounded to nearest and limited.
pub fn to_i16(samples: &[f32], output: &mut [i16]) {
    for (y, x) in output.iter_mut().zip(samples) {
        // The conversion limits, and gives 0 for NaN.
        *y = (x * 32768.0).round_ties_even() as i16;
    }
}

#[cfg(test)]
mod tests {
    use super::super::track::head_bytes;
    use super::*;

    fn head(family: u8, channels: u8) -> OpusHead {
        let mut table = vec![];
        if family != 0 {
            table = vec![channels, 0];
            table.extend(0..channels);
        }
        OpusHead::parse(&head_bytes(family, channels, &table, 0, 0)).unwrap()
    }

    /// Weights by output, then input.
    fn dense(family: u8, channels: u8, layout: Layout) -> Vec<Vec<f32>> {
        let mixer = Mixer::new(&head(family, channels), layout).unwrap();
        let n = usize::from(channels);
        let unit = |i| (0..n).map(|j| f32::from(u8::from(i == j))).collect();
        let columns: Vec<Vec<f32>> = (0..n)
            .map(|i| {
                let mut input: Vec<f32> = unit(i);
                mixer.mix(&mut input, &mut Vec::new()).to_vec()
            })
            .collect();
        (0..mixer.outputs())
            .map(|o| columns.iter().map(|c| c[o]).collect())
            .collect()
    }

    #[test]
    fn stereo_matrices_match_the_published_ones() {
        // RFC 7845, figures 4 to 9, left row.
        let figures: [&[f32]; 6] = [
            &[0.585786, 0.414214, 0.0],
            &[0.422650, 0.0, 0.366025, 0.211325],
            &[0.650802, 0.460186, 0.0, 0.563611, 0.325401],
            &[0.529067, 0.374107, 0.0, 0.458186, 0.264534, 0.374107],
            &[
                0.455310, 0.321953, 0.0, 0.394310, 0.227655, 0.278819, 0.321953,
            ],
            &[
                0.388631, 0.274804, 0.0, 0.336565, 0.194316, 0.336565, 0.194316, 0.274804,
            ],
        ];
        // The same figures, right row, as indices of the left row.
        let mirror: [&[usize]; 6] = [
            &[2, 1, 0],
            &[1, 0, 3, 2],
            &[2, 1, 0, 4, 3],
            &[2, 1, 0, 4, 3, 5],
            &[2, 1, 0, 4, 3, 5, 6],
            &[2, 1, 0, 4, 3, 6, 5, 7],
        ];
        for ((want, mirror), n) in figures.iter().zip(mirror).zip(3..) {
            let got = dense(1, n, Layout::Stereo);
            for i in 0..usize::from(n) {
                assert!((got[0][i] - want[i]).abs() < 2e-6, "{n} channels: {got:?}");
                assert_eq!(got[1][i], got[0][mirror[i]]);
            }
        }
        // RFC 8486, figures 5 and 6.
        assert_eq!(
            dense(2, 4, Layout::Stereo),
            [[0.5, 0.5, 0.0, 0.0], [0.5, -0.5, 0.0, 0.0]]
        );
        assert_eq!(
            dense(2, 6, Layout::Stereo),
            [
                [0.25, 0.25, 0.0, 0.0, 0.5, 0.0],
                [0.25, -0.25, 0.0, 0.0, 0.0, 0.5]
            ]
        );
        assert_eq!(dense(2, 1, Layout::Stereo), [[0.5], [0.5]]);
        assert_eq!(
            dense(2, 3, Layout::Stereo),
            [[0.25, 0.5, 0.0], [0.25, 0.0, 0.5]]
        );
    }

    #[test]
    fn small_layouts() {
        for family in [0, 1] {
            assert_eq!(dense(family, 1, Layout::Stereo), [[1.0], [1.0]]);
            assert_eq!(dense(family, 2, Layout::Mono), [[0.5, 0.5]]);
            assert_eq!(dense(family, 1, Layout::Mono), [[1.0]]);
            for layout in [Layout::Source, Layout::Wave, Layout::Stereo] {
                assert_eq!(dense(family, 2, layout), [[1.0, 0.0], [0.0, 1.0]]);
            }
        }
        // W alone is the mono signal.
        assert_eq!(dense(2, 4, Layout::Mono), [[0.5, 0.0, 0.0, 0.0]]);
    }

    #[test]
    fn wave_order_moves_every_channel_once() {
        // FL FR FC LFE BL BR SL SR from FL FC FR SL SR BL BR LFE.
        let got = dense(1, 8, Layout::Wave);
        let at: Vec<_> = got
            .iter()
            .map(|r| r.iter().position(|w| *w == 1.0))
            .collect();
        assert_eq!(at, [0, 2, 1, 7, 5, 6, 3, 4].map(Some));
        for n in 1..=8 {
            let mut order = WAVE[n - 1].to_vec();
            order.sort_unstable();
            assert!(order.into_iter().eq(0..n));
        }
    }

    #[test]
    fn undefined_conversions_are_refused() {
        for layout in [Layout::Stereo, Layout::Mono, Layout::Wave] {
            for n in [1, 2, 3] {
                let refused = Mixer::new(&head(255, n), layout);
                assert_eq!(refused, Err(TrackError::Layout));
            }
        }
        assert!(Mixer::new(&head(2, 4), Layout::Wave).is_err());
        let any = Mixer::new(&head(255, 9), Layout::Source).unwrap();
        assert!(any.identity);
    }

    #[test]
    fn volume_moves_smoothly_whatever_the_request_size() {
        let run = |sizes: &[usize]| {
            let mut volume = Volume::new();
            let mut out = Vec::new();
            for (i, size) in sizes.iter().cycle().take(600).enumerate() {
                match i {
                    3 => volume.set(0.25),
                    4 => volume.set(f32::NAN),
                    5 => volume.set(-1.0),
                    _ => {}
                }
                let mut block = vec![0.5; 2 * size];
                volume.finish(&mut block, 2);
                out.extend(block);
            }
            out
        };
        let got = run(&[10]);
        assert_eq!(got[59], 0.5);
        assert_eq!(got[got.len() - 1], 0.125);
        for pair in got.chunks(2).collect::<Vec<_>>().windows(2) {
            assert!((pair[0][0] - pair[1][0]).abs() < 0.002);
            assert_eq!(pair[0][0], pair[0][1]);
        }
        // The same change at frame 30 in other portions.
        let other = run(&[29, 0, 1, 7, 200]);
        assert_eq!(got[..4000], other[..4000]);
    }

    #[test]
    fn output_is_finite_and_limited() {
        let mut x = [f32::NAN, f32::INFINITY, -f32::INFINITY, 0.5, 1e30, -7.0];
        assert_eq!(sanitize(&mut x), 3);
        assert_eq!(x, [0.0, 0.0, 0.0, 0.5, 1e30, -7.0]);
        assert_eq!(sanitize(&mut x), 0);
        // Headroom is kept until the volume has been applied.
        let mut volume = Volume::new();
        // Before the first sample there is nothing to change from.
        volume.set(0.1);
        volume.finish(&mut x, 1);
        assert_eq!(x[..3], [0.0; 3]);
        assert!((x[3] - 0.05).abs() < 1e-6 && x[4] == 1.0);
        assert!((x[5] + 0.7).abs() < 1e-6);
        let mut out = [7; 6];
        to_i16(&[1.0, -1.0, f32::NAN, 0.5, 1e30, -2.0], &mut out);
        assert_eq!(out, [32767, -32768, 0, 16384, 32767, -32768]);
        to_i16(&[0.5 / 32768.0, 1.5 / 32768.0], &mut out);
        assert_eq!(out[..2], [0, 2]);
    }

    #[test]
    fn fades_end_at_zero() {
        let mut x = [1.0; 600];
        fade_out(&mut x, 2);
        assert_eq!((x[359], x[360], x[599]), (1.0, 119.0 / 120.0, 0.0));
        let mut short = [1.0; 3];
        fade_out(&mut short, 1);
        assert_eq!(short[2], 0.0);
        fade_out(&mut [], 2);
        let mut x = [1.0; 600];
        fade_in(&mut x, 2);
        assert_eq!((x[0], x[239], x[240]), (0.0, 119.0 / 120.0, 1.0));
    }
}
