//! Stateful arithmetic for Web Audio sources and simple nodes.
#![allow(dead_code)]
use crate::web_audio::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
pub fn gain(input: &Buffer, values: &Block, b: &mut Budget<'_>) -> Result<Buffer> {
    if input.frames() != QUANTUM {
        return Err(Error::Length);
    }
    let mut out = Buffer::new(input.channels(), QUANTUM, input.rate(), b)?;
    for ch in 0..input.channels() {
        b.spend(QUANTUM)?;
        for ((y, &x), &g) in out
            .channel_mut(ch)?
            .iter_mut()
            .zip(input.channel(ch)?)
            .zip(values)
        {
            *y = x * g
        }
    }
    Ok(out)
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Schedule {
    start: Option<f64>,
    stop: Option<f64>,
}
impl Schedule {
    pub fn start(&mut self, time: f64) -> Result<()> {
        if self.start.is_some() {
            return Err(Error::State);
        }
        if !time.is_finite() || time < 0.0 {
            return Err(Error::Range);
        }
        self.start = Some(time);
        Ok(())
    }
    pub fn stop(&mut self, time: f64) -> Result<()> {
        if self.start.is_none() {
            return Err(Error::State);
        }
        if !time.is_finite() || time < 0.0 {
            return Err(Error::Range);
        }
        self.stop = Some(time);
        Ok(())
    }
    pub fn active(self, t: f64) -> bool {
        self.start.is_some_and(|s| t >= s) && self.stop.is_none_or(|s| t < s)
    }
    pub fn constant(
        self,
        frame: u64,
        rate: f64,
        offset: &Block,
        b: &mut Budget<'_>,
    ) -> Result<Buffer> {
        let mut y = Buffer::new(1, QUANTUM, rate, b)?;
        b.spend(QUANTUM)?;
        for (i, v) in y.channel_mut(0)?.iter_mut().enumerate() {
            if self.active((frame as f64 + i as f64) / rate) {
                *v = offset[i]
            }
        }
        Ok(y)
    }
}
pub struct Periodic {
    real: Vec<f32>,
    imag: Vec<f32>,
    factor: f64,
}
impl Periodic {
    pub fn new(
        real: Vec<f32>,
        imag: Vec<f32>,
        normalize: bool,
        points: usize,
        b: &mut Budget<'_>,
    ) -> Result<Self> {
        if real.len() != imag.len() || real.len() < 2 {
            return Err(Error::Length);
        }
        b.spend(real.len())?;
        if real.iter().chain(&imag).any(|v| !v.is_finite()) {
            return Err(Error::Range);
        }
        let mut wave = Self {
            real,
            imag,
            factor: 1.0,
        };
        if normalize {
            if points < 4 || !points.is_power_of_two() {
                return Err(Error::Range);
            }
            let mut peak = 0.0f64;
            for n in 0..points {
                peak = peak.max(wave.at(n as f64 / points as f64, usize::MAX, b)?.abs())
            }
            if peak > 0.0 {
                wave.factor = 1.0 / peak
            }
        }
        Ok(wave)
    }
    fn at(&self, phase: f64, limit: usize, b: &mut Budget<'_>) -> Result<f64> {
        let mut sum = 0.0;
        for k in 1..=limit.min(self.real.len() - 1) {
            b.spend(1)?;
            let (s, c) = (TAU * phase * k as f64).sin_cos();
            sum += c * self.real[k] as f64 + s * self.imag[k] as f64
        }
        Ok(sum * self.factor)
    }
}
pub enum Wave {
    Sine,
    Square,
    Sawtooth,
    Triangle,
    Custom(Periodic),
}
pub struct Oscillator {
    pub schedule: Schedule,
    pub wave: Wave,
    phase: f64,
    started: bool,
    pub harmonics: usize,
}
impl Oscillator {
    pub fn new(wave: Wave, harmonics: usize) -> Result<Self> {
        if harmonics == 0 {
            return Err(Error::Limit);
        }
        Ok(Self {
            wave,
            harmonics,
            schedule: Schedule::default(),
            phase: 0.0,
            started: false,
        })
    }
    fn sample(&self, phase: f64, step: f64, b: &mut Budget<'_>) -> Result<f32> {
        let n = if step == 0.0 {
            self.harmonics
        } else {
            ((0.5 / step.abs()).floor() as usize).min(self.harmonics)
        };
        let theta = TAU * phase;
        if let Wave::Custom(w) = &self.wave {
            return Ok(w.at(phase, n, b)? as f32);
        }
        if matches!(self.wave, Wave::Sine) {
            return Ok(theta.sin() as f32);
        }
        let mut sum = 0.0;
        for k in 1..=n {
            b.spend(1)?;
            let j = k as f64;
            let coefficient = match self.wave {
                Wave::Square if k % 2 == 1 => 4.0 / (j * PI),
                Wave::Sawtooth => (if k % 2 == 1 { 2.0 } else { -2.0 }) / (j * PI),
                Wave::Triangle if k % 2 == 1 => {
                    (if k % 4 == 1 { 8.0 } else { -8.0 }) / (j * PI).powi(2)
                }
                _ => continue,
            };
            sum += coefficient * (theta * j).sin()
        }
        Ok(sum as f32)
    }
    pub fn render(
        &mut self,
        frame: u64,
        rate: f64,
        freq: &Block,
        detune: &Block,
        b: &mut Budget<'_>,
    ) -> Result<Buffer> {
        let mut out = Buffer::new(1, QUANTUM, rate, b)?;
        let (mut phase, mut started) = (self.phase, self.started);
        for (i, y) in out.channel_mut(0)?.iter_mut().enumerate() {
            b.spend(1)?;
            let t = (frame as f64 + i as f64) / rate;
            if !self.schedule.active(t) {
                continue;
            }
            let step =
                (freq[i] as f64 / rate * (detune[i] as f64 / 1200.0).exp2()).clamp(-0.5, 0.5);
            if !step.is_finite() {
                return Err(Error::Range);
            }
            if !started {
                phase = ((t - self.schedule.start.unwrap_or(t)) * rate * step).rem_euclid(1.0);
                started = true
            }
            *y = self.sample(phase, step, b)?;
            phase = (phase + step).rem_euclid(1.0)
        }
        self.phase = phase;
        self.started = started;
        Ok(out)
    }
}
pub struct BufferSource {
    pub schedule: Schedule,
    pub data: Buffer,
    pub looping: Option<(f64, f64)>,
    offset: f64,
    position: Option<f64>,
    elapsed: f64,
    duration: Option<f64>,
    entered: bool,
    ended: bool,
}
fn sample(data: &[f32], position: f64) -> f64 {
    if position < 0.0 || position >= data.len() as f64 {
        return 0.0;
    }
    let i = position as usize;
    let f = position.fract();
    (1.0 - f) * data[i] as f64 + f * data.get(i + 1).copied().unwrap_or(0.0) as f64
}
impl BufferSource {
    pub fn new(data: Buffer, offset: f64, duration: Option<f64>) -> Result<Self> {
        if !offset.is_finite()
            || offset < 0.0
            || duration.is_some_and(|d| !d.is_finite() || d < 0.0)
        {
            return Err(Error::Range);
        }
        Ok(Self {
            schedule: Schedule::default(),
            data,
            looping: None,
            offset,
            position: None,
            elapsed: 0.0,
            duration,
            entered: false,
            ended: false,
        })
    }
    pub fn ended(&self) -> bool {
        self.ended
    }
    pub fn render(
        &mut self,
        frame: u64,
        rate: f64,
        playback: f32,
        cents: f32,
        b: &mut Budget<'_>,
    ) -> Result<Buffer> {
        let speed = playback as f64 * (cents as f64 / 1200.0).exp2();
        if !speed.is_finite() {
            return Err(Error::Range);
        }
        let channels = self.data.channels();
        let mut out = Buffer::new(channels, QUANTUM, rate, b)?;
        let source_rate = self.data.rate();
        let length = self.data.frames() as f64;
        let (lo, hi) = match self.looping {
            Some((a, z)) if !a.is_finite() || !z.is_finite() => return Err(Error::Range),
            Some((a, z)) if a >= 0.0 && a < z && a * source_rate < length => {
                (a * source_rate, (z * source_rate).min(length))
            }
            _ => (0.0, length),
        };
        let step = speed * source_rate / rate;
        if !step.is_finite() || hi <= lo {
            return Err(Error::Range);
        }
        let (mut pos, mut elapsed, mut entered, mut ended) =
            (self.position, self.elapsed, self.entered, self.ended);
        for i in 0..QUANTUM {
            b.spend(channels)?;
            let t = (frame as f64 + i as f64) / rate;
            if ended
                || self.schedule.stop.is_some_and(|s| s <= t)
                || self.duration.is_some_and(|d| elapsed >= d)
            {
                ended = true;
                break;
            }
            if !self.schedule.active(t) {
                continue;
            }
            let mut x = pos.unwrap_or_else(|| {
                let mut x = (self.offset * source_rate).min(length);
                if self.looping.is_some() {
                    x = if speed >= 0.0 { x.min(hi) } else { x.max(lo) }
                }
                x
            });
            if !x.is_finite() {
                return Err(Error::Range);
            }
            if self.looping.is_some() {
                entered |= if speed >= 0.0 { x >= lo } else { x <= hi };
                if entered {
                    x = lo + (x - lo).rem_euclid(hi - lo)
                }
            } else {
                entered = false
            }
            if x < 0.0 || x >= length {
                ended = true;
                break;
            }
            for ch in 0..channels {
                let d = self.data.channel(ch)?;
                let value = if entered && x.floor() + 1.0 >= hi {
                    let from = x.floor().max(lo);
                    let f = (x - from) / (hi - from);
                    sample(d, from) * (1.0 - f) + sample(d, lo) * f
                } else {
                    sample(d, x)
                };
                out.channel_mut(ch)?[i] = value as f32
            }
            pos = Some(x + step);
            elapsed += speed / rate
        }
        self.position = pos;
        self.entered = entered;
        self.elapsed = elapsed;
        self.ended = ended;
        Ok(out)
    }
}
pub struct Delay {
    ring: Buffer,
    cursor: usize,
    max: f64,
}
impl Delay {
    pub fn new(channels: usize, sr: f64, seconds: f64, b: &mut Budget<'_>) -> Result<Self> {
        if !seconds.is_finite() || seconds <= 0.0 || seconds >= 180.0 {
            return Err(Error::Range);
        }
        let len = ((sr * seconds).ceil() as usize)
            .checked_add(2)
            .ok_or(Error::Limit)?;
        Ok(Self {
            ring: Buffer::new(channels, len, sr, b)?,
            cursor: 0,
            max: seconds,
        })
    }
    pub fn process(&mut self, input: &Buffer, times: &Block, b: &mut Budget<'_>) -> Result<Buffer> {
        if input.frames() != QUANTUM
            || input.channels() != self.ring.channels()
            || input.rate() != self.ring.rate()
        {
            return Err(Error::Length);
        }
        if times.iter().any(|t| !t.is_finite()) {
            return Err(Error::Range);
        }
        let mut out = Buffer::new(input.channels(), QUANTUM, input.rate(), b)?;
        b.spend(QUANTUM.saturating_mul(input.channels()))?;
        let n = self.ring.frames();
        for (i, &time) in times.iter().enumerate() {
            let delay = (time as f64).clamp(0.0, self.max) * input.rate();
            let whole = delay.floor() as usize;
            let f = delay.fract();
            let read = (self.cursor + n - whole) % n;
            for ch in 0..input.channels() {
                let ring = self.ring.channel_mut(ch)?;
                ring[self.cursor] = input.channel(ch)?[i];
                out.channel_mut(ch)?[i] =
                    (ring[read] as f64 * (1.0 - f) + ring[(read + n - 1) % n] as f64 * f) as f32
            }
            self.cursor = (self.cursor + 1) % n
        }
        Ok(out)
    }
}
pub fn panner(input: &Buffer, pan: &Block, b: &mut Budget<'_>) -> Result<Buffer> {
    if input.frames() != QUANTUM || input.channels() > 2 {
        return Err(Error::Channels);
    }
    let mut o = Buffer::new(2, QUANTUM, input.rate(), b)?;
    let l = input.channel(0)?;
    let r = input.channel(1).ok();
    for (i, &p) in pan.iter().enumerate() {
        b.spend(1)?;
        let p = (p as f64).clamp(-1.0, 1.0);
        let x = if r.is_none() {
            (p + 1.0) * 0.5
        } else if p <= 0.0 {
            p + 1.0
        } else {
            p
        };
        let (sin, cos) = (x * FRAC_PI_2).sin_cos();
        let (a, d) = (cos as f32, sin as f32);
        let (left, right) = match r {
            None => (a * l[i], d * l[i]),
            Some(r) if p <= 0.0 => (l[i] + a * r[i], d * r[i]),
            Some(r) => (a * l[i], r[i] + d * l[i]),
        };
        o.channel_mut(0)?[i] = left;
        o.channel_mut(1)?[i] = right
    }
    Ok(o)
}
pub fn split(input: &Buffer, count: usize, b: &mut Budget<'_>) -> Result<Vec<Buffer>> {
    if count == 0 {
        return Err(Error::Channels);
    }
    let mut out = vec![];
    for ch in 0..count {
        let mut one = Buffer::new(1, input.frames(), input.rate(), b)?;
        if ch < input.channels() {
            one.copy_to(0, 0, input.channel(ch)?)?;
        }
        out.push(one)
    }
    Ok(out)
}
pub fn merge(inputs: &[Option<&Buffer>], sr: f64, b: &mut Budget<'_>) -> Result<Buffer> {
    let mut out = Buffer::new(inputs.len(), QUANTUM, sr, b)?;
    for (ch, input) in inputs.iter().enumerate() {
        if let Some(input) = input {
            if input.rate() != sr || input.frames() != QUANTUM {
                return Err(Error::Length);
            }
            let mono = mix(input, 1, Interpretation::Speakers, b)?;
            out.copy_to(ch, 0, mono.channel(0)?)?;
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            samples: 100000,
            work: 500000,
            stop: &|| false,
        }
    }
    fn source() -> Schedule {
        let mut s = Schedule::default();
        s.start(0.0).unwrap();
        s
    }
    #[test]
    fn source_schedule_and_gain() {
        let mut s = source();
        assert_eq!(s.start(1.0), Err(Error::State));
        s.stop(0.5).unwrap();
        let x = s.constant(0, 128.0, &[0.5; 128], &mut b()).unwrap();
        let y = gain(&x, &[2.0; 128], &mut b()).unwrap();
        assert_eq!(&y.channel(0).unwrap()[63..65], &[1.0, 0.0]);
    }
    #[test]
    fn phase_and_normalized_harmonics() {
        let custom = Periodic::new(vec![7.0, 0.0], vec![0.0, 4.0], true, 64, &mut b()).unwrap();
        for w in [
            Wave::Sine,
            Wave::Custom(custom),
            Wave::Triangle,
            Wave::Sawtooth,
            Wave::Square,
        ] {
            let mut osc = Oscillator::new(w, 16).unwrap();
            osc.schedule = source();
            let v = osc
                .render(0, 128.0, &[1.0; 128], &[1200.0; 128], &mut b())
                .unwrap();
            assert_eq!(v.channel(0).unwrap()[0], 0.0);
            let peak = v.channel(0).unwrap()[16];
            assert!(peak > 0.4 && peak < 1.1);
        }
    }
    #[test]
    fn interpolation_loop_and_duration() {
        let mut x = Buffer::new(1, 4, 4.0, &mut b()).unwrap();
        x.copy_to(0, 0, &[0.0, 1.0, 2.0, 3.0]).unwrap();
        let mut src = BufferSource::new(x, 0.0, Some(1.0)).unwrap();
        src.schedule = source();
        src.looping = Some((0.25, 0.75));
        let y = src.render(0, 8.0, 1.0, 0.0, &mut b()).unwrap();
        assert_eq!(
            &y.channel(0).unwrap()[..9],
            &[0.0, 0.5, 1.0, 1.5, 2.0, 1.5, 1.0, 1.5, 0.0]
        );
        assert!(src.ended())
    }
    #[test]
    fn delay_pan_split_merge() {
        let mut x = Buffer::new(1, 128, 128.0, &mut b()).unwrap();
        x.channel_mut(0).unwrap()[127] = 1.0;
        let mut d = Delay::new(1, 128.0, 1.0, &mut b()).unwrap();
        let first = d.process(&x, &[0.5 / 128.0; 128], &mut b()).unwrap();
        assert_eq!(first.channel(0).unwrap()[127], 0.5);
        let next = d.process(&x, &[0.5 / 128.0; 128], &mut b()).unwrap();
        assert_eq!(next.channel(0).unwrap()[0], 0.5);
        let stereo = panner(&x, &[-1.0; 128], &mut b()).unwrap();
        let parts = split(&stereo, 3, &mut b()).unwrap();
        assert_eq!(
            merge(&[Some(&parts[0]), None], 128.0, &mut b()).unwrap(),
            stereo
        );
        assert_eq!(parts[2].channel(0).unwrap(), [0.0; 128])
    }
    #[test]
    fn source_errors() {
        assert!(matches!(
            Periodic::new(vec![], vec![], true, 16, &mut b()),
            Err(Error::Length)
        ));
        assert!(matches!(
            Delay::new(1, 1.0, 180.0, &mut b()),
            Err(Error::Range)
        ));
        assert!(matches!(Oscillator::new(Wave::Sine, 0), Err(Error::Limit)));
        assert_eq!(
            source().constant(
                0,
                1.0,
                &[0.0; 128],
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
#[test]
fn reverse_fractional_offset() {
    let mut b = Budget {
        samples: 500,
        work: 1000,
        stop: &|| false,
    };
    let mut x = Buffer::new(1, 4, 4.0, &mut b).unwrap();
    x.copy_to(0, 0, &[1.0, 2.0, 3.0, 4.0]).unwrap();
    let mut s = BufferSource::new(x, 0.625, None).unwrap();
    s.schedule.start(0.0).unwrap();
    let block = s.render(0, 4.0, -1.0, 0.0, &mut b).unwrap();
    assert_eq!(&block.channel(0).unwrap()[..4], &[3.5, 2.5, 1.5, 0.0]);
}
