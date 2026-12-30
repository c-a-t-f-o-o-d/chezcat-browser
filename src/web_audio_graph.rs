//! Offline planar rendering. A long delay reads its previous samples before
//! processing the graph and accepts the current input after all producers run.
#![allow(dead_code)]
use crate::web_audio::*;
use crate::web_audio_filters::{Analyser, Compressor, Convolver, Dynamics, Iir, Shaper};
use crate::web_audio_sources::{self as sources, BufferSource, Oscillator, Schedule};
use std::collections::{BTreeSet, VecDeque};

pub type Id = usize;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Edge {
    pub from: Id,
    pub output: usize,
    pub to: Id,
    pub input: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tail {
    Frames(usize),
    Unbounded,
}
pub struct Line {
    data: Buffer,
    at: usize,
    variable: Option<Box<Variable>>,
}
struct Variable {
    seconds: Param,
    frames: [f64; QUANTUM],
}
impl Line {
    pub fn new(channels: usize, frames: usize, sr: f64, b: &mut Budget<'_>) -> Result<Self> {
        Ok(Self {
            data: Buffer::new(channels, frames, sr, b)?,
            at: 0,
            variable: None,
        })
    }
    /// The ring length is the caller's maximum delay in frames.
    pub fn automate(&mut self, seconds: Param) {
        self.variable = Some(Box::new(Variable {
            seconds,
            frames: [self.data.frames() as f64; QUANTUM],
        }));
    }
    fn prepare(&mut self, frame: u64, b: &mut Budget<'_>) -> Result<()> {
        if let Some(v) = &mut self.variable {
            let sr = self.data.rate();
            let times = v.seconds.render(frame, sr, &[0.0; QUANTUM], b)?;
            for (d, t) in v.frames.iter_mut().zip(times) {
                *d = (t as f64 * sr).clamp(0.0, self.data.frames() as f64);
            }
        }
        Ok(())
    }
    fn breaker(&self) -> bool {
        self.data.frames() >= QUANTUM
            && self
                .variable
                .as_ref()
                .is_none_or(|v| v.frames.iter().all(|&f| f >= QUANTUM as f64))
    }
    fn sample(ring: &[f32], k: usize, current: f32, delay: f64) -> f32 {
        let n = ring.len();
        let whole = (delay as usize).min(n);
        let index = (k + n - whole) % n;
        let a = if whole == 0 { current } else { ring[index] };
        let f = delay.fract();
        if f == 0.0 {
            return a;
        }
        let older = ring[(index + n - 1) % n];
        (a as f64 * (1.0 - f) + older as f64 * f) as f32
    }
    fn read(&self, b: &mut Budget<'_>) -> Result<Buffer> {
        let mut out = Buffer::new(self.data.channels(), QUANTUM, self.data.rate(), b)?;
        for ch in 0..self.data.channels() {
            b.spend(QUANTUM)?;
            let ring = self.data.channel(ch)?;
            for (i, dst) in out.channel_mut(ch)?.iter_mut().enumerate() {
                let k = (self.at + i) % ring.len();
                *dst = match &self.variable {
                    None => ring[k],
                    Some(v) => Self::sample(ring, k, 0.0, v.frames[i]),
                }
            }
        }
        Ok(out)
    }
    fn write(
        &mut self,
        input: &Buffer,
        mut delayed: Option<&mut Buffer>,
        b: &mut Budget<'_>,
    ) -> Result<()> {
        if self.data.channels() != input.channels()
            || self.data.rate() != input.rate()
            || input.frames() != QUANTUM
        {
            return Err(Error::Channels);
        }
        for ch in 0..input.channels() {
            b.spend(QUANTUM)?;
            let ring = self.data.channel_mut(ch)?;
            for (i, &sample) in input.channel(ch)?.iter().enumerate() {
                let k = (self.at + i) % ring.len();
                if let Some(y) = &mut delayed {
                    y.channel_mut(ch)?[i] = match &self.variable {
                        None => ring[k],
                        Some(v) => Self::sample(ring, k, sample, v.frames[i]),
                    }
                }
                ring[k] = sample
            }
        }
        self.at = (self.at + QUANTUM) % self.data.frames();
        Ok(())
    }
}
pub enum Node {
    Constant(Schedule, Param),
    Oscillator(Oscillator, Param, Param),
    Source(BufferSource, Param, Param),
    Gain(Param),
    Pan(Param),
    Delay(Line),
    Filter(Vec<Iir>),
    Shaper(Vec<Shaper>),
    Compressor(Compressor, Dynamics),
    Convolver(Convolver),
    Analyser(Analyser),
    Splitter(usize),
    Merger(usize),
    Pass,
}
impl Node {
    fn ports(&self) -> (usize, usize) {
        match self {
            Self::Constant(..) | Self::Oscillator(..) | Self::Source(..) => (0, 1),
            Self::Splitter(n) => (1, *n),
            Self::Merger(n) => (*n, 1),
            _ => (1, 1),
        }
    }
    fn breaker(&self) -> bool {
        matches!(self,Self::Delay(line)if line.breaker())
    }
    fn tail(&self, rate: f64) -> Tail {
        match self {
            Self::Delay(line) => Tail::Frames(line.data.frames()),
            Self::Convolver(c) => Tail::Frames(c.tail()),
            Self::Filter(_) => Tail::Unbounded,
            Self::Compressor(..) => Tail::Frames((0.006 * rate).ceil() as usize),
            Self::Shaper(_) => Tail::Frames(1),
            _ => Tail::Frames(0),
        }
    }
    fn process(
        &mut self,
        mut inputs: Vec<Buffer>,
        frame: u64,
        sr: f64,
        b: &mut Budget<'_>,
    ) -> Result<Vec<Buffer>> {
        let values = |p: &Param, b: &mut Budget<'_>| p.render(frame, sr, &[0.0; QUANTUM], b);
        let output = match self {
            Self::Constant(s, p) => s.constant(frame, sr, &values(p, b)?, b)?,
            Self::Oscillator(o, f, d) => o.render(frame, sr, &values(f, b)?, &values(d, b)?, b)?,
            Self::Source(s, r, d) => s.render(
                frame,
                sr,
                r.value(frame as f64 / sr, b)?,
                d.value(frame as f64 / sr, b)?,
                b,
            )?,
            Self::Merger(_) => sources::merge(&inputs.iter().map(Some).collect::<Vec<_>>(), sr, b)?,
            Self::Delay(line) if line.breaker() => line.read(b)?,
            node => {
                let mut x = inputs.pop().ok_or(Error::Connection)?;
                match node {
                    Self::Pass => x,
                    Self::Gain(g) => sources::gain(&x, &values(g, b)?, b)?,
                    Self::Pan(p) => sources::panner(&x, &values(p, b)?, b)?,
                    Self::Splitter(n) => return sources::split(&x, *n, b),
                    Self::Delay(d) => {
                        let mut y = Buffer::new(x.channels(), QUANTUM, sr, b)?;
                        d.write(&x, Some(&mut y), b)?;
                        y
                    }
                    Self::Compressor(c, d) => c.process(&x, *d, b)?,
                    Self::Convolver(c) => c.process(&x, b)?,
                    Self::Analyser(a) => {
                        a.push(&x, b)?;
                        x
                    }
                    Self::Filter(filters) => {
                        if filters.len() != x.channels() {
                            return Err(Error::Channels);
                        }
                        for (i, f) in filters.iter_mut().enumerate() {
                            let mut temp = [0.0; QUANTUM];
                            f.process(x.channel(i)?, &mut temp, b)?;
                            x.copy_to(i, 0, &temp)?;
                        }
                        x
                    }
                    Self::Shaper(shapers) => {
                        if shapers.len() != x.channels() {
                            return Err(Error::Channels);
                        }
                        for (i, f) in shapers.iter_mut().enumerate() {
                            f.process(x.channel_mut(i)?, b)?
                        }
                        x
                    }
                    _ => return Err(Error::Connection),
                }
            }
        };
        Ok(vec![output])
    }
}
struct Vertex {
    node: Node,
    mode: Mode,
    layout: Interpretation,
}
#[derive(Clone, Copy)]
pub struct Limits {
    pub nodes: usize,
    pub edges: usize,
    pub channels: usize,
    pub suspensions: usize,
}
pub struct Graph {
    nodes: Vec<Vertex>,
    edges: BTreeSet<Edge>,
    limits: Limits,
    sr: f64,
}
struct Plan {
    order: Vec<Id>,
    mute: Vec<bool>,
    incoming: Vec<Vec<Edge>>,
    breakers: Vec<Id>,
}
impl Graph {
    pub fn new(sr: f64, limits: Limits) -> Result<Self> {
        sample_rate(sr)?;
        Ok(Self {
            sr,
            limits,
            nodes: vec![],
            edges: BTreeSet::new(),
        })
    }
    pub fn add(&mut self, node: Node, mode: Mode, layout: Interpretation) -> Result<Id> {
        if self.nodes.len() >= self.limits.nodes {
            return Err(Error::Limit);
        }
        self.validate(&node, mode)?;
        let id = self.nodes.len();
        self.nodes.push(Vertex { node, mode, layout });
        Ok(id)
    }
    fn validate(&self, node: &Node, mode: Mode) -> Result<()> {
        let (inputs, outputs) = node.ports();
        if inputs.max(outputs) > self.limits.channels
            || outputs == 0
            || matches!(node, Node::Merger(0))
            || mode.count(1)? > self.limits.channels
        {
            return Err(Error::Channels);
        }
        if let Node::Delay(line) = node {
            if line.data.channels() > self.limits.channels || line.data.rate() != self.sr {
                return Err(Error::Channels);
            }
        }
        Ok(())
    }
    pub fn node(&mut self, id: Id) -> Option<&mut Node> {
        self.nodes.get_mut(id).map(|v| &mut v.node)
    }
    pub fn connect(&mut self, e: Edge) -> Result<bool> {
        if self
            .nodes
            .get(e.from)
            .is_none_or(|v| v.node.ports().1 <= e.output)
            || self
                .nodes
                .get(e.to)
                .is_none_or(|v| v.node.ports().0 <= e.input)
        {
            return Err(Error::Connection);
        }
        if self.edges.contains(&e) {
            return Ok(false);
        }
        if self.edges.len() >= self.limits.edges {
            return Err(Error::Limit);
        }
        Ok(self.edges.insert(e))
    }
    pub fn disconnect(&mut self, e: Edge) -> bool {
        self.edges.remove(&e)
    }
    /// Find the strongly connected components with two iterative graph walks.
    fn plan(&self, b: &mut Budget<'_>) -> Result<Plan> {
        let n = self.nodes.len();
        b.spend(n)?;
        for v in &self.nodes {
            self.validate(&v.node, v.mode)?;
        }
        let mut forward = vec![vec![]; n];
        let mut reverse = vec![vec![]; n];
        let mut incoming = vec![vec![]; n];
        let breakers = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.node.breaker().then_some(i))
            .collect();
        for &e in &self.edges {
            b.spend(1)?;
            if self.nodes[e.from].node.ports().1 <= e.output
                || self.nodes[e.to].node.ports().0 <= e.input
            {
                return Err(Error::Connection);
            }
            incoming[e.to].push(e);
            if !self.nodes[e.to].node.breaker() {
                forward[e.from].push(e.to);
                reverse[e.to].push(e.from)
            }
        }
        let mut seen = vec![false; n];
        let mut finish = vec![];
        for root in 0..n {
            let mut stack = vec![(root, false)];
            while let Some((id, done)) = stack.pop() {
                b.spend(1)?;
                if done {
                    finish.push(id);
                    continue;
                }
                if seen[id] {
                    continue;
                }
                seen[id] = true;
                stack.push((id, true));
                for &next in &forward[id] {
                    if !seen[next] {
                        stack.push((next, false))
                    }
                }
            }
        }
        seen.fill(false);
        let mut mute = vec![false; n];
        while let Some(root) = finish.pop() {
            if seen[root] {
                continue;
            }
            let mut component = vec![];
            let mut stack = vec![root];
            while let Some(id) = stack.pop() {
                b.spend(1)?;
                if seen[id] {
                    continue;
                }
                seen[id] = true;
                component.push(id);
                stack.extend(reverse[id].iter().copied());
            }
            if component.len() > 1 || forward[root].contains(&root) {
                for i in component {
                    mute[i] = true
                }
            }
        }
        let mut degree: Vec<_> = reverse
            .iter()
            .enumerate()
            .map(|(i, v)| {
                if mute[i] {
                    0
                } else {
                    v.iter().filter(|&&src| !mute[src]).count()
                }
            })
            .collect();
        let mut queue: VecDeque<_> = (0..n).filter(|&i| degree[i] == 0).collect();
        let mut order = vec![];
        while let Some(id) = queue.pop_front() {
            b.spend(1)?;
            order.push(id);
            if mute[id] {
                continue;
            }
            for &next in &forward[id] {
                if !mute[next] {
                    degree[next] -= 1;
                    if degree[next] == 0 {
                        queue.push_back(next)
                    }
                }
            }
        }
        if order.len() != n {
            return Err(Error::State);
        }
        Ok(Plan {
            order,
            mute,
            incoming,
            breakers,
        })
    }
    /// Acyclic longest tail. Feedback and recursive filters have no fixed bound.
    pub fn tail(&self, destination: Id, b: &mut Budget<'_>) -> Result<Tail> {
        if destination >= self.nodes.len() {
            return Err(Error::Connection);
        }
        let plan = self.plan(b)?;
        let n = self.nodes.len();
        let mut state = vec![0u8; n];
        let mut lengths = vec![0usize; n];
        let mut stack = vec![(destination, false)];
        while let Some((id, done)) = stack.pop() {
            b.spend(1)?;
            if plan.mute[id] || state[id] == 2 {
                continue;
            }
            if done {
                let Tail::Frames(own) = self.nodes[id].node.tail(self.sr) else {
                    return Ok(Tail::Unbounded);
                };
                let prev = plan.incoming[id]
                    .iter()
                    .map(|e| lengths[e.from])
                    .max()
                    .unwrap_or(0);
                lengths[id] = own.checked_add(prev).ok_or(Error::Limit)?;
                state[id] = 2;
            } else {
                if state[id] == 1 {
                    return Ok(Tail::Unbounded);
                }
                state[id] = 1;
                stack.push((id, true));
                for e in &plan.incoming[id] {
                    stack.push((e.from, false))
                }
            }
        }
        Ok(Tail::Frames(lengths[destination]))
    }
    fn inputs(
        &self,
        id: Id,
        plan: &Plan,
        outputs: &[Vec<Buffer>],
        b: &mut Budget<'_>,
    ) -> Result<Vec<Buffer>> {
        let v = &self.nodes[id];
        let mut inputs = vec![];
        let count = v.node.ports().0;
        if count > self.limits.channels {
            return Err(Error::Channels);
        }
        for port in 0..count {
            let mut list = vec![];
            let mut largest = 1;
            for e in &plan.incoming[id] {
                b.spend(1)?;
                if e.input == port && !plan.mute[e.from] {
                    let source = outputs[e.from].get(e.output).ok_or(Error::Connection)?;
                    largest = largest.max(source.channels());
                    list.push(source)
                }
            }
            let channels = match &v.node {
                Node::Merger(_) => 1,
                Node::Splitter(n) => *n,
                Node::Delay(line) => line.data.channels(),
                _ => v.mode.count(largest)?,
            };
            if channels > self.limits.channels {
                return Err(Error::Channels);
            }
            let mut input = Buffer::new(channels, QUANTUM, self.sr, b)?;
            for src in list {
                mix_add(
                    src,
                    &mut input,
                    if matches!(v.node, Node::Splitter(_)) {
                        Interpretation::Discrete
                    } else {
                        v.layout
                    },
                    b,
                )?
            }
            inputs.push(input)
        }
        Ok(inputs)
    }
    fn quantum(
        &mut self,
        plan: &Plan,
        frame: u64,
        destination: Id,
        channels: usize,
        b: &mut Budget<'_>,
    ) -> Result<Buffer> {
        let mut outputs = vec![vec![]; self.nodes.len()];
        for &id in &plan.order {
            b.spend(1)?;
            if plan.mute[id] {
                continue;
            }
            let inputs = if self.nodes[id].node.breaker() {
                vec![]
            } else {
                self.inputs(id, plan, &outputs, b)?
            };
            let result = self.nodes[id].node.process(inputs, frame, self.sr, b)?;
            if result.iter().any(|v| v.channels() > self.limits.channels) {
                return Err(Error::Channels);
            }
            outputs[id] = result;
        }
        for &id in &plan.breakers {
            let input = self
                .inputs(id, plan, &outputs, b)?
                .pop()
                .ok_or(Error::Connection)?;
            if let Node::Delay(line) = &mut self.nodes[id].node {
                line.write(&input, None, b)?
            }
        }
        if plan.mute[destination] {
            return Buffer::new(channels, QUANTUM, self.sr, b);
        }
        let dst = outputs[destination].first().ok_or(Error::Connection)?;
        mix(dst, channels, self.nodes[destination].layout, b)
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Progress {
    Suspended(usize),
    Complete,
}
pub struct Offline {
    graph: Graph,
    result: Buffer,
    position: usize,
    destination: Id,
    pauses: BTreeSet<usize>,
    paused: bool,
    failed: bool,
}
impl Offline {
    pub fn new(
        graph: Graph,
        destination: Id,
        channels: usize,
        length: usize,
        b: &mut Budget<'_>,
    ) -> Result<Self> {
        if destination >= graph.nodes.len() {
            return Err(Error::Connection);
        }
        if channels > graph.limits.channels {
            return Err(Error::Channels);
        }
        let result = Buffer::new(channels, length, graph.sr, b)?;
        Ok(Self {
            graph,
            result,
            position: 0,
            destination,
            pauses: BTreeSet::new(),
            paused: false,
            failed: false,
        })
    }
    pub fn suspend(&mut self, time: f64) -> Result<usize> {
        if !time.is_finite() || time < 0.0 {
            return Err(Error::Range);
        }
        let frame = ((time * self.graph.sr / QUANTUM as f64).ceil() as usize)
            .checked_mul(QUANTUM)
            .ok_or(Error::Range)?;
        if frame >= self.result.frames()
            || frame < self.position
            || self.paused && frame == self.position
            || self.pauses.contains(&frame)
        {
            return Err(Error::State);
        }
        if self.pauses.len() >= self.graph.limits.suspensions {
            return Err(Error::Limit);
        }
        self.pauses.insert(frame);
        Ok(frame)
    }
    pub fn graph_while_suspended(&mut self) -> Result<&mut Graph> {
        if !self.paused {
            return Err(Error::State);
        }
        Ok(&mut self.graph)
    }
    pub fn buffer(&self) -> &Buffer {
        &self.result
    }
    pub fn position(&self) -> usize {
        self.position
    }
    /// A failed in-progress quantum cannot be resumed with half-updated histories.
    pub fn render(&mut self, b: &mut Budget<'_>) -> Result<Progress> {
        if self.failed || self.position >= self.result.frames() {
            return Err(Error::State);
        }
        if self.destination >= self.graph.nodes.len()
            || self.graph.sr != self.result.rate()
            || self.result.channels() > self.graph.limits.channels
        {
            return Err(Error::Connection);
        }
        b.spend(self.graph.nodes.len())?;
        let variable: Vec<_> = self
            .graph
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                matches!(&v.node,Node::Delay(line) if line.variable.is_some()).then_some(i)
            })
            .collect();
        let mut plan = self.graph.plan(b)?;
        self.paused = false;
        while self.position < self.result.frames() {
            b.spend(1)?;
            if self.pauses.remove(&self.position) {
                self.paused = true;
                return Ok(Progress::Suspended(self.position));
            }
            let mut reordered = false;
            for &id in &variable {
                if let Node::Delay(line) = &mut self.graph.nodes[id].node {
                    let before = line.breaker();
                    line.prepare(self.position as u64, b)?;
                    reordered |= line.breaker() != before;
                }
            }
            if reordered {
                plan = self.graph.plan(b)?;
            }
            self.failed = true;
            let block = self.graph.quantum(
                &plan,
                self.position as u64,
                self.destination,
                self.result.channels(),
                b,
            )?;
            let n = (self.result.frames() - self.position).min(QUANTUM);
            for ch in 0..self.result.channels() {
                self.result
                    .copy_to(ch, self.position, &block.channel(ch)?[..n])?;
            }
            self.position += n;
            self.failed = false;
        }
        Ok(Progress::Complete)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 1000000,
            samples: 100000,
            stop: &|| false,
        }
    }
    fn graph() -> Graph {
        Graph::new(
            128.0,
            Limits {
                nodes: 30,
                edges: 50,
                channels: 8,
                suspensions: 5,
            },
        )
        .unwrap()
    }
    fn p(v: f32) -> Param {
        Param::new(v, -10.0, 10.0, Rate::Audio, 10).unwrap()
    }
    fn add(g: &mut Graph, n: Node) -> Id {
        g.add(n, Mode::Max, Interpretation::Speakers).unwrap()
    }
    fn constant(g: &mut Graph, value: f32) -> Id {
        let mut s = Schedule::default();
        s.start(0.0).unwrap();
        add(g, Node::Constant(s, p(value)))
    }
    fn edge(from: Id, to: Id) -> Edge {
        Edge {
            from,
            to,
            input: 0,
            output: 0,
        }
    }
    #[test]
    fn ordering_sum_suspend_resume_and_partial_quantum() {
        let mut g = graph();
        let dest = add(&mut g, Node::Pass);
        let a = constant(&mut g, 1.0);
        let z = constant(&mut g, 2.0);
        for id in [a, z] {
            assert!(g.connect(edge(id, dest)).unwrap());
            assert!(!g.connect(edge(id, dest)).unwrap())
        }
        let mut offline = Offline::new(g, dest, 1, 259, &mut b()).unwrap();
        assert_eq!(offline.suspend(0.1), Ok(128));
        assert_eq!(offline.suspend(0.9), Err(Error::State));
        assert_eq!(offline.render(&mut b()), Ok(Progress::Suspended(128)));
        offline
            .graph_while_suspended()
            .unwrap()
            .disconnect(edge(z, dest));
        assert_eq!(offline.render(&mut b()), Ok(Progress::Complete));
        let data = offline.buffer().channel(0).unwrap();
        assert_eq!(&data[..128], &[3.0; 128]);
        assert_eq!(&data[128..], &[1.0; 131]);
    }
    #[test]
    fn feedback_reads_previous_quantum() {
        let mut g = graph();
        let src = constant(&mut g, 1.0);
        let sum = add(&mut g, Node::Gain(p(0.5)));
        let delay = add(
            &mut g,
            Node::Delay(Line::new(1, 128, 128.0, &mut b()).unwrap()),
        );
        for e in [edge(src, sum), edge(delay, sum), edge(sum, delay)] {
            g.connect(e).unwrap();
        }
        assert_eq!(g.tail(sum, &mut b()), Ok(Tail::Unbounded));
        let mut o = Offline::new(g, sum, 1, 384, &mut b()).unwrap();
        o.render(&mut b()).unwrap();
        let samples = o.buffer().channel(0).unwrap();
        assert_eq!([samples[0], samples[128], samples[256]], [0.5, 0.75, 0.875])
    }
    #[test]
    fn short_cycle_only_mutes_members() {
        let mut g = graph();
        let a = add(&mut g, Node::Pass);
        let d = add(
            &mut g,
            Node::Delay(Line::new(1, 127, 128.0, &mut b()).unwrap()),
        );
        let src = constant(&mut g, 0.25);
        let dest = add(&mut g, Node::Pass);
        for e in [
            edge(a, d),
            edge(d, a),
            edge(src, a),
            edge(a, dest),
            edge(src, dest),
        ] {
            g.connect(e).unwrap();
        }
        let mut o = Offline::new(g, dest, 1, 256, &mut b()).unwrap();
        o.render(&mut b()).unwrap();
        assert_eq!(o.buffer().channel(0).unwrap(), [0.25; 256])
    }
    #[test]
    fn finite_tail_and_delay_across_blocks() {
        let mut g = graph();
        let mut s = Schedule::default();
        s.start(0.0).unwrap();
        s.stop(1.0 / 128.0).unwrap();
        let mut prev = add(&mut g, Node::Constant(s, p(1.0)));
        for frames in [2, 129] {
            let d = add(
                &mut g,
                Node::Delay(Line::new(1, frames, 128.0, &mut b()).unwrap()),
            );
            g.connect(edge(prev, d)).unwrap();
            prev = d
        }
        assert_eq!(g.tail(prev, &mut b()), Ok(Tail::Frames(131)));
        let mut o = Offline::new(g, prev, 1, 260, &mut b()).unwrap();
        o.render(&mut b()).unwrap();
        let y = o.buffer().channel(0).unwrap();
        assert_eq!(y[131], 1.0);
        assert_eq!(y.iter().sum::<f32>(), 1.0)
    }
    #[test]
    fn suspended_edits_are_revalidated() {
        let mut g = graph();
        let dest = add(&mut g, Node::Pass);
        let mut o = Offline::new(g, dest, 1, 128, &mut b()).unwrap();
        o.suspend(0.0).unwrap();
        assert_eq!(o.render(&mut b()), Ok(Progress::Suspended(0)));
        *o.graph_while_suspended().unwrap().node(dest).unwrap() = Node::Splitter(usize::MAX);
        assert_eq!(o.render(&mut b()), Err(Error::Channels));
        *o.graph_while_suspended().unwrap() = graph();
        assert_eq!(o.render(&mut b()), Err(Error::Connection));
    }
    #[test]
    fn automated_feedback_rechecks_the_minimum_delay() {
        let mut g = graph();
        let src = constant(&mut g, 1.0);
        let sum = add(&mut g, Node::Pass);
        let mut line = Line::new(1, 200, 128.0, &mut b()).unwrap();
        let mut seconds = p(128.5 / 128.0);
        seconds
            .schedule(0.0, 2.0, Automation::Set(127.5 / 128.0), &mut b())
            .unwrap();
        line.automate(seconds);
        let d = add(&mut g, Node::Delay(line));
        for e in [edge(src, sum), edge(sum, d), edge(d, sum)] {
            g.connect(e).unwrap();
        }
        let mut o = Offline::new(g, sum, 1, 384, &mut b()).unwrap();
        o.render(&mut b()).unwrap();
        let y = o.buffer().channel(0).unwrap();
        assert_eq!([y[0], y[128], y[129], y[255]], [1.0, 1.5, 2.0, 2.0]);
        assert_eq!(&y[256..], &[0.0; 128]);
    }
    #[test]
    fn interpolated_feed_forward_chain() {
        let mut g = graph();
        let src = constant(&mut g, 1.0);
        let mut line = Line::new(1, 3, 128.0, &mut b()).unwrap();
        line.automate(p(0.5 / 128.0));
        let d = add(&mut g, Node::Delay(line));
        let dest = add(
            &mut g,
            Node::Filter(vec![Iir::new(&[0.5], &[1.0]).unwrap()]),
        );
        g.connect(edge(src, d)).unwrap();
        g.connect(edge(d, dest)).unwrap();
        let mut o = Offline::new(g, dest, 1, 129, &mut b()).unwrap();
        o.render(&mut b()).unwrap();
        let y = o.buffer().channel(0).unwrap();
        assert_eq!(y[0], 0.25);
        assert_eq!(&y[1..], &[0.5; 128]);
    }
    #[test]
    fn ports_and_errors() {
        let mut g = graph();
        let a = constant(&mut g, 1.0);
        let m = add(&mut g, Node::Merger(2));
        assert_eq!(g.connect(edge(m, a)), Err(Error::Connection));
        g.connect(Edge {
            input: 1,
            ..edge(a, m)
        })
        .unwrap();
        let mut o = Offline::new(g, m, 2, 64, &mut b()).unwrap();
        assert_eq!(o.suspend(-1.0), Err(Error::Range));
        assert_eq!(
            o.render(&mut Budget {
                stop: &|| true,
                ..b()
            }),
            Err(Error::Cancelled)
        );
        o.render(&mut b()).unwrap();
        assert_eq!(o.buffer().channel(0).unwrap(), [0.0; 64]);
        assert_eq!(o.buffer().channel(1).unwrap(), [1.0; 64]);
        assert_eq!(o.render(&mut b()), Err(Error::State))
    }
}
