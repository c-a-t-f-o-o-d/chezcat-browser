//! Outlines on the grid of pixels: which sizes a font wants to have fitted and
//! which in shades of gray, and the run of its programs for one glyph.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/gasp
use super::programs::{Definitions, Device, Machine, Phase, State, Zone};
use super::raster::Dropouts;
use super::*;
use std::sync::{Arc, Mutex};

/// Prepared sizes that a font keeps.
const MAX_SIZES: usize = 8;
/// Every size and every glyph has a copy of the control values. Fonts have at
/// most a few thousand, and a number in a program has 16 bits.
const MAX_VALUES: usize = 1 << 16;

/// The programs of a font file, and the values that they use.
#[derive(Debug)]
pub(super) struct Programs {
    font: std::ops::Range<usize>,
    control: std::ops::Range<usize>,
    /// The control values in font units, with the changes of an instance.
    /// Damaged ones leave the outlines as they are.
    values: Option<Arc<Vec<f64>>>,
    storage: usize,
    twilight: usize,
    prepared: Mutex<Prepared>,
}

/// What stays between glyphs.
#[derive(Debug, Default)]
struct Prepared {
    /// Definitions and storage after the font program, or its failure.
    font: Option<Option<(Definitions, Vec<i32>)>>,
    sizes: Vec<((u64, bool), Option<Size>)>,
}

/// The state after the control program.
#[derive(Debug)]
struct Size {
    values: Vec<i32>,
    storage: Vec<i32>,
    twilight: Zone,
    definitions: Definitions,
    state: State,
    /// The control program does not want any glyph programs to run.
    still: bool,
}

/// How a font wants its glyphs at a size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wish { pub grid: bool, pub gray: bool }

impl Programs {
    /// The programs of a font with TrueType outlines, if it has any.
    pub(super) fn read(source: &[u8], tables: &BTreeMap<[u8; 4], Table>, maxp: &[u8]) -> Result<Option<Self>> {
        let program = |tag| tables.get(tag).map_or(0..0, |table: &Table| table.start..table.start + table.len);
        let (font, control) = (program(b"fpgm"), program(b"prep"));
        let values = tables.get(b"cvt ").map_or(&[][..], |table| &source[table.start..table.start + table.len]);
        if font.is_empty() && control.is_empty() && values.is_empty() { return Ok(None); }
        let (words, rest) = values.as_chunks::<2>();
        Ok(Some(Self {
            font,
            control,
            values: (rest.is_empty() && words.len() <= MAX_VALUES).then(|| Arc::new(words.iter().map(|word| i16::from_be_bytes(*word).into()).collect())),
            storage: u16_at(maxp, 18)?.into(),
            // A font that says it has one zone has no twilight zone.
            twilight: if u16_at(maxp, 14)? < 2 { 0 } else { u16_at(maxp, 16)?.into() },
            prepared: Mutex::default(),
        }))
    }

    /// The same programs, without what has been prepared with them.
    pub(super) fn apart(&self) -> Self {
        Self { font: self.font.clone(), control: self.control.clone(), values: self.values.clone(), storage: self.storage, twilight: self.twilight, prepared: Mutex::default() }
    }

    /// The same programs for another instance of the font.
    pub(super) fn varied(&self, changes: Option<&[u8]>, place: &[i16]) -> Self {
        let mut values = self.values.clone();
        if let (Some(list), Some(table)) = (&mut values, changes) {
            if variations::control_values(table, place, &mut Arc::make_mut(list)[..]).is_err() { values = None; }
        }
        Self { font: self.font.clone(), control: self.control.clone(), values, storage: self.storage, twilight: self.twilight, prepared: Mutex::default() }
    }
}

impl Font {
    /// What the font recommends for this many pixels of its em square. Without
    /// a usable table every size is fitted, in shades of gray.
    pub(super) fn wish(&self, ppem: f64) -> Wish {
        self.gasp.as_ref().and_then(|table| self.range(self.table(table), ppem)).unwrap_or(Wish { grid: true, gray: true })
    }

    fn range(&self, table: &[u8], ppem: f64) -> Option<Wish> {
        let count = usize::from(u16_at(table, 2).ok()?);
        let (mut last, mut found) = (None, None);
        for index in 0..count {
            let (limit, wish) = (u16_at(table, 4 + 4 * index).ok()?, u16_at(table, 6 + 4 * index).ok()?);
            // An instance can move all limits but the last one.
            let change: f64 = self.instance.iter().flat_map(|instance| &instance.metrics).filter(|metric| (metric.0, metric.1) == (variations::RANGES, index)).map(|metric| metric.2).sum();
            let limit = if limit == u16::MAX { limit.into() } else { (f64::from(limit) + change).round() };
            if last.is_some_and(|last| limit <= last) { return None; }
            last = Some(limit);
            // Smoothing in both directions is for ClearType only.
            if found.is_none() && ppem.ceil() <= limit { found = Some(Wish { grid: wish & 1 != 0, gray: wish & 2 != 0 }); }
        }
        found
    }

