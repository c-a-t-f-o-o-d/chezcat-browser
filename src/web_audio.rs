//! Planar PCM, channel layouts and time-continuous Web Audio parameters.
#![allow(dead_code)]
pub const QUANTUM: usize = 128;
pub type Block = [f32; QUANTUM];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Range,
    Channels,
    Length,
    Overlap,
    Limit,
    Cancelled,
    State,
    Coefficients,
    Connection,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub samples: usize,
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn spend(&mut self, n: usize) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
    pub fn allocate(&mut self, n: usize) -> Result<()> {
        self.spend(1)?;
        self.samples = self.samples.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
}
pub fn sample_rate(rate: f64) -> Result<()> {
    if !rate.is_finite() || rate <= 0.0 {
        Err(Error::Range)
    } else {
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Buffer {
    rate: f64,
    frames: usize,
    data: Vec<Vec<f32>>,
}
impl Buffer {
    pub fn new(channels: usize, frames: usize, rate: f64, b: &mut Budget<'_>) -> Result<Self> {
        sample_rate(rate)?;
        if channels == 0 {
            return Err(Error::Channels);
        }
        if frames == 0 {
            return Err(Error::Length);
        }
        b.allocate(channels.checked_mul(frames).ok_or(Error::Limit)?)?;
        let mut data = Vec::new();
        data.try_reserve_exact(channels).map_err(|_| Error::Limit)?;
        for _ in 0..channels {
            b.spend(1)?;
            let mut ch = Vec::new();
            ch.try_reserve_exact(frames).map_err(|_| Error::Limit)?;
            ch.resize(frames, 0.0);
            data.push(ch)
        }
        Ok(Self { rate, frames, data })
    }
    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub fn channels(&self) -> usize {
        self.data.len()
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn channel(&self, n: usize) -> Result<&[f32]> {
        self.data.get(n).map(Vec::as_slice).ok_or(Error::Channels)
    }
    pub fn channel_mut(&mut self, n: usize) -> Result<&mut [f32]> {
        self.data
            .get_mut(n)
            .map(Vec::as_mut_slice)
            .ok_or(Error::Channels)
    }
    pub fn copy_to(&mut self, n: usize, start: usize, v: &[f32]) -> Result<usize> {
        let ch = self.channel_mut(n)?;
        let end = v.len().min(ch.len().saturating_sub(start));
        if end > 0 {
            ch[start..start + end].copy_from_slice(&v[..end])
        }
        Ok(end)
    }
    pub fn copy_from(&self, n: usize, start: usize, v: &mut [f32]) -> Result<usize> {
        let ch = self.channel(n)?;
        let end = v.len().min(ch.len().saturating_sub(start));
        if end > 0 {
            v[..end].copy_from_slice(&ch[start..start + end])
        }
        Ok(end)
    }
}
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Interpretation {
    Speakers,
    Discrete,
}
#[derive(Clone, Copy, Debug)]
pub enum Mode {
    Max,
    ClampedMax(usize),
    Explicit(usize),
}
impl Mode {
    pub fn count(self, largest: usize) -> Result<usize> {
        let n = match self {
            Self::Max => largest.max(1),
            Self::ClampedMax(n) => largest.max(1).min(n),
            Self::Explicit(n) => n,
        };
        if n == 0 {
            Err(Error::Channels)
        } else {
            Ok(n)
        }
    }
}
pub fn mix(src: &Buffer, n: usize, layout: Interpretation, b: &mut Budget<'_>) -> Result<Buffer> {
    let mut dst = Buffer::new(n, src.frames, src.rate, b)?;
    mix_add(src, &mut dst, layout, b)?;
    Ok(dst)
}
pub fn mix_add(
    src: &Buffer,
    dst: &mut Buffer,
    layout: Interpretation,
    b: &mut Budget<'_>,
) -> Result<()> {
    if src.rate != dst.rate || src.frames != dst.frames {
        return Err(Error::Length);
    }
    let (m, n) = (src.channels(), dst.channels());
    let k = std::f32::consts::FRAC_1_SQRT_2;
    for i in 0..src.frames {
        b.spend(n)?;
        let x = |j: usize| src.data[j][i];
        let mut add = |j: usize, v: f32| dst.data[j][i] += v;
        match (layout == Interpretation::Speakers, m, n) {
            (true, 1, 2 | 4) => {
                add(0, x(0));
                add(1, x(0))
            }
            (true, 1, 6) => add(2, x(0)),
            (true, 4, 6) => {
                for j in 0..2 {
                    add(j, x(j));
                    add(j + 4, x(j + 2))
                }
            }
            (true, 2, 1) => add(0, 0.5 * (x(0) + x(1))),
            (true, 4, 1) => add(0, 0.25 * (x(0) + x(1) + x(2) + x(3))),
            (true, 6, 1) => add(0, k * (x(0) + x(1)) + x(2) + 0.5 * (x(4) + x(5))),
            (true, 4, 2) => {
                for j in 0..2 {
                    add(j, 0.5 * (x(j) + x(j + 2)))
                }
            }
            (true, 6, 2) => {
                for j in 0..2 {
                    add(j, x(j) + k * (x(2) + x(j + 4)))
                }
            }
            (true, 6, 4) => {
                for j in 0..2 {
                    add(j, x(j) + k * x(2));
                    add(j + 2, x(j + 4))
                }
            }
            _ => {
                for j in 0..n.min(m) {
                    add(j, x(j))
                }
            }
        }
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rate {
    Audio,
    Control,
}
#[derive(Clone, Debug)]
pub enum Automation {
    Set(f32),
    Linear(f32),
    Exponential(f32),
    Target { value: f32, tau: f64 },
    Curve { values: Vec<f32>, duration: f64 },
}
#[derive(Clone, Debug)]
struct Point {
    time: f64,
    scheduled: f64,
    kind: Automation,
    cut: Option<f64>,
}
impl Point {
    fn end(&self) -> f64 {
        if let Automation::Curve { duration, .. } = self.kind {
            self.cut.unwrap_or(self.time + duration)
        } else {
            self.time
        }
    }
    fn ramp(&self) -> bool {
        matches!(
            self.kind,
            Automation::Linear(_) | Automation::Exponential(_)
        )
    }
}
#[derive(Clone, Debug)]
pub struct Param {
    initial: f32,
    default: f32,
    min: f32,
    max: f32,
    pub rate: Rate,
    events: Vec<Point>,
    limit: usize,
}
fn time(t: f64) -> Result<f64> {
    if t.is_finite() && t >= 0.0 {
        Ok(t)
    } else {
        Err(Error::Range)
    }
}
fn approach(start: f64, target: f64, dt: f64, tau: f64) -> f64 {
    if tau == 0.0 {
        target
    } else {
        target + (start - target) * (-dt / tau).exp()
    }
}
fn curve(values: &[f32], ratio: f64) -> f64 {
    let p = ratio.clamp(0.0, 1.0) * (values.len() - 1) as f64;
    let i = (p as usize).min(values.len() - 2);
    let f = p - i as f64;
    (1.0 - f) * values[i] as f64 + f * values[i + 1] as f64
}
impl Param {
    pub fn new(default: f32, min: f32, max: f32, rate: Rate, limit: usize) -> Result<Self> {
        if !default.is_finite() || !min.is_finite() || !max.is_finite() || min > max {
            return Err(Error::Range);
        }
        Ok(Self {
            initial: default,
            default,
            min,
            max,
            rate,
            limit,
            events: vec![],
        })
    }
    pub fn schedule(
        &mut self,
        now: f64,
        at: f64,
        kind: Automation,
        b: &mut Budget<'_>,
    ) -> Result<()> {
        let at = time(at)?.max(time(now)?);
        b.spend(1)?;
        if self.events.len() >= self.limit {
            return Err(Error::Limit);
        }
        let mut end = at;
        match &kind {
            Automation::Curve { values, duration } => {
                if values.len() < 2 {
                    return Err(Error::Length);
                }
                if time(*duration)? == 0.0 {
                    return Err(Error::Range);
                }
                end = time(at + duration)?;
                b.spend(values.len())?;
                if values.iter().any(|v| !v.is_finite()) {
                    return Err(Error::Range);
                }
            }
            Automation::Target { value, tau } => {
                time(*tau)?;
                if !value.is_finite() {
                    return Err(Error::Range);
                }
            }
            Automation::Exponential(0.0) => return Err(Error::Range),
            Automation::Exponential(v) | Automation::Linear(v) | Automation::Set(v) => {
                if !v.is_finite() {
                    return Err(Error::Range);
                }
            }
        }
        for p in &self.events {
            b.spend(1)?;
            if (p.time <= at && at < p.end()) || (at < p.time && p.time < end) {
                return Err(Error::Overlap);
            }
        }
        let i = self.events.partition_point(|p| p.time <= at);
        self.events.insert(
            i,
            Point {
                time: at,
                scheduled: now,
                kind,
                cut: None,
            },
        );
        Ok(())
    }
    pub fn cancel(&mut self, now: f64, at: f64, hold: bool, b: &mut Budget<'_>) -> Result<()> {
        let t = time(at)?.max(time(now)?);
        b.spend(self.events.len())?;
        if !hold {
            self.events.retain(|p| {
                p.time < t && (p.end() < t || !matches!(p.kind, Automation::Curve { .. }))
            });
            return Ok(());
        }
        let v = self.value(t, b)?;
        let i = self.events.partition_point(|p| p.time <= t);
        let next = self.events.get(i).filter(|p| p.ramp());
        let scheduled = next.map_or(now, |p| p.scheduled);
        let kind = match next.map(|p| &p.kind) {
            Some(Automation::Linear(_)) => Automation::Linear(v),
            Some(Automation::Exponential(_)) if v != 0.0 => Automation::Exponential(v),
            _ => Automation::Set(v),
        };
        if i >= self.limit {
            return Err(Error::Limit);
        }
        self.events.truncate(i);
        if let Some(p) = self.events.last_mut() {
            if p.end() > t {
                p.cut = Some(t)
            }
        }
        self.events.push(Point {
            time: t,
            scheduled,
            kind,
            cut: None,
        });
        Ok(())
    }
    /// Return the intrinsic value before the input signal and nominal clamp.
    pub fn value(&self, t: f64, b: &mut Budget<'_>) -> Result<f32> {
        time(t)?;
        b.spend(1)?;
        let mut v = self.initial as f64;
        let mut start = 0.0;
        let mut target: Option<(f64, f64)> = None;
        for (i, p) in self.events.iter().enumerate() {
            b.spend(1)?;
            if let Some((goal, tau)) = target.take() {
                let stop = if p.ramp() {
                    p.scheduled.max(start)
                } else {
                    p.time
                };
                if t < stop {
                    return Ok(approach(v, goal, t - start, tau) as f32);
                }
                if stop > start || !p.ramp() {
                    v = approach(v, goal, stop - start, tau)
                }
                start = stop;
            } else if i == 0 && p.ramp() {
                start = p.scheduled
            }
            if t < p.time {
                if t < start || !p.ramp() {
                    return Ok(v as f32);
                }
                let f = (t - start) / (p.time - start);
                return Ok(match p.kind {
                    Automation::Linear(to) => v + (to as f64 - v) * f,
                    Automation::Exponential(to) if v * to as f64 > 0.0 => {
                        v * (to as f64 / v).powf(f)
                    }
                    _ => v,
                } as f32);
            }
            start = p.time;
            match &p.kind {
                Automation::Set(x) | Automation::Linear(x) | Automation::Exponential(x) => {
                    v = *x as f64
                }
                Automation::Target { value, tau } => target = Some((*value as f64, *tau)),
                Automation::Curve { values, duration } => {
                    let end = p.end();
                    v = curve(values, (t.min(end) - start) / duration);
                    if t < end {
                        return Ok(v as f32);
                    }
                    start = end
                }
            }
        }
        if let Some((goal, tau)) = target {
            v = approach(v, goal, t - start, tau)
        }
        Ok(v as f32)
    }
    pub fn render(&self, frame: u64, sr: f64, signal: &Block, b: &mut Budget<'_>) -> Result<Block> {
        sample_rate(sr)?;
        let mut out = [0.0; QUANTUM];
        let count = if self.rate == Rate::Control {
            1
        } else {
            QUANTUM
        };
        for i in 0..count {
            let at = frame.checked_add(i as u64).ok_or(Error::Range)? as f64 / sr;
            let v = self.value(at, b)? + signal[i];
            out[i] = if v.is_nan() { self.default } else { v }.clamp(self.min, self.max)
        }
        if count == 1 {
            out = [out[0]; QUANTUM]
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Automation::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 100000,
            samples: 10000,
            stop: &|| false,
        }
    }
    fn p() -> Param {
        Param::new(1.0, -2.0, 2.0, Rate::Audio, 20).unwrap()
    }
    #[test]
    fn speaker_matrices() {
        let mut mono = Buffer::new(1, 1, 48000.0, &mut b()).unwrap();
        mono.copy_to(0, 0, &[1.0]).unwrap();
        let mut six = mix(&mono, 6, Interpretation::Speakers, &mut b()).unwrap();
        assert_eq!(six.channel(2).unwrap(), [1.0]);
        six.channel_mut(3).unwrap()[0] = 100.0;
        assert_eq!(
            mix(&six, 1, Interpretation::Speakers, &mut b()).unwrap(),
            mono
        );
        assert_eq!(
            mix(&six, 1, Interpretation::Discrete, &mut b())
                .unwrap()
                .channel(0)
                .unwrap(),
            [0.0]
        );
        let quad = mix(&six, 4, Interpretation::Speakers, &mut b()).unwrap();
        assert_eq!(quad.channel(0).unwrap(), [std::f32::consts::FRAC_1_SQRT_2]);
        assert_eq!(Mode::ClampedMax(2).count(4), Ok(2));
        assert_eq!(Mode::Max.count(0), Ok(1));
    }
    #[test]
    fn ramps_and_equal_times() {
        let mut x = p();
        for (t, k) in [
            (0.0, Set(2.0)),
            (0.0, Set(1.0)),
            (2.0, Linear(3.0)),
            (4.0, Exponential(12.0)),
            (5.0, Exponential(-2.0)),
        ] {
            x.schedule(0.0, t, k, &mut b()).unwrap()
        }
        for (t, want) in [(1.0, 2.0), (3.0, 6.0), (4.5, 12.0), (5.0, -2.0)] {
            assert_eq!(x.value(t, &mut b()), Ok(want))
        }
        x.cancel(0.0, 1.0, true, &mut b()).unwrap();
        assert_eq!(x.value(0.5, &mut b()), Ok(1.5));
        assert_eq!(x.value(3.0, &mut b()), Ok(2.0))
    }
    #[test]
    fn targets_and_quantum_rates() {
        let mut x = p();
        x.schedule(
            0.0,
            0.0,
            Target {
                value: 0.0,
                tau: 1.0,
            },
            &mut b(),
        )
        .unwrap();
        assert_eq!(x.value(1.0, &mut b()), Ok((-1.0f32).exp()));
        x.schedule(1.0, 2.0, Linear(1.0), &mut b()).unwrap();
        assert!((x.value(1.5, &mut b()).unwrap() - 0.6839397).abs() < 1e-6);
        let mut input = [0.0; 128];
        input[1] = 100.0;
        input[2] = f32::NAN;
        let block = x.render(0, 48000.0, &input, &mut b()).unwrap();
        assert_eq!(block[1], 2.0);
        assert_eq!(block[2], 1.0);
        x.rate = Rate::Control;
        assert_eq!(x.render(0, 48000.0, &input, &mut b()).unwrap(), [1.0; 128]);
    }
    #[test]
    fn curve_overlap_hold_and_remove() {
        let mut x = p();
        let curve = || Curve {
            values: vec![0.0, 2.0, 0.0],
            duration: 2.0,
        };
        x.schedule(0.0, 1.0, curve(), &mut b()).unwrap();
        for t in [1.0, 2.9] {
            assert_eq!(x.schedule(0.0, t, Set(0.0), &mut b()), Err(Error::Overlap))
        }
        assert_eq!(x.schedule(0.0, 0.0, curve(), &mut b()), Err(Error::Overlap));
        x.schedule(0.0, 3.0, Set(3.0), &mut b()).unwrap();
        x.cancel(0.0, 1.75, true, &mut b()).unwrap();
        assert_eq!(x.value(1.5, &mut b()), Ok(1.0));
        assert_eq!(x.value(4.0, &mut b()), Ok(1.5));
        x.cancel(0.0, 1.5, false, &mut b()).unwrap();
        assert_eq!(x.value(1.25, &mut b()), Ok(1.0))
    }
    #[test]
    fn malformed_and_limits() {
        assert_eq!(Buffer::new(0, 1, 1.0, &mut b()), Err(Error::Channels));
        assert_eq!(Buffer::new(1, 0, 1.0, &mut b()), Err(Error::Length));
        assert_eq!(Buffer::new(2, usize::MAX, 1.0, &mut b()), Err(Error::Limit));
        let mut x = p();
        assert_eq!(
            x.schedule(0.0, 1.0, Exponential(0.0), &mut b()),
            Err(Error::Range)
        );
        assert_eq!(
            x.schedule(
                0.0,
                1.0,
                Curve {
                    values: vec![],
                    duration: 1.0
                },
                &mut b()
            ),
            Err(Error::Length)
        );
        assert_eq!(
            x.value(
                0.0,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
