//! The language of TrueType programs, which move the points of an outline onto
//! the grid of pixels. Written from the instruction set in OpenType 1.9.1:
//! https://learn.microsoft.com/en-us/typography/opentype/spec/tt_instructions
//!
//! A program that does anything invalid ends with a `Fault`. Its caller then
//! drops all of its results and draws the outline as it is in the file.
use std::collections::BTreeMap;
use std::ops::Range;

/// Instructions, and points moved by them, of one glyph or one font program.
const MAX_WORK: usize = 1 << 20;
const MAX_STACK: usize = 1 << 16;
const MAX_CALLS: usize = 128;
/// One pixel, and one in the components of a vector.
const PIXEL: i32 = 64;
const ONE: i32 = 0x4000;
/// No program may move a point farther than this from the origin.
const MAX_PLACE: i64 = 1 << 24;
/// The version that `GETINFO` gives. The standard has answers for versions up
/// to this number, and it belongs to no product.
const VERSION: i32 = 64;

/// A program did something that the language does not allow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fault;
pub(super) type Run<T> = std::result::Result<T, Fault>;
/// A place in 64ths of a pixel, or a direction in 16384ths. Y goes upward.
pub(super) type Pair = [i32; 2];

/// `a * b / c`, to the nearest number.
fn ratio(a: i64, b: i64, c: i64) -> i64 {
    let (value, half) = (a * b, c.abs() / 2);
    (value + if value < 0 { -half } else { half }) / c
}

fn along(place: Pair, direction: Pair) -> i32 {
    ratio(i64::from(place[0]) * i64::from(direction[0]) + i64::from(place[1]) * i64::from(direction[1]), 1, ONE.into()) as i32
}

fn minus(a: Pair, b: Pair) -> Pair { [a[0].wrapping_sub(b[0]), a[1].wrapping_sub(b[1])] }

/// A direction of length one, or the x-axis for no direction at all.
fn unit(line: Pair) -> Pair {
    let [x, y] = line.map(f64::from);
    let length = x.hypot(y);
    if length == 0.0 { return [ONE, 0]; }
    [x, y].map(|side| (side / length * f64::from(ONE)).round() as i32)
}

/// Points of a glyph, or the free points of the twilight zone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Zone {
    /// Before any program, exactly and in 64ths of a pixel.
    pub exact: Vec<[f64; 2]>,
    pub before: Vec<Pair>,
    pub now: Vec<Pair>,
    pub touched: Vec<[bool; 2]>,
    pub on: Vec<bool>,
    pub ends: Vec<usize>,
}

impl Zone {
    /// Points without a contour, all at the origin.
    pub fn free(count: usize) -> Self {
        Self { exact: vec![[0.0; 2]; count], before: vec![[0; 2]; count], now: vec![[0; 2]; count], touched: vec![[false; 2]; count], on: vec![true; count], ends: Vec::new() }
    }

    pub fn add(&mut self, exact: [f64; 2], on: bool) {
        let place = exact.map(|side| side.round() as i32);
        self.exact.push(exact);
        self.before.push(place);
        self.now.push(place);
        self.touched.push([false; 2]);
        self.on.push(on);
    }
}

/// How distances are rounded: to a multiple of the period with an offset, where
/// the threshold says how early the next one is reached. In 65536ths of a pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rounding { period: i64, phase: i64, threshold: i64 }

const FULL: i64 = 1 << 16;
const TO_GRID: Rounding = Rounding { period: FULL, phase: 0, threshold: FULL / 2 };

impl Rounding {
    /// The three parts of the operand of `SROUND`, for a grid of this width.
    fn from_bits(bits: i32, grid: i64) -> Run<Self> {
        let period = match bits >> 6 & 3 { 0 => grid / 2, 1 => grid, 2 => grid * 2, _ => return Err(Fault) };
        let phase = match bits >> 4 & 3 { 0 => 0, 1 => period / 4, 2 => period / 2, _ => grid * 3 / 4 };
        // The largest number below the period rounds up.
        let threshold = match bits & 15 { 0 => period - FULL / 64, step => i64::from(step - 4) * period / 8 };
        Ok(Self { period, phase, threshold })
    }

    fn round(self, value: i32) -> i32 {
        let size = i64::from(value).abs() * (FULL / 64);
        let mut rounded = (size - self.phase + self.threshold).div_euclid(self.period) * self.period + self.phase;
        // Rounding never changes the sign.
        if rounded < 0 { rounded = self.phase.rem_euclid(self.period); }
        let rounded = ratio(rounded, 64, FULL) as i32;
        if value < 0 { -rounded } else { rounded }
    }
}

/// The values that programs set for the instructions after them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct State {
    zones: [usize; 3],
    points: [i32; 3],
    repeat: i32,
    projection: Pair,
    freedom: Pair,
    /// The projection for distances of the outline as it was.
    dual: Pair,
    rounding: Option<Rounding>,
    shortest: i32,
    cut_in: i32,
    single: i32,
    single_cut_in: i32,
    flip: bool,
    delta_base: i32,
    delta_shift: i32,
    /// The operands of `SCANCTRL` and `SCANTYPE`.
    pub scan: [i32; 2],
}