    /// The outline of a glyph after its programs, in pixels, and the rule for
    /// lost pixels. There is no outline when no program has run for it.
    pub(super) fn fitted(&self, glyph: u16, size: f32, wish: Wish) -> (Option<Outline>, Option<Dropouts>) {
        self.fit(glyph, size, wish).unwrap_or_default()
    }

    fn fit(&self, glyph: u16, size: f32, wish: Wish) -> Option<(Option<Outline>, Option<Dropouts>)> {
        let programs = self.programs.as_ref()?;
        let scale = f64::from(size) / self.units;
        let ppem = (scale * f64::from(self.file_units)).ceil() as i32;
        let device = Device { bytes: &self.bytes, scale: scale * 64.0, ppem, gray: wish.gray, variable: self.variable.is_some(), place: self.place() };
        let mut prepared = programs.prepared.lock().ok()?;
        let key = (scale.to_bits(), wish.gray);
        let at = match prepared.sizes.iter().position(|size| size.0 == key) {
            Some(at) => at,
            None => {
                if prepared.font.is_none() { prepared.font = Some(programs.start(device)); }
                // The latest definitions count, also those for another size.
                let size = prepared.font.as_mut()?.as_mut().and_then(|font| {
                    let size = programs.prepare(device, font)?;
                    font.0 = size.definitions.clone();
                    Some(size)
                });
                if prepared.sizes.len() >= MAX_SIZES { prepared.sizes.remove(0); }
                prepared.sizes.push((key, size));
                prepared.sizes.len() - 1
            }
        };
        let size = prepared.sizes[at].1.as_mut()?;
        let dropouts = Dropouts::new(size.state.scan, ppem);
        if !wish.grid || size.still { return Some((None, dropouts)); }
        let mut machine = Machine::new(device, Phase::Glyph, std::mem::take(&mut size.definitions));
        (machine.values, machine.storage, machine.zones[0]) = (size.values.clone(), size.storage.clone(), size.twilight.clone());
        let mut fitting = Fitting { font: self, machine, state: size.state, ran: false };
        let zone = fitting.glyph(glyph, &mut Vec::new(), &mut Budget::default());
        let Fitting { machine, ran, .. } = fitting;
        size.definitions = machine.definitions;
        // A glyph program can choose another rule for its own picture.
        let Some(zone) = zone.filter(|_| ran) else { return Some((None, dropouts)) };
        // The other points of the font stay until the control program runs again.
        let [twilight, _] = machine.zones;
        size.twilight = twilight;
        let count = zone.now.len() - 4;
        let start = zone.now[count][0];
        let points = zone.now[..count].iter().zip(&zone.on).map(|(place, &on)| Point { x: (place[0] - start) as f32 / 64.0, y: place[1] as f32 / 64.0, on }).collect();
        Some((Some(Outline { points, ends: zone.ends }), Dropouts::new(machine.state.scan, ppem)))
    }
}

impl Programs {
    /// Runs the program for the whole font.
    fn start(&self, device: Device) -> Option<(Definitions, Vec<i32>)> {
        let mut machine = Machine::new(device, Phase::Font, Definitions::default());
        machine.values = vec![0; self.values.as_ref()?.len()];
        machine.storage = vec![0; self.storage];
        machine.zones[0] = Zone::free(self.twilight);
        machine.run(self.font.clone()).ok()?;
        Some((machine.definitions, machine.storage))
    }

    /// Runs the control program for a size.
    fn prepare(&self, device: Device, (definitions, storage): &(Definitions, Vec<i32>)) -> Option<Size> {
        let mut machine = Machine::new(device, Phase::Control, definitions.clone());
        machine.values = self.values.as_ref()?.iter().map(|value| (value * device.scale).round() as i32).collect();
        machine.storage = storage.clone();
        machine.zones[0] = Zone::free(self.twilight);
        machine.run(self.control.clone()).ok()?;
        let Machine { values, storage, zones: [twilight, _], definitions, state, control: [still, plain], .. } = machine;
        Some(Size { values, storage, twilight, definitions, state: if plain { State::default() } else { state.for_glyphs() }, still })
    }
}

struct Fitting<'a> { font: &'a Font, machine: Machine<'a>, state: State, ran: bool }

