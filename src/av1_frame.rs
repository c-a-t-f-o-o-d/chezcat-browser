use super::*;
type Reader<'a, 'b, 'c> = Bits<'a, 'b, 'c>;
#[derive(Debug, Default, Clone)]
pub struct Tiles {
    pub columns: Vec<u32>,
    pub rows: Vec<u32>,
    pub update: u32,
    pub size_bytes: u32,
    pub uniform: bool,
}
fn log(n: u32) -> u32 {
    32 - n.saturating_sub(1).leading_zeros()
}
fn axis(
    r: &mut Reader<'_, '_, '_>,
    mut n: u32,
    max: u32,
    uniform: Option<u32>,
) -> Result<Vec<u32>> {
    let mut out = vec![];
    while n > 0 {
        require(out.len() < 64)?;
        let step = match uniform {
            Some(x) => n.min(x),
            None => 1 + r.ns(n.min(max))?,
        };
        require(step > 0)?;
        r.l.add(&mut out, step)?;
        n -= step
    }
    Ok(out)
}
fn tiles(r: &mut Reader<'_, '_, '_>, w: u32, h: u32, big: bool) -> Result<Tiles> {
    let size = if big { 128 } else { 64 };
    let (x, y) = (w.div_ceil(size), h.div_ceil(size));
    let max = 4096 / size;
    let area = 4096 * 2304 / (size * size);
    let min_cols = log(x.div_ceil(max));
    let min_total = min_cols.max(log((x * y).div_ceil(area)));
    let uniform = r.bit()?;
    let (columns, rows, nb) = if uniform {
        let mut c = min_cols;
        while c < log(x.min(64)) && r.bit()? {
            c += 1
        }
        let mut d = min_total.saturating_sub(c);
        while d < log(y.min(64)) && r.bit()? {
            d += 1
        }
        (
            axis(r, x, max, Some(x.div_ceil(1 << c)))?,
            axis(r, y, y, Some(y.div_ceil(1 << d)))?,
            c + d,
        )
    } else {
        let cols = axis(r, x, max, None)?;
        let widest = cols.iter().copied().max().ok_or(Error::Invalid)?;
        let cap = if min_total == 0 {
            x * y
        } else {
            (x * y) >> (min_total + 1)
        };
        let rows = axis(r, y, (cap / widest).max(1), None)?;
        let bits = log(cols.len() as u32) + log(rows.len() as u32);
        (cols, rows, bits)
    };
    let update = r.n(nb)?;
    require((update as usize) < columns.len() * rows.len())?;
    let size_bytes = if nb > 0 { r.n(2)? + 1 } else { 0 };
    Ok(Tiles {
        columns,
        rows,
        update,
        size_bytes,
        uniform,
    })
}
#[derive(Default, Clone, Debug)]
pub struct Quant {
    pub base: i32,
    pub deltas: [i32; 5],
    pub matrix: Option<[u32; 3]>,
    pub update_map: bool,
    pub temporal: bool,
    pub update_data: bool,
    pub segmented: bool,
    pub features: [[Option<i32>; 8]; 8],
    pub delta_q: Option<u32>,
    pub delta_lf: Option<(u32, bool)>,
    pub lossless: bool,
}
fn quant(
    r: &mut Reader<'_, '_, '_>,
    s: &Sequence,
    prev: Option<&Saved>,
    copy: bool,
) -> Result<Quant> {
    let mut q = Quant {
        base: r.n(8)? as i32,
        ..Quant::default()
    };
    let delta = |r: &mut Reader<'_, '_, '_>| -> Result<i32> {
        if r.bit()? {
            r.signed(7)
        } else {
            Ok(0)
        }
    };
    q.deltas[0] = delta(r)?;
    if !s.mono {
        let different = s.separate_uv && r.bit()?;
        q.deltas[1] = delta(r)?;
        q.deltas[2] = delta(r)?;
        q.deltas[3] = if different { delta(r)? } else { q.deltas[1] };
        q.deltas[4] = if different { delta(r)? } else { q.deltas[2] };
    }
    if r.bit()? {
        let y = r.n(4)?;
        let u = r.n(4)?;
        q.matrix = Some([y, u, if s.separate_uv { r.n(4)? } else { u }])
    }
    q.segmented = r.bit()?;
    if q.segmented {
        q.update_map = prev.is_none() || r.bit()?;
        q.temporal = prev.is_some() && q.update_map && r.bit()?;
        q.update_data = prev.is_none() || r.bit()?;
        if q.update_data {
            for row in &mut q.features {
                for (j, v) in row.iter_mut().enumerate() {
                    if r.bit()? {
                        *v = Some(match j {
                            0 => r.signed(9)?.clamp(-255, 255),
                            1..=4 => r.signed(7)?.clamp(-63, 63),
                            5 => r.n(3)? as i32,
                            _ => 0,
                        })
                    }
                }
            }
        } else if let Some(p) = prev {
            q.features = p.features
        }
    }
    if q.base > 0 && r.bit()? {
        q.delta_q = Some(r.n(2)?);
        if !copy && r.bit()? {
            q.delta_lf = Some((r.n(2)?, r.bit()?))
        }
    }
    q.lossless = q.deltas == [0; 5]
        && q.features
            .iter()
            .all(|row| q.base + row[0].unwrap_or(0) <= 0);
    Ok(q)
}
#[derive(Default, Clone, Debug)]
pub struct Filters {
    pub levels: [u32; 4],
    pub sharpness: u32,
    pub enabled: bool,
    pub updated: bool,
    pub deltas: [i32; 10],
    pub damping: u32,
    pub strengths: Vec<[u32; 4]>,
    pub restoration: [u32; 3],
    pub units: [u32; 3],
}
fn filters(
    r: &mut Reader<'_, '_, '_>,
    s: &Sequence,
    p: Option<&Saved>,
    lossless: bool,
    scaled: bool,
    copy: bool,
) -> Result<Filters> {
    let mut f = Filters {
        deltas: [1, 0, 0, 0, -1, 0, -1, -1, 0, 0],
        damping: 3,
        ..Filters::default()
    };
    if !copy && !lossless {
        if let Some(prev) = p {
            f.deltas = prev.deltas
        }
        f.levels[0] = r.n(6)?;
        f.levels[1] = r.n(6)?;
        if !s.mono && f.levels[..2] != [0, 0] {
            f.levels[2] = r.n(6)?;
            f.levels[3] = r.n(6)?
        }
        f.sharpness = r.n(3)?;
        f.enabled = r.bit()?;
        f.updated = f.enabled && r.bit()?;
        if f.updated {
            for v in &mut f.deltas {
                if r.bit()? {
                    *v = r.signed(7)?
                }
            }
        }
        if s.cdef {
            f.damping = 3 + r.n(2)?;
            for _ in 0..(1 << r.n(2)?) {
                let mut pair = [0; 4];
                for i in [0, 2] {
                    if i == 2 && s.mono {
                        break;
                    }
                    pair[i] = r.n(4)?;
                    let k = r.n(2)?;
                    pair[i + 1] = if k == 3 { 4 } else { k }
                }
                r.l.add(&mut f.strengths, pair)?
            }
        }
    }
    if !copy && s.restore && (!lossless || scaled) {
        for i in 0..if s.mono { 1 } else { 3 } {
            f.restoration[i] = r.n(2)?
        }
        if f.restoration != [0; 3] {
            let mut shift = r.n(1)?;
            if s.large {
                shift += 1
            } else if shift != 0 {
                shift += r.n(1)?
            }
            let uv = s.x && s.y && f.restoration[1..] != [0, 0] && r.bit()?;
            let size = 64 << shift;
            f.units = [size, size >> u32::from(uv), size >> u32::from(uv)]
        }
    }
    Ok(f)
}
#[derive(Default, Clone, Debug)]
pub struct Grain {
    pub seed: u32,
    pub source: Option<u32>,
    pub points: [Vec<(u32, u32)>; 3],
    pub from_luma: bool,
    pub scaling: u32,
    pub lag: u32,
    pub coeffs: [Vec<i32>; 3],
    pub shift: u32,
    pub scale_shift: u32,
    pub chroma: [[u32; 3]; 2],
    pub overlap: bool,
    pub clip: bool,
}
fn grain(
    r: &mut Reader<'_, '_, '_>,
    s: &Sequence,
    inter: bool,
    state: &State,
    refs: &[usize; 7],
) -> Result<Option<Grain>> {
    if !s.grain || !r.bit()? {
        return Ok(None);
    }
    let seed = r.n(16)?;
    if inter && !r.bit()? {
        let i = r.n(3)?;
        require(refs.contains(&(i as usize)))?;
        let mut g = state
            .get(i as usize)?
            .grain
            .clone()
            .ok_or(Error::Reference)?;
        g.seed = seed;
        g.source = Some(i);
        return Ok(Some(g));
    }
    let mut g = Grain {
        seed,
        ..Grain::default()
    };
    for plane in 0..3 {
        if plane == 1 {
            g.from_luma = !s.mono && r.bit()?;
            if s.mono || g.from_luma || s.x && s.y && g.points[0].is_empty() {
                break;
            }
        }
        let n = r.n(4)?;
        require(n <= if plane == 0 { 14 } else { 10 })?;
        let mut last = None;
        for _ in 0..n {
            let x = r.n(8)?;
            require(last.is_none_or(|v| v < x))?;
            last = Some(x);
            let y = r.n(8)?;
            r.l.add(&mut g.points[plane], (x, y))?
        }
    }
    if s.x && s.y {
        require(g.points[1].is_empty() == g.points[2].is_empty())?
    }
    g.scaling = r.n(2)? + 8;
    g.lag = r.n(2)?;
    let count = 2 * g.lag * (g.lag + 1);
    for i in 0..3 {
        if !g.points[i].is_empty() || i != 0 && g.from_luma {
            for _ in 0..count + u32::from(i != 0 && !g.points[0].is_empty()) {
                let v = r.n(8)? as i32 - 128;
                r.l.add(&mut g.coeffs[i], v)?
            }
        }
    }
    g.shift = r.n(2)? + 6;
    g.scale_shift = r.n(2)?;
    for i in 0..2 {
        if !g.points[i + 1].is_empty() {
            g.chroma[i] = [r.n(8)?, r.n(8)?, r.n(9)?]
        }
    }
    g.overlap = r.bit()?;
    g.clip = r.bit()?;
    Ok(Some(g))
}
const IDENTITY: [i32; 6] = [0, 0, 65536, 0, 0, 65536];
fn motion_value(
    r: &mut Reader<'_, '_, '_>,
    index: usize,
    translation: bool,
    hp: bool,
    old: i32,
) -> Result<i32> {
    let (bits, prec) = if index >= 2 {
        (12, 15)
    } else if translation {
        (8 + u32::from(hp), 2 + u32::from(hp))
    } else {
        (12, 6)
    };
    let unit = 1i32 << bits;
    let span = 2 * unit as u32 + 1;
    let delta = 16 - prec;
    let origin = IDENTITY[index];
    let pivot = ((old - origin) >> delta) + unit;
    require((0..span as i32).contains(&pivot))?;
    let mut base = 0;
    let mut width = 3;
    let encoded = loop {
        let group = 1 << width;
        if span - base <= 3 * group {
            break base + r.ns(span - base)?;
        }
        if !r.bit()? {
            break base + r.n(width)?;
        }
        if base > 0 {
            width += 1
        }
        base += group
    } as i32;
    let rev = 2 * pivot > span as i32;
    let anchor = if rev { span as i32 - 1 - pivot } else { pivot };
    let centered = if encoded > 2 * anchor {
        encoded
    } else if encoded % 2 == 0 {
        anchor + encoded / 2
    } else {
        anchor - (encoded + 1) / 2
    };
    let value = if rev {
        unit - centered
    } else {
        centered - unit
    };
    Ok(origin + (value << delta))
}
fn global(r: &mut Reader<'_, '_, '_>, prev: Option<&Saved>, hp: bool) -> Result<[[i32; 6]; 7]> {
    let mut out = [IDENTITY; 7];
    for (i, m) in out.iter_mut().enumerate() {
        if !r.bit()? {
            continue;
        }
        let rotate = r.bit()?;
        let translation = !rotate && r.bit()?;
        let old = prev.map_or(IDENTITY, |p| p.motion[i]);
        for j in [2, 3, 4, 5, 0, 1] {
            if j >= 2 && translation {
                continue;
            }
            if j >= 4 && rotate {
                m[j] = if j == 4 { -m[3] } else { m[2] }
            } else {
                m[j] = motion_value(r, j, translation, hp, old[j])?
            }
        }
    }
    Ok(out)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Key,
    Inter,
    IntraOnly,
    Switch,
}
#[derive(Debug, Clone, Default)]
pub struct Header {
    pub existing: Option<usize>,
    pub kind: Kind,
    pub show: bool,
    pub showable: bool,
    pub presentation: Option<u32>,
    pub removal: Vec<(usize, u32)>,
    pub resilient: bool,
    pub disable_cdf: bool,
    pub screen: bool,
    pub integer: bool,
    pub id: u32,
    pub hint: u32,
    pub primary: u32,
    pub refresh: u32,
    pub refs: [usize; 7],
    pub width: u32,
    pub upscaled: u32,
    pub height: u32,
    pub render: [u32; 2],
    pub denominator: u32,
    pub copy: bool,
    pub precision: bool,
    pub interpolation: u32,
    pub switchable: bool,
    pub ref_mvs: bool,
    pub disable_end: bool,
    pub tiles: Tiles,
    pub quant: Quant,
    pub filters: Filters,
    pub tx_select: bool,
    pub compound: bool,
    pub skip: bool,
    pub warped: bool,
    pub reduced_tx: bool,
    pub motion: [[i32; 6]; 7],
    pub grain: Option<Grain>,
    pub header_bits: usize,
    pub payload_start: usize,
}
#[derive(Clone, Debug)]
struct Saved {
    kind: Kind,
    showable: bool,
    id: u32,
    hint: u32,
    width: u32,
    upscaled: u32,
    height: u32,
    render: [u32; 2],
    grain: Option<Grain>,
    motion: [[i32; 6]; 7],
    features: [[Option<i32>; 8]; 8],
    deltas: [i32; 10],
}
#[derive(Clone, Debug, Default)]
pub struct State {
    slots: [Option<Saved>; 8],
}
impl State {
    fn get(&self, i: usize) -> Result<&Saved> {
        self.slots
            .get(i)
            .and_then(Option::as_ref)
            .ok_or(Error::Reference)
    }
    fn update(&mut self, h: &Header) {
        for (i, p) in self.slots.iter_mut().enumerate() {
            if h.refresh & (1 << i) != 0 {
                *p = Some(Saved {
                    kind: h.kind,
                    showable: h.showable,
                    id: h.id,
                    hint: h.hint,
                    width: h.width,
                    upscaled: h.upscaled,
                    height: h.height,
                    render: h.render,
                    grain: h.grain.clone(),
                    motion: h.motion,
                    features: h.quant.features,
                    deltas: h.filters.deltas,
                })
            }
        }
    }
}
fn relative(hint: u32, now: u32, bits: u32) -> i32 {
    if bits == 0 {
        return 0;
    }
    let span = 1i32 << bits;
    let diff = hint as i32 - now as i32;
    (diff + span / 2).rem_euclid(span) - span / 2
}
fn short_refs(state: &State, last: usize, gold: usize, hint: u32, bits: u32) -> Result<[usize; 7]> {
    let mut used = [false; 8];
    used[last] = true;
    used[gold] = true;
    let dist = std::array::from_fn::<_, 8, _>(|i| {
        relative(state.slots[i].as_ref().map_or(0, |f| f.hint), hint, bits)
    });
    require(dist[last] < 0 && dist[gold] < 0)?;
    let mut out = [8; 7];
    out[0] = last;
    out[3] = gold;
    for i in [6, 4, 5] {
        if out[i] != 8 {
            continue;
        }
        let backward = matches!(i, 4..=6) && !used.iter().all(|x| *x);
        let options = (0..8).filter(|&j| !used[j] && dist[j] >= 0);
        let pick = if !backward {
            None
        } else if i == 6 {
            options.max_by_key(|&j| dist[j])
        } else {
            options.min_by_key(|&j| dist[j])
        };
        if let Some(j) = pick {
            used[j] = true;
            out[i] = j
        }
    }
    let first = (0..8).min_by_key(|&i| dist[i]).ok_or(Error::Reference)?;
    for v in &mut out {
        if *v == 8 {
            *v = (0..8)
                .filter(|&i| !used[i] && dist[i] < 0)
                .max_by_key(|&i| dist[i])
                .unwrap_or(first);
            used[*v] = true
        }
    }
    Ok(out)
}
fn presentation(r: &mut Reader<'_, '_, '_>, s: &Sequence) -> Result<Option<u32>> {
    if let Some(m) = s.model {
        if s.timing.is_some_and(|t| t.2.is_none()) {
            return Ok(Some(r.n(m.presentation)?));
        }
    }
    Ok(None)
}
fn allow_skip(s: &Sequence, h: &Header, state: &State) -> Result<bool> {
    if s.hint_bits == 0 || !h.compound {
        return Ok(false);
    }
    let mut past = None;
    let mut future = false;
    let mut hints = [0; 7];
    for (i, &slot) in h.refs.iter().enumerate() {
        let v = state.get(slot)?.hint;
        hints[i] = v;
        let d = relative(v, h.hint, s.hint_bits);
        future |= d > 0;
        if d < 0 && past.is_none_or(|p| relative(v, p, s.hint_bits) > 0) {
            past = Some(v)
        }
    }
    Ok(past.is_some_and(|p| future || hints.iter().any(|&x| relative(x, p, s.hint_bits) < 0)))
}
fn selected(r: &mut Reader<'_, '_, '_>, fixed: Option<bool>) -> Result<bool> {
    match fixed {
        None => r.bit(),
        Some(x) => Ok(x),
    }
}
/// Commit returned reference state only after the caller accepts the frame.
pub fn frame_header(
    o: Obu<'_>,
    s: &Sequence,
    old: &State,
    l: &mut Limits<'_>,
) -> Result<(Header, State)> {
    require(
        matches!(o.kind, 3 | 6 | 7)
            && o.temporal < 8
            && o.spatial < 4
            && s.id_bits <= 16
            && s.delta_bits <= s.id_bits
            && s.hint_bits <= 8
            && s.width_bits <= 16
            && s.height_bits <= 16
            && (1..=65536).contains(&s.width)
            && (1..=65536).contains(&s.height),
    )?;
    let mut r = Bits::new(o.payload, l)?;
    let mut state = old.clone();
    let mut h = Header {
        primary: 7,
        motion: [IDENTITY; 7],
        ..Header::default()
    };
    if !s.reduced && r.bit()? {
        let i = r.n(3)? as usize;
        require(o.kind != 6)?;
        let f = state.get(i)?;
        require(f.showable)?;
        h.existing = Some(i);
        h.presentation = presentation(&mut r, s)?;
        if s.id_bits > 0 {
            require(r.n(s.id_bits)? == f.id)?
        }
        h.kind = f.kind;
        h.id = f.id;
        h.hint = f.hint;
        h.show = true;
        h.upscaled = f.upscaled;
        h.width = f.width;
        h.height = f.height;
        h.render = f.render;
        h.grain = f.grain.clone();
        h.motion = f.motion;
        h.quant.features = f.features;
        h.filters.deltas = f.deltas;
        if h.kind == Kind::Key {
            h.refresh = 255;
            state.update(&h)
        }
        h.header_bits = r.at;
        r.finish(true)?;
        h.payload_start = r.at / 8;
        return Ok((h, state));
    }
    h.kind = if s.reduced {
        Kind::Key
    } else {
        [Kind::Key, Kind::Inter, Kind::IntraOnly, Kind::Switch][r.n(2)? as usize]
    };
    let intra = matches!(h.kind, Kind::Key | Kind::IntraOnly);
    h.show = s.reduced || r.bit()?;
    if h.show {
        h.presentation = presentation(&mut r, s)?;
        h.showable = h.kind != Kind::Key
    } else {
        h.showable = r.bit()?
    }
    let key = h.kind == Kind::Key && h.show;
    h.resilient = key || h.kind == Kind::Switch || r.bit()?;
    if key {
        state = State::default()
    }
    h.disable_cdf = r.bit()?;
    h.screen = selected(&mut r, s.screen)?;
    h.integer = (h.screen && selected(&mut r, s.integer)?) || intra;
    h.id = r.n(s.id_bits)?;
    if s.id_bits != 0 {
        let modulus = 1u32 << s.id_bits;
        for slot in &mut state.slots {
            if slot
                .as_ref()
                .is_some_and(|p| (modulus + h.id - p.id % modulus) % modulus > 1 << s.delta_bits)
            {
                *slot = None
            }
        }
    }
    let resize = h.kind == Kind::Switch || !s.reduced && r.bit()?;
    h.hint = r.n(s.hint_bits)?;
    if !intra && !h.resilient {
        h.primary = r.n(3)?
    }
    if let Some(m) = s.model {
        if r.bit()? {
            for (i, p) in s.points.iter().enumerate() {
                r.l.step()?;
                if p.delays.is_some()
                    && (p.id == 0
                        || p.id & (1 << o.temporal) != 0 && p.id & (256 << o.spatial) != 0)
                {
                    let t = r.n(m.removal)?;
                    r.l.add(&mut h.removal, (i, t))?
                }
            }
        }
    }
    h.refresh = if key || h.kind == Kind::Switch {
        255
    } else {
        r.n(8)?
    };
    require(h.kind != Kind::IntraOnly || h.refresh != 255)?;
    if (!intra || h.refresh != 255) && h.resilient && s.hint_bits > 0 {
        for slot in &mut state.slots {
            let hint = r.n(s.hint_bits)?;
            if slot.as_ref().is_some_and(|p| p.hint != hint) {
                *slot = None
            }
        }
    }
    if !intra {
        let short = s.hint_bits > 0 && r.bit()?;
        if short {
            h.refs = short_refs(
                &state,
                r.n(3)? as usize,
                r.n(3)? as usize,
                h.hint,
                s.hint_bits,
            )?
        }
        for i in &mut h.refs {
            if !short {
                *i = r.n(3)? as usize
            }
            let f = state.get(*i)?;
            if s.id_bits != 0 {
                let delta = r.n(s.delta_bits)? + 1;
                let modulus = 1 << s.id_bits;
                require(f.id == (h.id + modulus - delta) % modulus)?
            }
        }
    }
    if !intra && resize && !h.resilient {
        for i in h.refs {
            if r.bit()? {
                let prev = state.get(i)?;
                h.upscaled = prev.upscaled;
                h.height = prev.height;
                h.render = prev.render;
                break;
            }
        }
    }
    let inherited = h.upscaled != 0;
    if !inherited {
        (h.upscaled, h.height) = if resize {
            (r.n(s.width_bits)? + 1, r.n(s.height_bits)? + 1)
        } else {
            (s.width, s.height)
        }
    }
    require(h.upscaled <= s.width && h.height <= s.height)?;
    h.denominator = if s.superres && r.bit()? {
        9 + r.n(3)?
    } else {
        8
    };
    h.width = (h.upscaled * 8 + h.denominator / 2) / h.denominator;
    if !inherited {
        h.render = if r.bit()? {
            [r.n(16)? + 1, r.n(16)? + 1]
        } else {
            [h.upscaled, h.height]
        }
    }
    if intra {
        h.copy = h.screen && h.width == h.upscaled && r.bit()?
    } else {
        h.precision = !h.integer && r.bit()?;
        h.interpolation = if r.bit()? { 4 } else { r.n(2)? };
        h.switchable = r.bit()?;
        h.ref_mvs = !h.resilient && s.ref_mvs && r.bit()?
    }
    h.disable_end = s.reduced || h.disable_cdf || r.bit()?;
    let prev = if h.primary < 7 {
        Some(state.get(h.refs[h.primary as usize])?)
    } else {
        None
    };
    h.tiles = tiles(&mut r, h.width, h.height, s.large)?;
    h.quant = quant(&mut r, s, prev, h.copy)?;
    h.filters = filters(
        &mut r,
        s,
        prev,
        h.quant.lossless,
        h.width != h.upscaled,
        h.copy,
    )?;
    h.tx_select = !h.quant.lossless && r.bit()?;
    h.compound = !intra && r.bit()?;
    h.skip = allow_skip(s, &h, &state)? && r.bit()?;
    h.warped = !intra && !h.resilient && s.warped && r.bit()?;
    h.reduced_tx = r.bit()?;
    if !intra {
        h.motion = global(&mut r, prev, h.precision)?
    }
    if h.show || h.showable {
        h.grain = grain(&mut r, s, h.kind == Kind::Inter, &state, &h.refs)?
    }
    h.header_bits = r.at;
    r.finish(o.kind != 6)?;
    h.payload_start = r.at / 8;
    state.update(&h);
    Ok((h, state))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn l() -> Limits<'static> {
        Limits {
            count: 256,
            bytes: 1024,
            work: 4096,
            stop: &|| false,
        }
    }
    #[test]
    fn filter_and_grain_condition_bits() {
        let mut limits = l();
        let mut r = Bits::new(&[0; 64], &mut limits).unwrap();
        let s = Sequence {
            restore: true,
            cdef: true,
            ..Sequence::default()
        };
        let f = filters(&mut r, &s, None, false, false, false).unwrap();
        assert_eq!(r.at, 38);
        assert_eq!(f.strengths, [[0; 4]]);
        let mut data = [0u8; 32];
        data[0] = 128;
        let mut r = Bits::new(&data, &mut limits).unwrap();
        let g = grain(
            &mut r,
            &Sequence {
                grain: true,
                mono: true,
                ..s
            },
            false,
            &State::default(),
            &[0; 7],
        )
        .unwrap()
        .unwrap();
        assert_eq!((g.scaling, g.shift, r.at), (8, 6, 31));
        let mut r = Bits::new(&[0xff; 2], &mut limits).unwrap();
        assert!(grain(
            &mut r,
            &Sequence {
                grain: true,
                ..Sequence::default()
            },
            false,
            &State::default(),
            &[0; 7]
        )
        .is_err())
    }
    #[test]
    fn segmentation_and_motion() {
        let mut limits = l();
        let mut r = Bits::new(&[0, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &mut limits).unwrap();
        let q = quant(
            &mut r,
            &Sequence {
                mono: true,
                ..Sequence::default()
            },
            None,
            false,
        )
        .unwrap();
        assert!(q.segmented && q.update_data);
        assert_eq!(q.features[0][0], Some(0));
        let mut r = Bits::new(&[0; 20], &mut limits).unwrap();
        for i in 0..6 {
            assert_eq!(
                motion_value(&mut r, i, false, false, IDENTITY[i]).unwrap(),
                IDENTITY[i]
            )
        }
        assert_eq!(relative(0, 255, 8), 1);
        assert_eq!(relative(128, 0, 8), -128)
    }
}