impl State {
    /// What the control program leaves for the programs of glyphs.
    pub fn for_glyphs(self) -> Self {
        let Self { zones, points, repeat, projection, freedom, dual, rounding, .. } = Self::default();
        Self { zones, points, repeat, projection, freedom, dual, rounding, ..self }
    }
}

impl Default for State {
    fn default() -> Self {
        Self { zones: [1; 3], points: [0; 3], repeat: 1, projection: [ONE, 0], freedom: [ONE, 0], dual: [ONE, 0], rounding: Some(TO_GRID),
            shortest: PIXEL, cut_in: 68, single: 0, single_cut_in: 0, flip: true, delta_base: 9, delta_shift: 3, scan: [0; 2] }
    }
}

/// Where the bodies of functions and own instructions are in the font file.
#[derive(Clone, Debug, Default)]
pub(super) struct Definitions { functions: BTreeMap<i32, Range<usize>>, instructions: BTreeMap<u8, Range<usize>> }

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase { Font, Control, Glyph }

/// What a program can find out about the glyph that is drawn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Device<'a> {
    /// The font file.
    pub bytes: &'a [u8],
    /// 64ths of a pixel for each unit of the font, and pixels of its em square.
    pub scale: f64,
    pub ppem: i32,
    pub gray: bool,
    pub variable: bool,
    /// Where an instance is on each axis.
    pub place: &'a [i16],
}

pub(super) struct Machine<'a> {
    pub device: Device<'a>,
    pub phase: Phase,
    pub state: State,
    pub values: Vec<i32>,
    pub storage: Vec<i32>,
    /// The twilight zone, and then the glyph if there is one.
    pub zones: [Zone; 2],
    pub definitions: Definitions,
    /// The first two selectors of `INSTCTRL`: no glyph programs, and glyph
    /// programs without the state of the control program.
    pub control: [bool; 2],
    stack: Vec<i32>,
    work: usize,
}

struct Frame { body: Range<usize>, at: usize, again: i32 }

/// How many bytes after an instruction belong to it.
fn operands(bytes: &[u8], at: usize) -> usize {
    let count = || usize::from(bytes.get(at + 1).copied().unwrap_or(0));
    match bytes[at] {
        0x40 => 1 + count(),
        0x41 => 1 + 2 * count(),
        code @ 0xb0..=0xb7 => usize::from(code - 0xaf),
        code @ 0xb8..=0xbf => 2 * usize::from(code - 0xb7),
        _ => 0,
    }
}

impl<'a> Machine<'a> {
    pub fn new(device: Device<'a>, phase: Phase, definitions: Definitions) -> Self {
        Self { device, phase, state: State::default(), values: Vec::new(), storage: Vec::new(), zones: Default::default(), definitions,
            control: [false; 2], stack: Vec::new(), work: MAX_WORK }
    }

    /// Runs a program from an empty stack.
    pub fn run(&mut self, program: Range<usize>) -> Run<()> {
        if self.device.bytes.get(program.clone()).is_none() { return Err(Fault); }
        self.stack.clear();
        let mut frames = vec![Frame { at: program.start, body: program, again: 0 }];
        while let Some(frame) = frames.last_mut() {
            if frame.at == frame.body.end {
                if frame.again > 0 { (frame.again, frame.at) = (frame.again - 1, frame.body.start); } else { frames.pop(); }
                // An empty body costs work too.
                self.spend(1)?;
                continue;
            }
            self.spend(1)?;
            let (at, end) = (frame.at, frame.body.end);
            let code = self.device.bytes[at];
            let next = at + 1 + operands(self.device.bytes, at);
            if next > end { return Err(Fault); }
            frame.at = next;
            match code {
                0x40 | 0xb0..=0xb7 => for index in at + 1 + usize::from(code == 0x40)..next { self.push(self.device.bytes[index].into())?; },
                0x41 | 0xb8..=0xbf => for index in (at + 1 + usize::from(code == 0x41)..next).step_by(2) {
                    self.push(i16::from_be_bytes([self.device.bytes[index], self.device.bytes[index + 1]]).into())?;
                },
                // IF, ELSE and EIF.
                0x58 => if self.pop()? == 0 { frame.at = self.skip(next, end, true)?; },
                0x1b => frame.at = self.skip(next, end, false)?,
                0x59 => {}
                // JMPR, JROT and JROF count from the instruction itself.
                0x1c | 0x78 | 0x79 => {
                    let jumps = match code { 0x1c => true, 0x78 => self.pop()? != 0, _ => self.pop()? == 0 };
                    let distance = self.pop()?;
                    if jumps {
                        let to = at as i64 + i64::from(distance);
                        if to < frame.body.start as i64 || to > end as i64 { return Err(Fault); }
                        frame.at = to as usize;
                    }
                }
                // FDEF and IDEF.
                0x2c | 0x89 => {
                    if self.phase == Phase::Glyph { return Err(Fault); }
                    let name = self.pop()?;
                    let mut at = next;
                    while self.device.bytes[at..end].first().ok_or(Fault)? != &0x2d {
                        if matches!(self.device.bytes[at], 0x2c | 0x89) { return Err(Fault); }
                        at += 1 + operands(self.device.bytes, at);
                        self.spend(1)?;
                        if at > end { return Err(Fault); }
                    }
                    frame.at = at + 1;
                    if code == 0x2c {
                        if !(0..=0xffff).contains(&name) { return Err(Fault); }
                        self.definitions.functions.insert(name, next..at);
                    } else { self.definitions.instructions.insert(u8::try_from(name).map_err(|_| Fault)?, next..at); }
                }
                // LOOPCALL and CALL.
                0x2a | 0x2b => {
                    let name = self.pop()?;
                    let times = if code == 0x2a { self.pop()? } else { 1 };
                    let body = self.definitions.functions.get(&name).ok_or(Fault)?.clone();
                    if frames.len() >= MAX_CALLS { return Err(Fault); }
                    if times > 0 { frames.push(Frame { at: body.start, body, again: times - 1 }); }
                }
                _ => if !self.step(code)? {
                    // An instruction that the font defines itself.
                    let body = self.definitions.instructions.get(&code).ok_or(Fault)?.clone();
                    if frames.len() >= MAX_CALLS { return Err(Fault); }
                    frames.push(Frame { at: body.start, body, again: 0 });
                }
            }
        }
        Ok(())
    }

