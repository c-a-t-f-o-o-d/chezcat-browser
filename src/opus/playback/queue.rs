//! Bounded store of decoded samples with their positions.

use std::collections::VecDeque;

/// Stretches with positions of their own that the queue holds at most.
const MAX_SEGMENTS: usize = 1024;

#[derive(Debug, Clone, Copy)]
struct Segment {
    position: i64,
    frames: u64,
    /// Silence takes no memory, however long it is.
    silent: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Queue {
    channels: usize,
    capacity: usize,
    samples: VecDeque<f32>,
    segments: VecDeque<Segment>,
    frames: u64,
}

impl Queue {
    /// Allocates nothing until there is audio.
    pub fn new(channels: usize, capacity: usize) -> Self {
        Self {
            channels,
            capacity,
            samples: VecDeque::new(),
            segments: VecDeque::new(),
            frames: 0,
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames that can be read, including silence.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Whether a packet with `frames` frames of audio fits.
    pub fn has_room(&self, frames: usize) -> bool {
        // A packet adds at most four segments.
        self.samples.len() / self.channels + frames <= self.capacity
            && self.segments.len() + 4 <= MAX_SEGMENTS
    }

    /// Position of the next frame to be read.
    pub fn position(&self) -> Option<i64> {
        self.segments.front().map(|s| s.position)
    }

    pub fn memory(&self) -> usize {
        self.samples.capacity() * size_of::<f32>() + self.segments.capacity() * size_of::<Segment>()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.segments.clear();
        self.frames = 0;
    }

    /// Appends whole frames. The caller has checked that there is room.
    pub fn push(&mut self, position: i64, samples: &[f32]) {
        if self.samples.capacity() == 0 {
            self.samples.reserve_exact(self.capacity * self.channels);
        }
        self.samples.extend(samples);
        self.extend(position, (samples.len() / self.channels) as u64, false);
    }

    pub fn push_silence(&mut self, position: i64, frames: u64) {
        self.extend(position, frames, true);
    }

    fn extend(&mut self, position: i64, frames: u64, silent: bool) {
        if frames == 0 {
            return;
        }
        self.frames += frames;
        if let Some(last) = self.segments.back_mut() {
            if last.silent == silent && last.position + last.frames as i64 == position {
                last.frames += frames;
                return;
            }
        }
        self.segments.push_back(Segment {
            position,
            frames,
            silent,
        });
    }

    /// Takes frames with successive positions until `output` is full or there
    /// are no more. Returns their first position and their number.
    pub fn read(&mut self, output: &mut [f32]) -> Option<(i64, usize)> {
        let wanted = output.len() / self.channels;
        let first = self.position()?;
        let mut done = 0;
        while done < wanted {
            let Some(segment) = self.segments.front_mut() else {
                break;
            };
            if segment.position != first + done as i64 {
                break;
            }
            let n = (wanted - done).min(usize::try_from(segment.frames).unwrap_or(usize::MAX));
            let to = &mut output[done * self.channels..(done + n) * self.channels];
            if segment.silent {
                to.fill(0.0);
            } else {
                let (a, b) = self.samples.as_slices();
                let split = a.len().min(to.len());
                let (to_a, to_b) = to.split_at_mut(split);
                to_a.copy_from_slice(&a[..split]);
                to_b.copy_from_slice(&b[..to_b.len()]);
                self.samples.drain(..to.len());
            }
            segment.position += n as i64;
            segment.frames -= n as u64;
            if segment.frames == 0 {
                self.segments.pop_front();
            }
            done += n;
        }
        self.frames -= done as u64;
        Some((first, done))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::celt::Random;
    use super::*;

    #[test]
    fn any_portions_give_the_same_samples() {
        let mut random = Random::new(5);
        for channels in [1, 2, 6] {
            let mut q = Queue::new(channels, 1000);
            let (mut written, mut read) = (0, 0);
            let value = |frame: i64| {
                // Every third stretch of 100 frames is silent.
                if frame / 100 % 3 == 2 {
                    0.0
                } else {
                    frame as f32
                }
            };
            let mut out = vec![0.0; 700 * channels];
            while read < 200_000 {
                let n = 100 - written % 100;
                if written / 100 % 3 == 2 {
                    q.push_silence(written, n as u64);
                    written += n;
                } else if q.has_room(n as usize) {
                    let n = 1 + random.below(n as usize) as i64;
                    let samples: Vec<f32> = (written..written + n)
                        .flat_map(|f| vec![value(f); channels])
                        .collect();
                    q.push(written, &samples);
                    written += n;
                }
                let want = random.below(150);
                let got = q.read(&mut out[..want * channels]);
                if let Some((position, frames)) = got {
                    assert_eq!(position, read);
                    assert_eq!(frames as i64, (want as i64).min(written - read));
                    for (i, frame) in out.chunks(channels).take(frames).enumerate() {
                        assert!(frame.iter().all(|x| *x == value(read + i as i64)));
                    }
                    read += frames as i64;
                }
                assert_eq!(q.frames() as i64, written - read);
                assert!(q.samples.len() <= 1000 * channels);
            }
        }
    }

    #[test]
    fn reads_stop_where_positions_jump() {
        let mut q = Queue::new(1, 100);
        assert_eq!(q.read(&mut [0.0; 4]), None);
        q.push(5, &[1.0, 2.0]);
        q.push_silence(7, 1);
        q.push(50, &[3.0]);
        q.push_silence(51, u64::MAX / 4);
        let mut out = [9.0; 8];
        assert_eq!(q.read(&mut []), Some((5, 0)));
        assert_eq!(q.read(&mut out), Some((5, 3)));
        assert_eq!(out[..4], [1.0, 2.0, 0.0, 9.0]);
        assert_eq!(q.read(&mut out), Some((50, 8)));
        assert_eq!(out[..2], [3.0, 0.0]);
        q.clear();
        assert_eq!((q.position(), q.frames()), (None, 0));
    }

    #[test]
    fn segments_are_bounded_too() {
        let mut q = Queue::new(2, 1_000_000);
        for i in 0..MAX_SEGMENTS as i64 - 3 {
            assert!(q.has_room(1));
            q.push_silence(10 * i, 1);
        }
        assert!(!q.has_room(1));
        assert!(q.memory() < 100_000);
    }
}
