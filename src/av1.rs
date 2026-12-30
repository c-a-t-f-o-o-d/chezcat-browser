//! AV1 low-overhead and Annex B framing, sequence state and uncompressed headers.
#![allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Invalid,
    Limit,
    Cancelled,
    Reference,
    Unsupported,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Limits<'a> {
    pub bytes: usize,
    pub count: usize,
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Limits<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    fn add<T>(&mut self, v: &mut Vec<T>, t: T) -> Result<()> {
        self.step()?;
        if v.len() >= self.count {
            return Err(Error::Limit);
        }
        v.try_reserve(1).map_err(|_| Error::Limit)?;
        v.push(t);
        Ok(())
    }
}
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}
fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = s.split_at_checked(n).ok_or(Error::Truncated)?;
    *s = b;
    Ok(a)
}
fn leb(s: &mut &[u8]) -> Result<usize> {
    let mut x = 0u64;
    for i in 0..8 {
        let v = take(s, 1)?[0];
        x |= u64::from(v & 127) << (i * 7);
        if v < 128 {
            return Ok(u32::try_from(x).map_err(|_| Error::Invalid)? as usize);
        }
    }
    Err(Error::Invalid)
}
fn sized<'a>(s: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = leb(s)?;
    take(s, n)
}
#[derive(Debug, Clone, Copy)]
pub struct Obu<'a> {
    pub kind: u8,
    pub temporal: u8,
    pub spatial: u8,
    pub extended: bool,
    pub sized: bool,
    pub payload: &'a [u8],
}
fn one<'a>(s: &mut &'a [u8], external: bool) -> Result<Obu<'a>> {
    let h = take(s, 1)?[0];
    require(h & 129 == 0)?;
    let kind = (h >> 3) & 15;
    let extended = h & 4 != 0;
    let sized_flag = h & 2 != 0;
    let ext = if extended { take(s, 1)?[0] } else { 0 };
    require(ext & 7 == 0 && (external || sized_flag))?;
    let data = if sized_flag {
        sized(s)?
    } else {
        take(s, s.len())?
    };
    require(kind != 2 || data.is_empty())?;
    Ok(Obu {
        kind,
        temporal: ext >> 5,
        spatial: (ext >> 3) & 3,
        extended,
        sized: sized_flag,
        payload: data,
    })
}
pub fn units<'a>(mut s: &'a [u8], external: bool, l: &mut Limits<'_>) -> Result<Vec<Obu<'a>>> {
    if s.len() > l.bytes {
        return Err(Error::Limit);
    }
    let mut v = vec![];
    while !s.is_empty() {
        l.add(&mut v, one(&mut s, external)?)?
    }
    Ok(v)
}
#[derive(Debug)]
pub struct Temporal<'a> {
    pub frames: Vec<Vec<Obu<'a>>>,
}
pub fn temporal<'a>(
    mut s: &'a [u8],
    annex_b: bool,
    l: &mut Limits<'_>,
) -> Result<Vec<Temporal<'a>>> {
    if s.len() > l.bytes {
        return Err(Error::Limit);
    }
    let mut out = vec![];
    if annex_b {
        while !s.is_empty() {
            let mut t = sized(&mut s)?;
            let mut frames = vec![];
            while !t.is_empty() {
                let mut f = sized(&mut t)?;
                let mut v = vec![];
                while !f.is_empty() {
                    let mut data = sized(&mut f)?;
                    let a = one(&mut data, true)?;
                    require(data.is_empty())?;
                    l.add(&mut v, a)?
                }
                require(!v.is_empty())?;
                l.add(&mut frames, v)?
            }
            require(!frames.is_empty())?;
            l.add(&mut out, Temporal { frames })?
        }
    } else {
        let mut frames = vec![];
        let mut current = vec![];
        let mut seen = false;
        for a in units(s, false, l)? {
            if a.kind == 2 || seen && matches!(a.kind, 3 | 6) {
                if !current.is_empty() {
                    l.add(&mut frames, std::mem::take(&mut current))?
                }
                seen = false
            }
            if a.kind == 2 && !frames.is_empty() {
                l.add(
                    &mut out,
                    Temporal {
                        frames: std::mem::take(&mut frames),
                    },
                )?
            }
            seen |= matches!(a.kind, 3 | 6);
            l.add(&mut current, a)?
        }
        if !current.is_empty() {
            l.add(&mut frames, current)?
        }
        if !frames.is_empty() {
            l.add(&mut out, Temporal { frames })?
        }
    }
    Ok(out)
}
struct Bits<'a, 'b, 'c> {
    s: &'a [u8],
    at: usize,
    l: &'b mut Limits<'c>,
}
impl<'a, 'b, 'c> Bits<'a, 'b, 'c> {
    fn new(s: &'a [u8], l: &'b mut Limits<'c>) -> Result<Self> {
        l.step()?;
        if s.len() > l.bytes || s.len() > usize::MAX / 8 {
            return Err(Error::Limit);
        }
        Ok(Self { s, at: 0, l })
    }
    fn n(&mut self, n: u32) -> Result<u32> {
        self.l.step()?;
        require(n <= 32)?;
        let end = self.at.checked_add(n as usize).ok_or(Error::Limit)?;
        if end > self.s.len() * 8 {
            return Err(Error::Truncated);
        }
        let mut x = 0;
        while self.at < end {
            x = (x << 1) | u32::from((self.s[self.at / 8] >> (7 - self.at % 8)) & 1);
            self.at += 1
        }
        Ok(x)
    }
    fn bit(&mut self) -> Result<bool> {
        Ok(self.n(1)? != 0)
    }
    fn signed(&mut self, n: u32) -> Result<i32> {
        require(n > 0 && n <= 32)?;
        Ok(((self.n(n)? << (32 - n)) as i32) >> (32 - n))
    }
    fn uv(&mut self) -> Result<u32> {
        let mut n = 0;
        while !self.bit()? {
            n += 1;
            if n == 32 {
                return Ok(u32::MAX);
            }
        }
        Ok((1u32 << n) - 1 + self.n(n)?)
    }
    fn ns(&mut self, n: u32) -> Result<u32> {
        require(n > 0 && n < 1 << 30)?;
        let w = 32 - n.leading_zeros();
        let cut = (1 << w) - n;
        let v = self.n(w - 1)?;
        Ok(if v < cut { v } else { 2 * v - cut + self.n(1)? })
    }
    fn finish(&mut self, trailing: bool) -> Result<()> {
        if trailing {
            require(self.bit()?)?
        }
        while self.at % 8 != 0 || trailing && self.at < self.s.len() * 8 {
            require(!self.bit()?)?
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Model {
    pub delay: u32,
    pub tick: u32,
    pub removal: u32,
    pub presentation: u32,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Operating {
    pub id: u32,
    pub level: u32,
    pub high_tier: bool,
    pub delays: Option<(u32, u32, bool)>,
    pub initial: Option<u32>,
}
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    pub profile: u32,
    pub still: bool,
    pub reduced: bool,
    pub timing: Option<(u32, u32, Option<u32>)>,
    pub model: Option<Model>,
    pub points: Vec<Operating>,
    pub width_bits: u32,
    pub height_bits: u32,
    pub width: u32,
    pub height: u32,
    pub delta_bits: u32,
    pub id_bits: u32,
    pub large: bool,
    pub filter_intra: bool,
    pub edge: bool,
    pub inter_intra: bool,
    pub masked: bool,
    pub warped: bool,
    pub dual: bool,
    pub hint_bits: u32,
    pub joint: bool,
    pub ref_mvs: bool,
    pub screen: Option<bool>,
    pub integer: Option<bool>,
    pub superres: bool,
    pub cdef: bool,
    pub restore: bool,
    pub depth: u32,
    pub mono: bool,
    pub color: [u32; 3],
    pub full: bool,
    pub x: bool,
    pub y: bool,
    pub position: u32,
    pub separate_uv: bool,
    pub grain: bool,
}
fn choice(r: &mut Bits<'_, '_, '_>) -> Result<Option<bool>> {
    if r.bit()? {
        Ok(None)
    } else {
        Ok(Some(r.bit()?))
    }
}
pub fn sequence(data: &[u8], l: &mut Limits<'_>) -> Result<Sequence> {
    let mut r = Bits::new(data, l)?;
    let mut s = Sequence {
        profile: r.n(3)?,
        still: r.bit()?,
        reduced: r.bit()?,
        ..Sequence::default()
    };
    require(s.profile <= 2 && (!s.reduced || s.still))?;
    if s.reduced {
        let level = r.n(5)?;
        r.l.add(
            &mut s.points,
            Operating {
                level,
                ..Operating::default()
            },
        )?
    } else {
        if r.bit()? {
            let tick = r.n(32)?;
            let scale = r.n(32)?;
            require(tick > 0 && scale > 0)?;
            let interval = if r.bit()? {
                Some(r.uv()?.checked_add(1).ok_or(Error::Invalid)?)
            } else {
                None
            };
            s.timing = Some((tick, scale, interval));
            if r.bit()? {
                let m = Model {
                    delay: r.n(5)? + 1,
                    tick: r.n(32)?,
                    removal: r.n(5)? + 1,
                    presentation: r.n(5)? + 1,
                };
                require(m.tick > 0)?;
                s.model = Some(m)
            }
        }
        let display = r.bit()?;
        for _ in 0..=r.n(5)? {
            let mut op = Operating {
                id: r.n(12)?,
                level: r.n(5)?,
                ..Operating::default()
            };
            op.high_tier = op.level > 7 && r.bit()?;
            if let Some(m) = s.model {
                if r.bit()? {
                    op.delays = Some((r.n(m.delay)?, r.n(m.delay)?, r.bit()?))
                }
            }
            if display && r.bit()? {
                op.initial = Some(r.n(4)? + 1)
            }
            r.l.add(&mut s.points, op)?
        }
    }
    s.width_bits = r.n(4)? + 1;
    s.height_bits = r.n(4)? + 1;
    s.width = r.n(s.width_bits)? + 1;
    s.height = r.n(s.height_bits)? + 1;
    if !s.reduced && r.bit()? {
        s.delta_bits = r.n(4)? + 2;
        s.id_bits = s.delta_bits + r.n(3)? + 1;
        require(s.id_bits <= 16)?
    }
    s.large = r.bit()?;
    s.filter_intra = r.bit()?;
    s.edge = r.bit()?;
    if !s.reduced {
        s.inter_intra = r.bit()?;
        s.masked = r.bit()?;
        s.warped = r.bit()?;
        s.dual = r.bit()?;
        let hints = r.bit()?;
        s.joint = hints && r.bit()?;
        s.ref_mvs = hints && r.bit()?;
        s.screen = choice(&mut r)?;
        if s.screen != Some(false) {
            s.integer = choice(&mut r)?
        }
        if hints {
            s.hint_bits = r.n(3)? + 1
        }
    }
    s.superres = r.bit()?;
    s.cdef = r.bit()?;
    s.restore = r.bit()?;
    s.depth = if !r.bit()? {
        8
    } else if s.profile == 2 && r.bit()? {
        12
    } else {
        10
    };
    s.mono = s.profile != 1 && r.bit()?;
    s.color = if r.bit()? {
        [r.n(8)?, r.n(8)?, r.n(8)?]
    } else {
        [2; 3]
    };
    if s.mono {
        s.full = r.bit()?;
        s.x = true;
        s.y = true
    } else {
        if s.color == [1, 13, 0] {
            s.full = true;
            require(s.profile == 1 || s.profile == 2 && s.depth == 12)?
        } else {
            s.full = r.bit()?;
            (s.x, s.y) = match s.profile {
                0 => (true, true),
                1 => (false, false),
                _ if s.depth == 12 => {
                    let x = r.bit()?;
                    (x, x && r.bit()?)
                }
                _ => (true, false),
            };
            if s.x && s.y {
                s.position = r.n(2)?;
                require(s.position != 3)?
            }
            require(s.color[2] != 0 || !s.x && !s.y)?
        }
        s.separate_uv = r.bit()?
    }
    s.grain = r.bit()?;
    r.finish(true)?;
    Ok(s)
}
#[derive(Debug)]
pub struct Config<'a> {
    pub profile: u8,
    pub level: u8,
    pub tier: bool,
    pub depth: u8,
    pub mono: bool,
    pub x: bool,
    pub y: bool,
    pub position: u8,
    pub delay: Option<u8>,
    pub obus: Vec<Obu<'a>>,
}
pub fn config<'a>(mut data: &'a [u8], l: &mut Limits<'_>) -> Result<Config<'a>> {
    let h = take(&mut data, 4)?;
    let v = h[2];
    require(
        h[0] == 129
            && h[1] >> 5 <= 2
            && h[3] & 224 == 0
            && (h[3] & 16 != 0 || h[3] & 15 == 0)
            && v & 96 != 32
            && (v & 32 == 0 || h[1] >> 5 == 2),
    )?;
    let obus = units(data, false, l)?;
    for (i, o) in obus.iter().enumerate() {
        l.step()?;
        require(matches!(o.kind, 5 | 15) || i == 0 && o.kind == 1)?
    }
    Ok(Config {
        profile: h[1] >> 5,
        level: h[1] & 31,
        tier: v & 128 != 0,
        depth: if v & 32 != 0 {
            12
        } else if v & 64 != 0 {
            10
        } else {
            8
        },
        mono: v & 16 != 0,
        x: v & 8 != 0,
        y: v & 4 != 0,
        position: v & 3,
        delay: (h[3] & 16 != 0).then_some((h[3] & 15) + 1),
        obus,
    })
}
#[derive(Debug)]
pub enum Metadata<'a> {
    Light(u32, u32),
    Mastering([u32; 10]),
    Country(u32, Option<u32>, &'a [u8]),
    Scalability {
        mode: u32,
        dimensions: Vec<(u32, u32)>,
        layers: Vec<u32>,
        groups: Vec<(u32, Vec<u32>)>,
    },
    Time {
        mode: u32,
        discontinuity: bool,
        dropped: bool,
        frames: u32,
        clock: [Option<u32>; 3],
        offset: i32,
    },
    Other(usize, &'a [u8]),
}
pub fn metadata<'a>(mut data: &'a [u8], l: &mut Limits<'_>) -> Result<Metadata<'a>> {
    let kind = leb(&mut data)?;
    let mut r = Bits::new(data, l)?;
    let result = match kind {
        1 => Metadata::Light(r.n(16)?, r.n(16)?),
        2 => {
            let mut fields = [0; 10];
            for (i, v) in fields.iter_mut().enumerate() {
                *v = r.n(if i < 8 { 16 } else { 32 })?
            }
            Metadata::Mastering(fields)
        }
        3 => {
            let mode = r.n(8)?;
            let (mut dimensions, mut layers, mut groups) = (vec![], vec![], vec![]);
            if mode == 14 {
                let n = r.n(2)? + 1;
                let flags = r.n(3)?;
                require(r.n(3)? == 0)?;
                if flags & 4 != 0 {
                    for _ in 0..n {
                        let pair = (r.n(16)?, r.n(16)?);
                        r.l.add(&mut dimensions, pair)?
                    }
                }
                if flags & 2 != 0 {
                    for _ in 0..n {
                        let x = r.n(8)?;
                        r.l.add(&mut layers, x)?
                    }
                }
                if flags & 1 != 0 {
                    for _ in 0..r.n(8)? {
                        let ty = r.n(5)?;
                        let mut refs = vec![];
                        for _ in 0..r.n(3)? {
                            let x = r.n(8)?;
                            r.l.add(&mut refs, x)?
                        }
                        r.l.add(&mut groups, (ty, refs))?
                    }
                }
            }
            Metadata::Scalability {
                mode,
                dimensions,
                layers,
                groups,
            }
        }
        4 => {
            let country = r.n(8)?;
            let ext = if country == 255 { Some(r.n(8)?) } else { None };
            let start = r.at / 8;
            let mut end = data.len();
            while end > start && data[end - 1] == 0 {
                r.l.step()?;
                end -= 1
            }
            require(end > start && data[end - 1] == 128)?;
            return Ok(Metadata::Country(country, ext, &data[start..end - 1]));
        }
        5 => {
            let mode = r.n(5)?;
            let full = r.bit()?;
            let discontinuity = r.bit()?;
            let dropped = r.bit()?;
            let frames = r.n(9)?;
            let mut clock = [None; 3];
            for (i, v) in clock.iter_mut().enumerate() {
                if !full && !r.bit()? {
                    break;
                }
                let t = r.n(if i == 2 { 5 } else { 6 })?;
                require(t < if i == 2 { 24 } else { 60 })?;
                *v = Some(t)
            }
            let n = r.n(5)?;
            let offset = if n == 0 { 0 } else { r.signed(n)? };
            Metadata::Time {
                mode,
                discontinuity,
                dropped,
                frames,
                clock,
                offset,
            }
        }
        _ => return Ok(Metadata::Other(kind, data)),
    };
    r.finish(true)?;
    Ok(result)
}
#[path = "av1_frame.rs"]
pub mod frame;
#[cfg(test)]
mod tests {
    use super::frame::*;
    use super::*;
    fn limits() -> Limits<'static> {
        Limits {
            bytes: 10000,
            count: 256,
            work: 100000,
            stop: &|| false,
        }
    }
    fn packed(bits: &str) -> Vec<u8> {
        let mut v = vec![];
        let mut n = 0;
        for b in bits
            .bytes()
            .filter(|c| matches!(c, b'0' | b'1'))
            .chain([b'1'])
        {
            if n % 8 == 0 {
                v.push(0u8)
            }
            v[n / 8] |= (b - b'0') << (7 - n % 8);
            n += 1
        }
        v
    }
    fn obu(payload: &[u8]) -> Obu<'_> {
        Obu {
            payload,
            kind: 3,
            temporal: 0,
            spatial: 0,
            extended: false,
            sized: true,
        }
    }
    fn still() -> Sequence {
        sequence(
            &packed("000 1 1 00000 0101 0101 111111 111111 000 000 0 1 0 1 0"),
            &mut limits(),
        )
        .unwrap()
    }
    #[test]
    fn reduced_still_header() {
        let s = still();
        assert_eq!(
            (s.width, s.height, s.depth, s.full, s.mono),
            (64, 64, 8, true, true)
        );
        let data = packed("0 0 0 1 00000000 000 0");
        let (h, _) = frame_header(obu(&data), &s, &State::default(), &mut limits()).unwrap();
        assert_eq!(h.kind, Kind::Key);
        assert_eq!(h.refresh, 255);
        assert!(h.quant.lossless);
        assert_eq!(h.tiles.columns, [1]);
        for i in 0..data.len() {
            assert!(frame_header(obu(&data[..i]), &s, &State::default(), &mut limits()).is_err())
        }
    }
    #[test]
    fn frame_types_and_reference_updates() {
        let s = Sequence {
            reduced: false,
            still: false,
            screen: Some(false),
            ..still()
        };
        let key = packed("0 00 1 1 0 0 1 00000000 000 0");
        let (_, refs) = frame_header(obu(&key), &s, &State::default(), &mut limits()).unwrap();
        let intra = packed("0 10 1 1 1 0 00000010 0 1 00000000 000 0");
        let (h, refs) = frame_header(obu(&intra), &s, &refs, &mut limits()).unwrap();
        assert_eq!(h.kind, Kind::IntraOnly);
        let existing = packed("1 001");
        let (h, _) = frame_header(obu(&existing), &s, &refs, &mut limits()).unwrap();
        assert_eq!(h.existing, Some(1));
        for (prefix, kind) in [
            ("0 01 1 1 1 0 00000001 000000000000000000000", Kind::Inter),
            ("0 11 1 1 000000000000000000000 111111 111111", Kind::Switch),
        ] {
            let bytes = packed(&format!("{prefix} 0 0 1 0 1 00000000 000 0 0 0000000"));
            let (h, _) = frame_header(obu(&bytes), &s, &refs, &mut limits()).unwrap();
            assert_eq!(h.kind, kind);
            assert_eq!(h.interpolation, 4);
            assert!(matches!(
                frame_header(obu(&bytes), &s, &State::default(), &mut limits()),
                Err(Error::Reference)
            ))
        }
    }
    #[test]
    fn layered_obus_and_annex_b() {
        let v = temporal(&[0x12, 0, 0x1e, 0x48, 1, 42, 0x12, 0], false, &mut limits()).unwrap();
        assert_eq!(v.len(), 2);
        let o = v[0].frames[0][1];
        assert_eq!((o.temporal, o.spatial, o.payload), (2, 1, [42].as_slice()));
        let t = temporal(&[4, 3, 2, 0x18, 9], true, &mut limits()).unwrap();
        assert_eq!(t[0].frames[0][0].payload, [9]);
        for invalid in [
            &[0x80][..],
            &[0x1e, 1, 0],
            &[0x12, 2, 0, 0],
            &[0x0a, 128],
            &[10, 255, 255, 255, 255, 255, 255, 255, 255],
        ] {
            assert!(units(invalid, false, &mut limits()).is_err())
        }
    }
    #[test]
    fn metadata_and_config() {
        assert!(matches!(
            metadata(&[1, 0, 10, 0, 5, 128], &mut limits()),
            Ok(Metadata::Light(10, 5))
        ));
        assert!(matches!(
            metadata(&[4, 255, 7, 99, 128], &mut limits()),
            Ok(Metadata::Country(255, Some(7), [99]))
        ));
        let c = config(&[129, 5, 12, 16], &mut limits()).unwrap();
        assert_eq!(c.delay, Some(1));
        assert!(c.x && c.y);
        assert!(config(&[129, 5, 12, 1], &mut limits()).is_err());
        assert!(metadata(&[1, 0, 0, 0, 0, 0], &mut limits()).is_err())
    }
    #[test]
    fn limits_and_reserved_values() {
        assert!(matches!(
            units(
                &[18, 0],
                false,
                &mut Limits {
                    count: 0,
                    ..limits()
                }
            ),
            Err(Error::Limit)
        ));
        assert!(matches!(
            sequence(
                &[0],
                &mut Limits {
                    stop: &|| true,
                    ..limits()
                }
            ),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            sequence(&[255], &mut limits()),
            Err(Error::Invalid)
        ));
        let s = Sequence {
            hint_bits: 99,
            ..still()
        };
        assert!(frame_header(obu(&[255]), &s, &State::default(), &mut limits()).is_err())
    }
}
