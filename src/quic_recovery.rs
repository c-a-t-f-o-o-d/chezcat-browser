//! QUIC recovery and NewReno. Timestamps, granularity and delays are microseconds.
#![allow(dead_code)]
use crate::quic::{Frame, MAX};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Space {
    Initial,
    Handshake,
    Application,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Ack,
    Limit,
    Cancelled,
    Time,
    Exhausted,
    Window,
    Config,
}
pub type Result<T> = std::result::Result<T, Error>;
fn poll(c: &dyn Fn() -> bool) -> Result<()> {
    if c() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
#[derive(Clone, Default)]
pub struct Received {
    ranges: BTreeMap<u64, u64>,
    largest_at: u64,
    eliciting: usize,
    deadline: Option<u64>,
}
impl Received {
    pub fn record(
        &mut self,
        space: Space,
        n: u64,
        at: u64,
        eliciting: bool,
        max_delay: u64,
        limit: usize,
        c: &dyn Fn() -> bool,
    ) -> Result<bool> {
        poll(c)?;
        if n > MAX {
            return Err(Error::Exhausted);
        }
        let left = self.ranges.range(..=n).next_back().map(|(&a, &b)| (a, b));
        if left.is_some_and(|(_, end)| end >= n) {
            return Ok(false);
        }
        let last = self.ranges.last_key_value().map(|(_, v)| *v);
        let start = left
            .filter(|&(_, end)| end + 1 == n)
            .map_or(n, |(start, _)| start);
        let end = self.ranges.get(&(n + 1)).copied().unwrap_or(n);
        let count = self.ranges.len() + 1 - usize::from(start != n) - usize::from(end != n);
        if count > limit {
            return Err(Error::Limit);
        }
        if last.is_none_or(|v| n > v) {
            self.largest_at = at
        }
        self.ranges.remove(&(n + 1));
        self.ranges.insert(start, end);
        if eliciting {
            self.eliciting = self.eliciting.saturating_add(1);
            let gap = last.map_or(n != 0, |v| v + 1 != n);
            let when = if gap || space != Space::Application || self.eliciting >= 2 {
                at
            } else {
                at.saturating_add(max_delay)
            };
            self.deadline = Some(self.deadline.map_or(when, |d| d.min(when)))
        }
        Ok(true)
    }
    pub fn due(&self, now: u64) -> bool {
        self.deadline.is_some_and(|d| now >= d)
    }
    pub fn ack(
        &mut self,
        now: u64,
        exponent: u8,
        limit: usize,
        c: &dyn Fn() -> bool,
    ) -> Result<Frame<'static>> {
        poll(c)?;
        if self.ranges.is_empty() {
            return Err(Error::Ack);
        }
        if exponent > 20 {
            return Err(Error::Config);
        }
        if self.ranges.len() > limit {
            return Err(Error::Limit);
        }
        let delay = now.checked_sub(self.largest_at).ok_or(Error::Time)? >> exponent;
        if delay > MAX {
            return Err(Error::Ack);
        }
        let mut ranges = vec![];
        for (&lo, &hi) in self.ranges.iter().rev() {
            poll(c)?;
            ranges.push((lo, hi))
        }
        self.eliciting = 0;
        self.deadline = None;
        Ok(Frame::Ack {
            delay,
            ranges,
            ecn: None,
        })
    }
    pub fn forget_through(&mut self, n: u64) {
        if n >= MAX {
            self.ranges.clear()
        } else {
            let tail = self.ranges.range(..=n).next_back().map(|(_, v)| *v);
            self.ranges = self.ranges.split_off(&(n + 1));
            if let Some(end) = tail.filter(|v| *v > n) {
                self.ranges.insert(n + 1, end);
            }
        }
        if self.ranges.is_empty() {
            self.eliciting = 0;
            self.deadline = None
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Rtt {
    pub latest: u64,
    pub smoothed: u64,
    pub variance: u64,
    pub minimum: u64,
    first: Option<u64>,
}
fn weighted(a: u64, b: u64, n: u64) -> u64 {
    ((a as u128 * (n - 1) as u128 + b as u128) / n as u128) as u64
}
impl Rtt {
    fn initial() -> Self {
        Self {
            latest: 0,
            smoothed: 333000,
            variance: 166500,
            minimum: u64::MAX,
            first: None,
        }
    }
    fn sample(&mut self, at: u64, latest: u64, delay: u64) {
        self.latest = latest;
        if self.first.is_none() {
            self.first = Some(at);
            self.minimum = latest;
            self.smoothed = latest;
            self.variance = latest / 2;
            return;
        }
        self.minimum = self.minimum.min(latest);
        let adjusted = if latest - self.minimum >= delay {
            latest - delay
        } else {
            latest
        };
        self.smoothed = weighted(self.smoothed, adjusted, 8);
        self.variance = weighted(self.variance, self.smoothed.abs_diff(adjusted), 4)
    }
    fn loss_delay(self) -> u64 {
        let n = self.smoothed.max(self.latest);
        n.saturating_add(n.div_ceil(8)).max(1000)
    }
    fn base(self, delay: u64) -> u64 {
        self.smoothed
            .saturating_add(self.variance.saturating_mul(4).max(1000))
            .saturating_add(delay)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Congestion {
    pub window: u64,
    pub threshold: u64,
    pub flight: u64,
    mtu: u64,
    recovery: Option<u64>,
    credit: u64,
}
impl Congestion {
    fn new(mtu: u64) -> Result<Self> {
        if !(1200..=65527).contains(&mtu) {
            return Err(Error::Config);
        }
        Ok(Self {
            window: (10 * mtu).min(14720.max(2 * mtu)),
            threshold: u64::MAX,
            flight: 0,
            mtu,
            recovery: None,
            credit: 0,
        })
    }
    fn event(&mut self, sent: u64, now: u64) {
        if self.recovery.is_none_or(|start| sent > start) {
            self.recovery = Some(now);
            self.window = (self.window / 2).max(2 * self.mtu);
            self.threshold = self.window;
            self.credit = 0;
        }
    }
    fn delivered(&mut self, p: Packet) {
        if !p.flight || p.limited || self.recovery.is_some_and(|start| p.at <= start) {
            return;
        }
        if self.window < self.threshold {
            self.window = self.window.saturating_add(p.size)
        } else {
            let n = self.credit as u128 + (p.size as u128 * self.mtu as u128);
            self.credit = (n % self.window as u128) as u64;
            self.window = self.window.saturating_add((n / self.window as u128) as u64)
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Outstanding,
    Acknowledged,
    Lost,
}
#[derive(Clone, Copy)]
struct Packet {
    space: Space,
    n: u64,
    at: u64,
    size: u64,
    flight: bool,
    eliciting: bool,
    limited: bool,
    status: Status,
}
#[derive(Clone, Copy)]
pub struct Sent {
    pub at: u64,
    pub bytes: u64,
    pub eliciting: bool,
    pub padding: bool,
    pub limited: bool,
    pub probe: bool,
}
#[derive(Default, Debug)]
pub struct Outcome {
    pub acked: Vec<u64>,
    pub lost: Vec<u64>,
    pub persistent: bool,
}
pub struct Recovery {
    pub rtt: Rtt,
    cc: Congestion,
    packets: Vec<Packet>,
    limit: usize,
    next: [u64; 3],
    largest: [Option<u64>; 3],
    backoff: u32,
    pub confirmed: bool,
    pub address_validated: bool,
    pub max_ack_delay: u64,
    exponent: u8,
    last_time: u64,
}
impl Recovery {
    pub fn new(mtu: u64, limit: usize, max_ack_delay: u64, exponent: u8) -> Result<Self> {
        if exponent > 20 || max_ack_delay >= 16384000 {
            return Err(Error::Config);
        }
        Ok(Self {
            cc: Congestion::new(mtu)?,
            rtt: Rtt::initial(),
            packets: vec![],
            limit,
            next: [0; 3],
            largest: [None; 3],
            backoff: 0,
            confirmed: false,
            address_validated: false,
            max_ack_delay,
            exponent,
            last_time: 0,
        })
    }
    pub fn congestion(&self) -> Congestion {
        self.cc
    }
    pub fn sent(&mut self, space: Space, s: Sent, c: &dyn Fn() -> bool) -> Result<u64> {
        poll(c)?;
        if s.at < self.last_time {
            return Err(Error::Time);
        }
        if s.bytes == 0 || s.bytes > self.cc.mtu {
            return Err(Error::Config);
        }
        let n = self.next[space as usize];
        if n > MAX {
            return Err(Error::Exhausted);
        }
        let flight = s.eliciting || s.padding;
        let total = self
            .cc
            .flight
            .checked_add(if flight { s.bytes } else { 0 })
            .ok_or(Error::Window)?;
        if flight && !s.probe && total > self.cc.window {
            return Err(Error::Window);
        }
        if self.packets.len() >= self.limit {
            let Some(i) = self
                .packets
                .iter()
                .position(|p| p.status != Status::Outstanding)
            else {
                return Err(Error::Limit);
            };
            // Remove a settled prefix only. Preserve intervening acknowledgements.
            if i != 0 {
                return Err(Error::Limit);
            }
            self.packets.remove(0);
        }
        self.next[space as usize] += 1;
        self.last_time = s.at;
        self.cc.flight = total;
        self.packets.push(Packet {
            space,
            n,
            at: s.at,
            size: s.bytes,
            flight,
            eliciting: s.eliciting,
            limited: s.limited,
            status: Status::Outstanding,
        });
        Ok(n)
    }
    pub fn acknowledge(
        &mut self,
        space: Space,
        frame: &Frame<'_>,
        at: u64,
        max_ranges: usize,
        c: &dyn Fn() -> bool,
    ) -> Result<Outcome> {
        poll(c)?;
        if at < self.last_time {
            return Err(Error::Time);
        }
        let Frame::Ack { delay, ranges, .. } = frame else {
            return Err(Error::Ack);
        };
        if ranges.len() > max_ranges {
            return Err(Error::Limit);
        }
        let index = space as usize;
        let largest = ranges.first().ok_or(Error::Ack)?.1;
        let mut boundary = None;
        for &(lo, hi) in ranges {
            poll(c)?;
            if lo > hi || hi >= self.next[index] || boundary.is_some_and(|prev| hi + 1 >= prev) {
                return Err(Error::Ack);
            }
            boundary = Some(lo)
        }
        let delay = if space == Space::Application {
            delay.checked_mul(1 << self.exponent).ok_or(Error::Ack)?
        } else {
            0
        };
        let mut ids = vec![];
        let mut eliciting = false;
        let mut sample = None;
        for (i, p) in self.packets.iter().enumerate() {
            poll(c)?;
            if p.space != space || p.status == Status::Acknowledged {
                continue;
            }
            let r = ranges.partition_point(|&(low, _)| low > p.n);
            if ranges.get(r).is_some_and(|&(_, high)| p.n <= high) {
                ids.push(i);
                eliciting |= p.eliciting;
                if p.n == largest {
                    sample = Some(at - p.at)
                }
            }
        }
        let mut result = Outcome::default();
        if ids.is_empty() {
            return Ok(result);
        }
        self.last_time = at;
        if eliciting {
            if let Some(latest) = sample {
                self.rtt.sample(
                    at,
                    latest,
                    if self.confirmed {
                        delay.min(self.max_ack_delay)
                    } else {
                        delay
                    },
                )
            }
            if self.address_validated || self.confirmed {
                self.backoff = 0
            }
        }
        self.largest[index] = Some(self.largest[index].unwrap_or(0).max(largest));
        let mut newly = vec![];
        for i in ids {
            let p = &mut self.packets[i];
            result.acked.push(p.n);
            if p.status == Status::Outstanding && p.flight {
                self.cc.flight -= p.size;
                newly.push(*p)
            }
            p.status = Status::Acknowledged;
        }
        self.detect(space, at, &mut result);
        for p in newly {
            self.cc.delivered(p)
        }
        Ok(result)
    }
    fn detect(&mut self, space: Space, at: u64, out: &mut Outcome) {
        let Some(high) = self.largest[space as usize] else {
            return;
        };
        let mut last = None;
        for p in &mut self.packets {
            if p.space == space
                && p.n < high
                && p.status == Status::Outstanding
                && (high - p.n >= 3 || at - p.at >= self.rtt.loss_delay())
            {
                p.status = Status::Lost;
                out.lost.push(p.n);
                if p.flight {
                    self.cc.flight -= p.size;
                    last = Some(p.at)
                }
            }
        }
        let Some(sent) = last else { return };
        self.cc.event(sent, at);
        let Some(first_sample) = self.rtt.first else {
            return;
        };
        let interval = self.rtt.base(self.max_ack_delay).saturating_mul(3);
        let mut start = None;
        for p in &self.packets {
            if p.status != Status::Lost {
                start = None;
                continue;
            }
            if !p.eliciting || p.at <= first_sample {
                continue;
            }
            let from = *start.get_or_insert(p.at);
            if p.at - from > interval {
                out.persistent = true;
                self.cc.window = 2 * self.cc.mtu;
                self.cc.credit = 0;
                self.rtt.first = None;
                break;
            }
        }
    }
    pub fn loss_timer(&self) -> Option<(u64, Space)> {
        self.packets
            .iter()
            .filter(|p| {
                p.status == Status::Outstanding
                    && self.largest[p.space as usize].is_some_and(|v| v > p.n)
            })
            .map(|p| (p.at.saturating_add(self.rtt.loss_delay()), p.space))
            .min()
    }
    pub fn timeout_loss(&mut self, at: u64, c: &dyn Fn() -> bool) -> Result<Outcome> {
        poll(c)?;
        if at < self.last_time {
            return Err(Error::Time);
        }
        let mut out = Outcome::default();
        if let Some((when, space)) = self.loss_timer() {
            if at >= when {
                self.last_time = at;
                self.detect(space, at, &mut out)
            }
        }
        Ok(out)
    }
    pub fn pto(&self, s: Space) -> u64 {
        let delay = if self.confirmed && s == Space::Application {
            self.max_ack_delay
        } else {
            0
        };
        self.rtt
            .base(delay)
            .saturating_mul(1u64.checked_shl(self.backoff).unwrap_or(u64::MAX))
    }
    pub fn probe_timer(&self, now: u64, has_handshake_keys: bool) -> Option<(u64, Space)> {
        if self.loss_timer().is_some() {
            return None;
        }
        if self.cc.flight == 0 {
            if self.address_validated || self.confirmed {
                return None;
            }
            let s = if has_handshake_keys {
                Space::Handshake
            } else {
                Space::Initial
            };
            return Some((now.saturating_add(self.pto(s)), s));
        }
        [Space::Initial, Space::Handshake, Space::Application]
            .into_iter()
            .filter(|&s| s != Space::Application || self.confirmed)
            .filter_map(|s| {
                self.packets
                    .iter()
                    .rev()
                    .find(|p| p.space == s && p.eliciting && p.status == Status::Outstanding)
                    .map(|p| (p.at.saturating_add(self.pto(s)), s))
            })
            .min()
    }
    pub fn probe_sent(&mut self) {
        self.backoff = self.backoff.saturating_add(1)
    }
    pub fn discard(&mut self, s: Space) {
        self.packets.retain(|p| p.space != s);
        self.cc.flight = self
            .packets
            .iter()
            .filter(|p| p.flight && p.status == Status::Outstanding)
            .map(|p| p.size)
            .sum();
        self.backoff = 0;
        self.largest[s as usize] = None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Space::*;
    const GO: &dyn Fn() -> bool = &|| false;
    fn r() -> Recovery {
        Recovery::new(1200, 30, 25000, 3).unwrap()
    }
    fn sent(at: u64) -> Sent {
        Sent {
            at,
            bytes: 1200,
            eliciting: true,
            padding: false,
            limited: false,
            probe: false,
        }
    }
    fn ack(n: u64) -> Frame<'static> {
        Frame::Ack {
            ranges: vec![(n, n)],
            delay: 0,
            ecn: None,
        }
    }
    #[test]
    fn ack_ranges_and_wire() {
        let mut a = Received::default();
        for i in [0, 1, 4, 6, 5, 2] {
            assert!(a.record(Application, i, 10, true, 25, 3, GO).unwrap())
        }
        assert!(!a.record(Application, 2, 11, true, 25, 3, GO).unwrap());
        assert!(a.due(11));
        assert_eq!(a.ack(18, 3, 1, GO), Err(Error::Limit));
        let f = a.ack(18, 3, 2, GO).unwrap();
        assert_eq!(
            f,
            Frame::Ack {
                ranges: vec![(4, 6), (0, 2)],
                delay: 1,
                ecn: None
            }
        );
        let l = crate::quic::Limits {
            bytes: 64,
            items: 8,
            datagram: 0,
        };
        let data = crate::quic::write_frames(&[f.clone()], l, GO).unwrap();
        assert_eq!(crate::quic::frames(&data, l, GO).unwrap(), [f]);
        a.record(Application, 3, 19, true, 25, 2, GO).unwrap();
        assert_eq!(a.ranges.len(), 1)
    }
    #[test]
    fn spaces_rtt_and_delay() {
        let mut x = r();
        x.confirmed = true;
        for s in [Initial, Handshake, Application] {
            assert_eq!(x.sent(s, sent(0), GO), Ok(0))
        }
        x.acknowledge(Application, &ack(0), 100000, 2, GO).unwrap();
        assert_eq!(x.rtt.smoothed, 100000);
        assert_eq!(x.cc.window, 13200);
        assert_eq!(x.cc.flight, 2400);
        x.sent(Application, sent(100000), GO).unwrap();
        let f = Frame::Ack {
            ranges: vec![(1, 1)],
            delay: 5000,
            ecn: None,
        };
        x.acknowledge(Application, &f, 233000, 2, GO).unwrap();
        assert_eq!(x.rtt.smoothed, 101000);
        assert_eq!(x.rtt.variance, 39250);
        x.discard(Handshake);
        assert_eq!(x.cc.flight, 1200)
    }
    #[test]
    fn threshold_timers_and_recovery() {
        let mut x = r();
        for i in 0..4 {
            x.sent(Initial, sent(i * 1000), GO).unwrap();
        }
        assert_eq!(
            x.acknowledge(Initial, &ack(3), 103000, 3, GO).unwrap().lost,
            [0]
        );
        assert_eq!(x.cc.window, 6000);
        assert_eq!(x.loss_timer(), Some((113500, Initial)));
        assert_eq!(x.timeout_loss(114500, GO).unwrap().lost, [1, 2]);
        assert_eq!(x.cc.window, 6000);
        x.sent(Initial, sent(120000), GO).unwrap();
        x.acknowledge(Initial, &ack(4), 220000, 1, GO).unwrap();
        assert_eq!(x.cc.window, 6240)
    }
    #[test]
    fn persistent_loss_after_first_sample() {
        let mut x = r();
        x.sent(Initial, sent(0), GO).unwrap();
        x.acknowledge(Initial, &ack(0), 1000, 1, GO).unwrap();
        for t in [2000, 200000, 300000] {
            x.sent(Initial, sent(t), GO).unwrap();
        }
        assert!(
            x.acknowledge(Initial, &ack(3), 301000, 2, GO)
                .unwrap()
                .persistent
        );
        assert_eq!(x.cc.window, 2400)
    }
    #[test]
    fn backoff_errors_and_limits() {
        let mut x = r();
        assert_eq!(x.pto(Initial), 999000);
        x.probe_sent();
        assert_eq!(x.pto(Handshake), 1998000);
        assert!(matches!(
            x.acknowledge(Initial, &ack(0), 1, 1, GO),
            Err(Error::Ack)
        ));
        assert_eq!(x.sent(Initial, sent(1), &|| true), Err(Error::Cancelled));
        for _ in 0..10 {
            x.sent(Initial, sent(10), GO).unwrap();
        }
        assert_eq!(x.sent(Initial, sent(10), GO), Err(Error::Window));
        assert_eq!(x.sent(Initial, sent(9), GO), Err(Error::Time));
        assert!(matches!(Recovery::new(1, 1, 1, 0), Err(Error::Config)));
        x.next[0] = MAX + 1;
        assert_eq!(x.sent(Initial, sent(11), GO), Err(Error::Exhausted))
    }
}