impl Fitting<'_> {
    /// The points of a glyph after its programs and those of its parts, and
    /// after them the four points for its metrics.
    fn glyph(&mut self, glyph: u16, above: &mut Vec<u16>, budget: &mut Budget) -> Option<Zone> {
        let font = self.font;
        if above.len() >= MAX_DEPTH || above.contains(&glyph) || budget.components == 0 { return None; }
        budget.components -= 1;
        let place = font.glyph_place(glyph).ok()?;
        let data = &font.bytes[place.clone()];
        let scale = self.machine.device.scale;
        let scaled = |place: [f64; 2]| place.map(|side| side * scale);
        let [height, top] = font.vertical(glyph).map(|place| place.map(|side| side * font.units)).unwrap_or([f64::from(font.ascent) - f64::from(font.descent), font.ascent.into()]);
        let mut metrics = [[0.0, 0.0], [font.advance_units(glyph).into(), 0.0], [0.0, top], [0.0, top - height]];
        let mut zone = Zone::default();
        let composite = !data.is_empty() && i16_at(data, 0).ok()? < 0;
        if !composite {
            let outline = if data.is_empty() { Outline::default() } else { simple_outline(data, i16_at(data, 0).ok()? as usize).ok()? };
            let count = outline.points.len();
            let changes = font.glyph_changes(glyph, count, Some(&outline), &mut budget.variations).ok()?.unwrap_or_default();
            // The advance and the vertical metrics have their changes already.
            let origin = changes.get(count).map_or(0.0, |change| change[0]);
            if !above.is_empty() { metrics[0][0] = origin; metrics[1][0] += origin; }
            for (at, point) in outline.points.iter().enumerate() {
                let change = changes.get(at).copied().unwrap_or_default();
                let origin = if above.is_empty() { origin } else { 0.0 };
                zone.add(scaled([f64::from(point.x) + change[0] - origin, f64::from(point.y) + change[1]]), point.on);
            }
            zone.ends = outline.ends;
            for place in metrics { zone.add(scaled(place), true); }
            if !data.is_empty() { self.run(&mut zone, simple_program(data).ok()?, place.start)?; }
            return Some(zone);
        }
        let (parts, program) = composite_parts(data).ok()?;
        let changes = font.glyph_changes(glyph, parts.len(), None, &mut budget.variations).ok()?.unwrap_or_default();
        let origin = changes.get(parts.len()).map_or(0.0, |change| change[0]);
        (metrics[0][0], metrics[1][0]) = (origin, metrics[1][0] + origin);
        let mut metrics: Vec<[f64; 2]> = metrics.into_iter().map(scaled).collect();
        above.push(glyph);
        for (index, part) in parts.iter().enumerate() {
            let child = self.glyph(part.glyph, above, budget)?;
            let count = child.now.len() - 4;
            let [a, b, c, d] = part.matrix.map(f64::from);
            let turned: Vec<[f64; 2]> = child.now.iter().map(|place| place.map(f64::from)).map(|[x, y]| [a * x + c * y, b * x + d * y]).collect();
            let offset = if part.flags & 2 != 0 {
                let change = changes.get(index).copied().unwrap_or_default();
                let [x, y] = scaled([f64::from(part.args[0]) + change[0], f64::from(part.args[1]) + change[1]]);
                let offset = if part.flags & 0x1800 == 0x0800 { [a * x + c * y, b * x + d * y] } else { [x, y] };
                if part.flags & 4 != 0 { offset.map(|side| (side / 64.0).round() * 64.0) } else { offset }
            } else {
                let parent = zone.now.get(part.args[0] as usize)?;
                let anchor = turned.get(part.args[1] as usize)?;
                [f64::from(parent[0]) - anchor[0], f64::from(parent[1]) - anchor[1]]
            };
            let first = zone.now.len();
            if first + count > MAX_POINTS || zone.ends.len() + child.ends.len() > MAX_CONTOURS { return None; }
            for (place, &on) in turned[..count].iter().zip(&child.on) {
                if place.iter().any(|side| side.abs() > 1e8) { return None; }
                zone.add([place[0] + offset[0], place[1] + offset[1]], on);
            }
            zone.ends.extend(child.ends.iter().map(|end| end + first));
            if part.flags & 0x200 != 0 { metrics = child.now[count..].iter().map(|place| place.map(f64::from)).collect(); }
        }
        above.pop();
        for place in metrics { zone.add(place, true); }
        // The program of the whole takes its parts as they are now.
        for (exact, place) in zone.exact.iter_mut().zip(&zone.now) { *exact = place.map(f64::from); }
        self.run(&mut zone, program, place.start)?;
        Some(zone)
    }

    /// The points for the metrics stand on whole pixels before a program runs.
    /// Fonts measure strokes from them, and only so do their programs give the
    /// widths that the `hdmx` table of the same font has.
    fn run(&mut self, zone: &mut Zone, program: std::ops::Range<usize>, start: usize) -> Option<()> {
        let metrics = zone.now.len() - 4;
        for place in &mut zone.now[metrics..] { *place = place.map(|side| (side + 32) & -64); }
        if program.is_empty() { return Some(()); }
        self.ran = true;
        self.machine.state = self.state;
        std::mem::swap(zone, &mut self.machine.zones[1]);
        let end = self.machine.run(start + program.start..start + program.end);
        std::mem::swap(zone, &mut self.machine.zones[1]);
        end.ok()
    }
}

#[cfg(test)]
#[path = "font_fitting_tests.rs"]
pub(super) mod tests;