    /// Goes on after the end of a condition, or after its other branch.
    fn skip(&mut self, mut at: usize, end: usize, other: bool) -> Run<usize> {
        let mut depth = 0usize;
        while at < end {
            self.spend(1)?;
            let code = self.device.bytes[at];
            at += 1 + operands(self.device.bytes, at);
            match code {
                0x58 => depth += 1,
                0x59 if depth == 0 => return Ok(at),
                0x59 => depth -= 1,
                0x1b if depth == 0 && other => return Ok(at),
                _ => {}
            }
        }
        Err(Fault)
    }

    fn spend(&mut self, work: usize) -> Run<()> {
        self.work = self.work.checked_sub(work).ok_or(Fault)?;
        Ok(())
    }

    fn push(&mut self, value: i32) -> Run<()> {
        if self.stack.len() >= MAX_STACK { return Err(Fault); }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Run<i32> { self.stack.pop().ok_or(Fault) }

    /// The place on the stack of the element with this number from the top.
    fn deep(&mut self) -> Run<usize> {
        let count = usize::try_from(self.pop()?).map_err(|_| Fault)?;
        if count == 0 { return Err(Fault); }
        self.stack.len().checked_sub(count).ok_or(Fault)
    }

    /// A control program can name points, but there is no glyph for them.
    fn nothing(&self, zone: usize) -> bool { zone == 1 && self.phase != Phase::Glyph }

    fn index(&self, zone: usize, point: i32) -> Run<usize> {
        usize::try_from(point).ok().filter(|&point| point < self.zones[zone].now.len()).ok_or(Fault)
    }

    fn now(&self, zone: usize, point: i32) -> Run<Pair> {
        if self.nothing(zone) { return Ok([0; 2]); }
        Ok(self.zones[zone].now[self.index(zone, point)?])
    }

    fn before(&self, zone: usize, point: i32) -> Run<Pair> {
        if self.nothing(zone) { return Ok([0; 2]); }
        Ok(self.zones[zone].before[self.index(zone, point)?])
    }

    /// How far the first point was from the other one in the outline.
    fn apart(&self, a: (usize, i32), b: (usize, i32)) -> Run<i32> {
        if a.0 == 1 && b.0 == 1 && !self.nothing(1) {
            let zone = &self.zones[1];
            let (a, b) = (zone.exact[self.index(1, a.1)?], zone.exact[self.index(1, b.1)?]);
            let sum = (a[0] - b[0]) * f64::from(self.state.dual[0]) + (a[1] - b[1]) * f64::from(self.state.dual[1]);
            return Ok((sum / f64::from(ONE)).round() as i32);
        }
        Ok(along(minus(self.before(a.0, a.1)?, self.before(b.0, b.1)?), self.state.dual))
    }

    /// The step in the direction of freedom that changes the projection by this much.
    fn step_of(&self, distance: i32) -> [i64; 2] {
        let (freedom, projection) = (self.state.freedom.map(i64::from), self.state.projection.map(i64::from));
        let mut slope = (freedom[0] * projection[0] + freedom[1] * projection[1]) / i64::from(ONE);
        // Nearly square to each other no step has an effect of its size.
        if slope.abs() < i64::from(ONE) / 16 { slope = ONE.into(); }
        freedom.map(|side| ratio(distance.into(), side, slope))
    }

    fn shift(&mut self, zone: usize, point: i32, step: [i64; 2], touch: bool) -> Run<()> {
        if self.nothing(zone) { return Ok(()); }
        self.spend(1)?;
        let index = self.index(zone, point)?;
        let free = self.state.freedom.map(|side| side != 0);
        let zone = &mut self.zones[zone];
        for side in 0..2 {
            let place = i64::from(zone.now[index][side]) + step[side];
            if place.abs() > MAX_PLACE { return Err(Fault); }
            zone.now[index][side] = place as i32;
            zone.touched[index][side] |= touch && free[side];
        }
        Ok(())
    }

    fn shift_by(&mut self, zone: usize, point: i32, distance: i32) -> Run<()> { self.shift(zone, point, self.step_of(distance), true) }

    /// Points of the twilight zone have no outline. They were where an
    /// instruction puts them first: this far from another place.
    fn put(&mut self, zone: usize, point: i32, start: Pair, distance: i32) -> Run<()> {
        if zone != 0 { return Ok(()); }
        let (index, step) = (self.index(0, point)?, self.step_of(distance));
        for side in 0..2 {
            let place = i64::from(start[side]) + step[side];
            if place.abs() > MAX_PLACE { return Err(Fault); }
            self.zones[0].before[index][side] = place as i32;
        }
        self.zones[0].now[index] = self.zones[0].before[index];
        Ok(())
    }

    fn round(&self, value: i32) -> i32 { self.state.rounding.map_or(value, |rounding| rounding.round(value)) }

    fn value(&self, index: i32) -> Run<i32> { usize::try_from(index).ok().and_then(|index| self.values.get(index)).copied().ok_or(Fault) }

    fn set_value(&mut self, index: i32, value: i32) -> Run<()> {
        *usize::try_from(index).ok().and_then(|index| self.values.get_mut(index)).ok_or(Fault)? = value;
        Ok(())
    }

    fn scaled(&self, units: i32) -> i32 { (f64::from(units) * self.device.scale).round() as i32 }

    /// The points of an instruction that follows `SLOOP`.
    fn repeated(&mut self) -> Run<std::vec::IntoIter<i32>> {
        let count = usize::try_from(std::mem::replace(&mut self.state.repeat, 1)).map_err(|_| Fault)?;
        let start = self.stack.len().checked_sub(count).ok_or(Fault)?;
        self.spend(count)?;
        let mut points = self.stack.split_off(start);
        points.reverse();
        Ok(points.into_iter())
    }

    /// The direction from one point on the stack to another, or square to it.
    fn direction(&mut self, square: bool, before: bool) -> Run<Pair> {
        let (first, second) = (self.stack.last().copied().ok_or(Fault)?, self.stack.iter().rev().nth(1).copied().ok_or(Fault)?);
        let zones = self.state.zones;
        let line = if before { minus(self.before(zones[1], second)?, self.before(zones[2], first)?) } else { minus(self.now(zones[1], second)?, self.now(zones[2], first)?) };
        Ok(unit(if square && line != [0; 2] { [line[1].wrapping_neg(), line[0]] } else { line }))
    }

    fn drop_two(&mut self) -> Run<()> { self.pop()?; self.pop().map(|_| ()) }

    fn project(&mut self, direction: Pair) { (self.state.projection, self.state.dual) = (direction, direction); }

    /// The reference point of `SHP`, `SHC` and `SHZ`, and how far it has moved.
    fn moved(&self, code: u8) -> Run<((usize, i32), [i64; 2])> {
        let reference = if code & 1 == 0 { (self.state.zones[1], self.state.points[2]) } else { (self.state.zones[0], self.state.points[1]) };
        let distance = along(minus(self.now(reference.0, reference.1)?, self.before(reference.0, reference.1)?), self.state.projection);
        Ok((reference, self.step_of(distance)))
    }

    /// The value of the font for a distance, unless the outline differs a lot.
    fn single(&self, distance: i32, measure: i32) -> i32 {
        let near = (i64::from(measure).abs() - i64::from(self.state.single)).abs() < i64::from(self.state.single_cut_in);
        if !near { distance } else if measure < 0 { -self.state.single } else { self.state.single }
    }

    /// The end of `MDRP` and `MIRP`: at least the shortest distance, in the
    /// direction that the outline has.
    fn at_least(&self, code: u8, distance: i32, outline: i32) -> i32 {
        if code & 8 == 0 { distance } else if outline >= 0 { distance.max(self.state.shortest) } else { distance.min(-self.state.shortest) }
    }

    fn relative(&mut self, code: u8, point: i32) {
        self.state.points[1] = self.state.points[0];
        self.state.points[2] = point;
        if code & 16 != 0 { self.state.points[0] = point; }
    }

    /// Runs one instruction that does not change the order of others. Says
    /// whether the language has it.
    fn step(&mut self, code: u8) -> Run<bool> {
        let axis = |code: u8| if code & 1 == 0 { [0, ONE] } else { [ONE, 0] };
        let zones = self.state.zones;
        match code {
            0x00 | 0x01 => { self.project(axis(code)); self.state.freedom = axis(code); }
            0x02 | 0x03 => self.project(axis(code)),
            0x04 | 0x05 => self.state.freedom = axis(code),
            0x06 | 0x07 => { let direction = self.direction(code == 7, false)?; self.drop_two()?; self.project(direction); }
            0x08 | 0x09 => { self.state.freedom = self.direction(code == 9, false)?; self.drop_two()?; }
            0x86 | 0x87 => {
                let (dual, now) = (self.direction(code == 0x87, true)?, self.direction(code == 0x87, false)?);
                self.drop_two()?;
                (self.state.projection, self.state.dual) = (now, dual);
            }
            0x0a | 0x0b => {
                let (y, x) = (self.pop()?, self.pop()?);
                let direction = unit([x, y].map(|side| i32::from(side as i16)));
                if code == 0x0a { self.project(direction) } else { self.state.freedom = direction }
            }
            0x0c | 0x0d => for side in if code == 0x0c { self.state.projection } else { self.state.freedom } { self.push(side)?; },
            0x0e => self.state.freedom = self.state.projection,
            0x0f => self.cross()?,
            0x10..=0x12 => self.state.points[usize::from(code - 0x10)] = self.pop()?,
            0x13..=0x16 => {
                let zone = usize::try_from(self.pop()?).ok().filter(|&zone| zone < 2).ok_or(Fault)?;
                if code == 0x16 { self.state.zones = [zone; 3]; } else { self.state.zones[usize::from(code - 0x13)] = zone; }
            }
            0x17 => self.state.repeat = Some(self.pop()?).filter(|&count| count >= 0).ok_or(Fault)?,
            0x18 => self.state.rounding = Some(TO_GRID),
            0x19 => self.state.rounding = Some(Rounding { period: FULL, phase: FULL / 2, threshold: FULL / 2 }),
            0x3d => self.state.rounding = Some(Rounding { period: FULL / 2, phase: 0, threshold: FULL / 4 }),
            0x7a => self.state.rounding = None,
            0x7c => self.state.rounding = Some(Rounding { period: FULL, phase: 0, threshold: FULL - FULL / 64 }),
            0x7d => self.state.rounding = Some(Rounding { period: FULL, phase: 0, threshold: 0 }),
            0x76 | 0x77 => {
                // The second grid has the diagonal of half a pixel.
                let grid = if code == 0x76 { FULL } else { (FULL as f64 * std::f64::consts::FRAC_1_SQRT_2).round() as i64 };
                self.state.rounding = Some(Rounding::from_bits(self.pop()?, grid)?);
            }
            0x1a => self.state.shortest = self.pop()?,
            0x1d => self.state.cut_in = self.pop()?,
            0x1e => self.state.single_cut_in = self.pop()?,
            0x1f => { let units = self.pop()?; self.state.single = self.scaled(units); }
            0x4d | 0x4e => self.state.flip = code == 0x4d,
            // SANGW, AA and DEBUG have no effect any more.
            0x7e | 0x7f | 0x4f => { self.pop()?; }
            0x5e => self.state.delta_base = self.pop()?,
            0x5f => self.state.delta_shift = Some(self.pop()?).filter(|shift| (0..32).contains(shift)).ok_or(Fault)?,
            0x85 | 0x8d => self.state.scan[usize::from(code == 0x8d)] = self.pop()? & 0xffff,
            0x8e => {
                let (selector, value) = (self.pop()?, self.pop()?);
                // The third selector chooses between two ways of ClearType. There
                // is none here, so that it is known and changes nothing.
                if let (Phase::Control, 1 | 2) = (self.phase, selector) {
                    if value != 0 && value != selector { return Err(Fault); }
                    self.control[selector as usize - 1] = value != 0;
                }
            }
            // The stack.
            0x20 => { let top = self.stack.last().copied().ok_or(Fault)?; self.push(top)?; }
            0x21 => { self.pop()?; }
            0x22 => self.stack.clear(),
            0x23 => { let (a, b) = (self.pop()?, self.pop()?); self.push(a)?; self.push(b)?; }
            0x24 => self.push(self.stack.len() as i32)?,
            0x25 => { let at = self.deep()?; self.push(self.stack[at])?; }
            0x26 => { let at = self.deep()?; self.spend(self.stack.len() - at)?; let value = self.stack.remove(at); self.push(value)?; }
            0x8a => { let at = self.stack.len().checked_sub(3).ok_or(Fault)?; self.stack[at..].rotate_left(1); }
            // Memory, and the values of the font.
            0x42 | 0x43 => {
                let value = if code == 0x42 { self.pop()? } else { 0 };
                let index = usize::try_from(self.pop()?).map_err(|_| Fault)?;
                let slot = self.storage.get_mut(index).ok_or(Fault)?;
                if code == 0x42 { *slot = value; } else { let value = *slot; self.push(value)?; }
            }
            0x44 | 0x70 => {
                let (value, index) = (self.pop()?, self.pop()?);
                self.set_value(index, if code == 0x44 { value } else { self.scaled(value) })?;
            }
            0x45 => { let index = self.pop()?; self.push(self.value(index)?)?; }
            // Arithmetic and comparison.
            0x50..=0x55 | 0x5a | 0x5b | 0x60..=0x63 | 0x8b | 0x8c => {
                let (b, a) = (self.pop()?, self.pop()?);
                let wide = i64::from(a) * i64::from(b);
                self.push(match code {
                    0x50 => (a < b).into(),
                    0x51 => (a <= b).into(),
                    0x52 => (a > b).into(),
                    0x53 => (a >= b).into(),
                    0x54 => (a == b).into(),
                    0x55 => (a != b).into(),
                    0x5a => (a != 0 && b != 0).into(),
                    0x5b => (a != 0 || b != 0).into(),
                    0x60 => a.wrapping_add(b),
                    0x61 => a.wrapping_sub(b),
                    // A quotient loses its rest, and a product is rounded.
                    0x62 => (i64::from(a) * 64).checked_div(b.into()).ok_or(Fault)? as i32,
                    0x63 => ratio(wide, 1, 64) as i32,
                    0x8b => a.max(b),
                    _ => a.min(b),
                })?;
            }
            0x56 | 0x57 | 0x5c | 0x64..=0x6f => {
                let value = self.pop()?;
                self.push(match code {
                    0x56 => self.round(value) >> 6 & 1,
                    0x57 => !(self.round(value) >> 6) & 1,
                    0x5c => (value == 0).into(),
                    0x64 => value.wrapping_abs(),
                    0x65 => value.wrapping_neg(),
                    0x66 => value & -PIXEL,
                    0x67 => value.wrapping_add(PIXEL - 1) & -PIXEL,
                    // No distance needs a correction for this device.
                    0x68..=0x6b => self.round(value),
                    _ => value,
                })?;
            }
            // Measures.
            0x46 | 0x47 => {
                let point = self.pop()?;
                self.push(if code == 0x46 { along(self.now(zones[2], point)?, self.state.projection) } else { along(self.before(zones[2], point)?, self.state.dual) })?;
            }
            0x49 | 0x4a => {
                let (first, second) = (self.pop()?, self.pop()?);
                self.push(if code == 0x49 { along(minus(self.now(zones[0], second)?, self.now(zones[1], first)?), self.state.projection) } else { self.apart((zones[0], second), (zones[1], first))? })?;
            }
            0x4b => self.push(self.device.ppem)?,
            // Points of a 72nd of an inch, where a pixel is a 96th.
            0x4c => self.push(self.device.ppem.saturating_mul(PIXEL * 3 / 4))?,
            0x88 => {
                let wanted = self.pop()?;
                let facts = [(0, VERSION), (3, i32::from(self.device.variable) << 10), (4, 1 << 11), (5, i32::from(self.device.gray) << 12)];
                // No glyph here is turned or stretched, and none is for ClearType.
                self.push(facts.iter().filter(|(bit, _)| wanted >> bit & 1 != 0).fold(0, |all, (_, fact)| all | fact))?;
            }
            0x91 if self.device.variable => for index in 0..self.device.place.len() { self.push(self.device.place[index].into())?; },
            // Points.
            0x48 => {
                let (value, point) = (self.pop()?, self.pop()?);
                let distance = value.wrapping_sub(along(self.now(zones[2], point)?, self.state.projection));
                self.shift_by(zones[2], point, distance)?;
                if zones[2] == 0 { let index = self.index(0, point)?; self.zones[0].before[index] = self.zones[0].now[index]; }
            }
            0x27 => {
                let (first, second) = (self.pop()?, self.pop()?);
                let distance = along(minus(self.now(zones[0], second)?, self.now(zones[1], first)?), self.state.projection);
                self.shift_by(zones[1], first, distance / 2)?;
                self.shift_by(zones[0], second, distance / 2 - distance)?;
            }
            0x29 => {
                let point = self.pop()?;
                if !self.nothing(zones[0]) {
                    let index = self.index(zones[0], point)?;
                    for side in 0..2 { self.zones[zones[0]].touched[index][side] &= self.state.freedom[side] == 0; }
                }
            }
            0x2e | 0x2f => {
                let point = self.pop()?;
                let place = along(self.now(zones[0], point)?, self.state.projection);
                self.shift_by(zones[0], point, if code == 0x2f { self.round(place).wrapping_sub(place) } else { 0 })?;
                self.state.points[..2].fill(point);
            }
            0x3e | 0x3f => {
                let (index, point) = (self.pop()?, self.pop()?);
                let mut value = self.value(index)?;
                self.put(zones[0], point, [0; 2], value)?;
                let place = along(self.now(zones[0], point)?, self.state.projection);
                if code == 0x3f {
                    if i64::from(value).abs_diff(place.into()) > self.state.cut_in.max(0) as u64 { value = place; }
                    value = self.round(value);
                }
                self.shift_by(zones[0], point, value.wrapping_sub(place))?;
                self.state.points[..2].fill(point);
            }
            0x3a | 0x3b => {
                let (distance, point) = (self.pop()?, self.pop()?);
                let reference = self.state.points[0];
                self.put(zones[1], point, self.before(zones[0], reference)?, distance)?;
                let place = along(minus(self.now(zones[1], point)?, self.now(zones[0], reference)?), self.state.projection);
                self.shift_by(zones[1], point, distance.wrapping_sub(place))?;
                self.relative((code & 1) << 4, point);
            }
            0xc0..=0xdf => {
                let point = self.pop()?;
                let outline = self.apart((zones[1], point), (zones[0], self.state.points[0]))?;
                let mut distance = self.single(outline, outline);
                if code & 4 != 0 { distance = self.round(distance); }
                distance = self.at_least(code, distance, outline);
                let place = along(minus(self.now(zones[1], point)?, self.now(zones[0], self.state.points[0])?), self.state.projection);
                self.shift_by(zones[1], point, distance.wrapping_sub(place))?;
                self.relative(code, point);
            }
            0xe0..=0xff => {
                let (index, point) = (self.pop()?, self.pop()?);
                let value = self.value(index)?;
                let mut distance = self.single(value, value);
                let reference = self.state.points[0];
                self.put(zones[1], point, self.before(zones[0], reference)?, distance)?;
                let outline = self.apart((zones[1], point), (zones[0], reference))?;
                if self.state.flip && (distance < 0) != (outline < 0) { distance = distance.wrapping_neg(); }
                if code & 4 != 0 {
                    // The outline tells nothing about a distance between the zones.
                    if zones[0] == zones[1] && i64::from(distance).abs_diff(outline.into()) > self.state.cut_in.max(0) as u64 { distance = outline; }
                    distance = self.round(distance);
                }
                distance = self.at_least(code, distance, outline);
                let place = along(minus(self.now(zones[1], point)?, self.now(zones[0], reference)?), self.state.projection);
                self.shift_by(zones[1], point, distance.wrapping_sub(place))?;
                self.relative(code, point);
            }
            0x3c => for point in self.repeated()? {
                let distance = along(minus(self.now(zones[1], point)?, self.now(zones[0], self.state.points[0])?), self.state.projection);
                self.shift_by(zones[1], point, distance.wrapping_neg())?;
            },
            0x39 => self.between()?,
            0x32 | 0x33 => {
                let (_, step) = self.moved(code)?;
                for point in self.repeated()? { self.shift(zones[2], point, step, true)?; }
            }
            0x34 | 0x35 => {
                let contour = self.pop()?;
                let (reference, step) = self.moved(code)?;
                if self.nothing(zones[2]) { return Ok(true); }
                let contour = usize::try_from(contour).map_err(|_| Fault)?;
                let ends = &self.zones[zones[2]].ends;
                // The points of the twilight zone are one contour.
                let range = if zones[2] == 0 { if contour > 0 { return Err(Fault); } 0..self.zones[0].now.len() } else {
                    let end = *ends.get(contour).ok_or(Fault)?;
                    contour.checked_sub(1).map_or(0, |before| ends[before] + 1)..end + 1
                };
                for point in range { if (zones[2], point as i32) != reference { self.shift(zones[2], point as i32, step, true)?; } }
            }
            0x36 | 0x37 => {
                let zone = usize::try_from(self.pop()?).ok().filter(|&zone| zone < 2).ok_or(Fault)?;
                let (reference, step) = self.moved(code)?;
                if self.nothing(zone) { return Ok(true); }
                // The four points for metrics belong to no contour.
                let count = if zone == 0 { self.zones[0].now.len() } else { self.zones[1].ends.last().map_or(0, |end| end + 1) };
                for point in 0..count as i32 { if (zone, point) != reference { self.shift(zone, point, step, false)?; } }
            }
            0x38 => {
                let amount = i64::from(self.pop()?);
                let step = self.state.freedom.map(|side| ratio(amount, side.into(), ONE.into()));
                for point in self.repeated()? { self.shift(zones[2], point, step, true)?; }
            }
            0x30 | 0x31 => if zones[2] == 1 && !self.nothing(1) { self.interpolate(usize::from(code == 0x30))?; },
            0x80 => for point in self.repeated()? {
                if self.nothing(zones[0]) { continue; }
                let index = self.index(zones[0], point)?;
                self.zones[zones[0]].on[index] ^= true;
            },
            0x81 | 0x82 => {
                let (last, first) = (self.pop()?, self.pop()?);
                if self.nothing(zones[0]) || first > last { return Ok(true); }
                let (first, last) = (self.index(zones[0], first)?, self.index(zones[0], last)?);
                self.spend(last - first)?;
                self.zones[zones[0]].on[first..=last].fill(code == 0x81);
            }
            // Exceptions for single sizes.
            0x5d | 0x71 | 0x72 | 0x73..=0x75 => {
                let count = usize::try_from(self.pop()?).map_err(|_| Fault)?;
                let first = self.state.delta_base.wrapping_add(match code { 0x5d | 0x73 => 0, 0x71 | 0x74 => 16, _ => 32 });
                if count > self.stack.len() / 2 { return Err(Fault); }
                self.spend(count)?;
                for _ in 0..count {
                    let (target, bits) = (self.pop()?, self.pop()?);
                    if self.device.ppem != first.wrapping_add(bits >> 4 & 15) { continue; }
                    // There is no step of zero.
                    let steps = (bits & 15) - 8 + i32::from(bits & 8 != 0);
                    let distance = (i64::from(steps * PIXEL) >> self.state.delta_shift) as i32;
                    if code >= 0x73 { let value = self.value(target)?; self.set_value(target, value.wrapping_add(distance))?; } else { self.shift_by(zones[0], target, distance)?; }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// `ISECT`: the point where two lines cross, or the middle of parallel ones.
    fn cross(&mut self) -> Run<()> {
        let zones = self.state.zones;
        let mut line = |zone: usize| -> Run<[[f64; 2]; 2]> {
            let (end, start) = (self.pop()?, self.pop()?);
            Ok([self.now(zone, start)?.map(f64::from), self.now(zone, end)?.map(f64::from)])
        };
        let b = line(zones[0])?;
        let a = line(zones[1])?;
        let point = self.pop()?;
        if self.nothing(zones[2]) { return Ok(()); }
        let index = self.index(zones[2], point)?;
        let side = |line: [[f64; 2]; 2]| [line[1][0] - line[0][0], line[1][1] - line[0][1]];
        let (u, v, w) = (side(a), side(b), [b[0][0] - a[0][0], b[0][1] - a[0][1]]);
        let area = u[0] * v[1] - u[1] * v[0];
        let place = if area == 0.0 { [0, 1].map(|side| (a[0][side] + a[1][side] + b[0][side] + b[1][side]) / 4.0) } else {
            let part = (w[0] * v[1] - w[1] * v[0]) / area;
            [0, 1].map(|side| a[0][side] + part * u[side])
        };
        if place.iter().any(|side| side.abs() > MAX_PLACE as f64) { return Err(Fault); }
        let zone = &mut self.zones[zones[2]];
        zone.now[index] = place.map(|side| side.round() as i32);
        zone.touched[index] = [true; 2];
        Ok(())
    }

    /// `IP`: points keep their relation to two others that have moved.
    fn between(&mut self) -> Run<()> {
        let zones = self.state.zones;
        let (first, second) = ((zones[0], self.state.points[1]), (zones[1], self.state.points[2]));
        let whole = self.apart(second, first)?;
        let start = self.now(first.0, first.1)?;
        let new = along(minus(self.now(second.0, second.1)?, start), self.state.projection);
        for point in self.repeated()? {
            let part = self.apart((zones[2], point), first)?;
            // Two references in one place say nothing about others.
            let distance = if whole == 0 { part } else { ratio(part.into(), new.into(), whole.into()) as i32 };
            let place = along(minus(self.now(zones[2], point)?, start), self.state.projection);
            self.shift_by(zones[2], point, distance.wrapping_sub(place))?;
        }
        Ok(())
    }

    /// `IUP`: points that no instruction has moved follow their neighbors.
    fn interpolate(&mut self, side: usize) -> Run<()> {
        self.spend(self.zones[1].now.len())?;
        let zone = &mut self.zones[1];
        let mut first = 0;
        for &last in &zone.ends {
            let known: Vec<usize> = (first..=last).filter(|&at| zone.touched[at][side]).collect();
            for (index, &before) in known.iter().enumerate() {
                let after = known[(index + 1) % known.len()];
                let (low, high) = if zone.exact[before][side] <= zone.exact[after][side] { (before, after) } else { (after, before) };
                let place = |at: usize| (zone.exact[at][side], f64::from(zone.now[at][side]));
                let ((a, new_a), (b, new_b)) = (place(low), place(high));
                let next = |at: usize| if at == last { first } else { at + 1 };
                let mut at = next(before);
                while at != after && at != before {
                    let own = zone.exact[at][side];
                    let new = if own <= a { own + new_a - a } else if own >= b { own + new_b - b } else { new_a + (own - a) * (new_b - new_a) / (b - a) };
                    zone.now[at][side] = new.round() as i32;
                    at = next(at);
                }
            }
            first = last + 1;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "font_programs_tests.rs"]
mod tests;
