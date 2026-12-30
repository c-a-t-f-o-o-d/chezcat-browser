//! Vorbis I setup and packet decoding. Packet state is local to a logical stream.
#![allow(dead_code)]
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
#[path = "vorbis_ogg.rs"]
pub mod ogg;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Packet,
    End,
    Header,
    Book,
    Floor,
    Residue,
    Mapping,
    Range,
    Limit,
    Cancelled,
    Page,
    Checksum,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub entries: usize,
    pub cells: usize,
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    fn reserve(&mut self, n: usize) -> Result<()> {
        self.step()?;
        self.cells = self.cells.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
    fn add<T>(&mut self, v: &mut Vec<T>, x: T) -> Result<()> {
        if v.len() >= self.entries {
            return Err(Error::Limit);
        }
        self.reserve(1)?;
        v.try_reserve(1).map_err(|_| Error::Limit)?;
        v.push(x);
        Ok(())
    }
    fn check(&mut self, s: &[u8]) -> Result<()> {
        self.step()?;
        if s.len() > self.bytes || s.len() > usize::MAX / 8 {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
}
fn ilog(x: usize) -> usize {
    (usize::BITS - x.leading_zeros()) as usize
}
fn need(ok: bool, e: Error) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(e)
    }
}
struct Bits<'a> {
    s: &'a [u8],
    pos: usize,
}
impl<'a> Bits<'a> {
    fn header(s: &'a [u8], ty: u8, b: &mut Budget<'_>) -> Result<Self> {
        b.check(s)?;
        need(
            s.first() == Some(&ty) && s.get(1..7) == Some(b"vorbis"),
            Error::Header,
        )?;
        Ok(Self { s, pos: 56 })
    }
    fn n(&mut self, n: usize) -> Result<usize> {
        if n > usize::BITS as usize {
            return Err(Error::Range);
        }
        let end = self.pos.checked_add(n).ok_or(Error::Range)?;
        if end > self.s.len() * 8 {
            self.pos = self.s.len() * 8;
            return Err(Error::End);
        }
        let mut x = 0;
        for i in 0..n {
            let at = self.pos + i;
            x |= usize::from((self.s[at / 8] >> (at % 8)) & 1) << i
        }
        self.pos = end;
        Ok(x)
    }
    fn bit(&mut self) -> Result<bool> {
        Ok(self.n(1)? == 1)
    }
    fn index(&mut self, n: usize, max: usize) -> Result<usize> {
        let i = self.n(n)?;
        need(i < max, Error::Range)?;
        Ok(i)
    }
    fn text(&mut self, b: &mut Budget<'_>) -> Result<&'a str> {
        let n = self.n(32)?;
        if n > b.bytes {
            return Err(Error::Limit);
        }
        let start = self.pos / 8;
        let end = start.checked_add(n).ok_or(Error::Limit)?;
        let bytes = self.s.get(start..end).ok_or(Error::End)?;
        self.pos = end * 8;
        std::str::from_utf8(bytes).map_err(|_| Error::Header)
    }
}
#[derive(Debug)]
pub struct Identification {
    pub channels: usize,
    pub rate: usize,
    pub bitrates: [i32; 3],
    pub blocks: [usize; 2],
}
pub fn identification(s: &[u8], b: &mut Budget<'_>) -> Result<Identification> {
    let mut r = Bits::header(s, 1, b)?;
    need(r.n(32)? == 0, Error::Header)?;
    let channels = r.n(8)?;
    let rate = r.n(32)?;
    let bitrates = [r.n(32)? as i32, r.n(32)? as i32, r.n(32)? as i32];
    let blocks = [1 << r.n(4)?, 1 << r.n(4)?];
    need(
        channels > 0
            && rate > 0
            && blocks[0] >= 64
            && blocks[0] <= blocks[1]
            && blocks[1] <= 8192
            && r.bit()?,
        Error::Header,
    )?;
    Ok(Identification {
        channels,
        rate,
        bitrates,
        blocks,
    })
}
pub fn comments<'a>(s: &'a [u8], b: &mut Budget<'_>) -> Result<(&'a str, Vec<&'a str>)> {
    let mut r = Bits::header(s, 3, b)?;
    let vendor = r.text(b)?;
    let mut v = vec![];
    for _ in 0..r.n(32)? {
        let text = r.text(b)?;
        let (key, _) = text.split_once('=').ok_or(Error::Header)?;
        for c in key.bytes() {
            b.step()?;
            need((32..=125).contains(&c), Error::Header)?
        }
        b.add(&mut v, text)?
    }
    need(r.bit()?, Error::Header)?;
    Ok((vendor, v))
}
fn unpack(v: usize) -> f64 {
    let m = (v & 0x1fffff) as f64;
    let n = if v & 0x80000000 != 0 { -m } else { m };
    n * 2f64.powi(((v >> 21) & 1023) as i32 - 788)
}
fn root(entries: usize, d: usize) -> usize {
    let (mut a, mut z) = (1, entries);
    while a < z {
        let x = a + (z - a).div_ceil(2);
        if x.checked_pow(d as u32).is_some_and(|v| v <= entries) {
            a = x
        } else {
            z = x - 1
        }
    }
    a
}
struct Lookup {
    one: bool,
    min: f64,
    delta: f64,
    sequence: bool,
    values: Vec<usize>,
}
struct Book {
    dim: usize,
    entries: usize,
    words: BTreeMap<(usize, u32), usize>,
    lookup: Option<Lookup>,
}
fn assign(lengths: &[usize], b: &mut Budget<'_>) -> Result<BTreeMap<(usize, u32), usize>> {
    let mut free = BTreeSet::from([(0u64, 0usize)]);
    let mut words = BTreeMap::new();
    for (i, &len) in lengths.iter().enumerate() {
        b.step()?;
        if len == 0 {
            continue;
        }
        need(len <= 32, Error::Book)?;
        let mut selected = None;
        for &(prefix, n) in &free {
            b.step()?;
            if n <= len {
                selected = Some((prefix, n));
                break;
            }
        }
        let (prefix, depth) = selected.ok_or(Error::Book)?;
        free.remove(&(prefix, depth));
        for n in depth + 1..=len {
            b.step()?;
            free.insert((prefix | (1u64 << (32 - n)), n));
        }
        b.reserve(1)?;
        words.insert((len, (prefix >> (32 - len)) as u32), i);
    }
    if words.len() == 1 {
        let &i = words.get(&(1, 0)).ok_or(Error::Book)?;
        words.insert((1, 1), i);
    } else {
        need(free.is_empty(), Error::Book)?
    }
    Ok(words)
}
impl Book {
    fn parse(r: &mut Bits<'_>, b: &mut Budget<'_>) -> Result<Self> {
        need(r.n(24)? == 0x564342, Error::Book)?;
        let dim = r.n(16)?;
        let entries = r.n(24)?;
        need(dim > 0 && entries > 0, Error::Book)?;
        if entries > b.entries || dim > b.entries {
            return Err(Error::Limit);
        }
        let mut lengths = vec![];
        if r.bit()? {
            let mut len = r.n(5)? + 1;
            while lengths.len() < entries {
                need(len <= 32, Error::Book)?;
                let left = entries - lengths.len();
                let n = r.n(ilog(left))?;
                need(n <= left, Error::Book)?;
                for _ in 0..n {
                    b.add(&mut lengths, len)?
                }
                len += 1
            }
        } else {
            let sparse = r.bit()?;
            for _ in 0..entries {
                let n = if !sparse || r.bit()? { r.n(5)? + 1 } else { 0 };
                b.add(&mut lengths, n)?
            }
        }
        let words = assign(&lengths, b)?;
        let kind = r.n(4)?;
        need(kind <= 2, Error::Book)?;
        let lookup = if kind == 0 {
            None
        } else {
            let min = unpack(r.n(32)?);
            let delta = unpack(r.n(32)?);
            let width = r.n(4)? + 1;
            let sequence = r.bit()?;
            let n = if kind == 1 {
                root(entries, dim)
            } else {
                entries.checked_mul(dim).ok_or(Error::Limit)?
            };
            let mut values = vec![];
            for _ in 0..n {
                b.add(&mut values, r.n(width)?)?
            }
            Some(Lookup {
                one: kind == 1,
                min,
                delta,
                sequence,
                values,
            })
        };
        Ok(Self {
            dim,
            entries,
            words,
            lookup,
        })
    }
    fn scalar(&self, r: &mut Bits<'_>, b: &mut Budget<'_>) -> Result<usize> {
        let mut code = 0;
        for n in 1..=32 {
            b.step()?;
            code = (code << 1) | r.n(1)? as u32;
            if let Some(&i) = self.words.get(&(n, code)) {
                return Ok(i);
            }
        }
        Err(Error::Book)
    }
    fn vector(
        &self,
        r: &mut Bits<'_>,
        b: &mut Budget<'_>,
        mut emit: impl FnMut(usize, f64) -> Result<()>,
    ) -> Result<()> {
        let table = self.lookup.as_ref().ok_or(Error::Book)?;
        let mut i = self.scalar(r, b)?;
        let mut last = 0.0;
        for j in 0..self.dim {
            b.step()?;
            let index = if table.one {
                let x = i % table.values.len();
                i /= table.values.len();
                x
            } else {
                i.checked_mul(self.dim)
                    .and_then(|x| x.checked_add(j))
                    .ok_or(Error::Range)?
            };
            let value = table.min
                + last
                + table.delta * (*table.values.get(index).ok_or(Error::Book)? as f64);
            emit(j, value)?;
            if table.sequence {
                last = value
            }
        }
        Ok(())
    }
}
struct Class {
    size: usize,
    bits: usize,
    master: Option<usize>,
    books: Vec<Option<usize>>,
}
enum Floor {
    Zero {
        order: usize,
        rate: usize,
        bark: usize,
        bits: usize,
        offset: usize,
        list: Vec<usize>,
    },
    One {
        parts: Vec<usize>,
        classes: Vec<Class>,
        mult: usize,
        x: Vec<usize>,
    },
}
impl Floor {
    fn parse(r: &mut Bits<'_>, books: &[Book], b: &mut Budget<'_>) -> Result<Self> {
        match r.n(16)? {
            0 => {
                let order = r.n(8)?;
                let rate = r.n(16)?;
                let bark = r.n(16)?;
                let bits = r.n(6)?;
                let offset = r.n(8)?;
                let mut list = vec![];
                need(order > 0 && rate > 0 && bark > 0, Error::Floor)?;
                for _ in 0..=r.n(4)? {
                    let i = r.index(8, books.len())?;
                    need(books[i].lookup.is_some(), Error::Book)?;
                    b.add(&mut list, i)?
                }
                Ok(Self::Zero {
                    order,
                    rate,
                    bark,
                    bits,
                    offset,
                    list,
                })
            }
            1 => {
                let mut parts = vec![];
                let mut count = 0;
                for _ in 0..r.n(5)? {
                    let i = r.n(4)?;
                    count = count.max(i + 1);
                    b.add(&mut parts, i)?
                }
                let mut classes = vec![];
                for _ in 0..count {
                    let size = r.n(3)? + 1;
                    let bits = r.n(2)?;
                    let master = if bits == 0 {
                        None
                    } else {
                        Some(r.index(8, books.len())?)
                    };
                    let mut sub = vec![];
                    for _ in 0..1 << bits {
                        let v = r.n(8)?;
                        need(v <= books.len(), Error::Book)?;
                        b.add(&mut sub, v.checked_sub(1))?
                    }
                    b.add(
                        &mut classes,
                        Class {
                            size,
                            bits,
                            master,
                            books: sub,
                        },
                    )?
                }
                let mult = r.n(2)? + 1;
                let width = r.n(4)?;
                let mut x = vec![0, 1 << width];
                for &i in &parts {
                    for _ in 0..classes[i].size {
                        let v = r.n(width)?;
                        need(!x.contains(&v) && x.len() < 65, Error::Floor)?;
                        b.add(&mut x, v)?
                    }
                }
                Ok(Self::One {
                    parts,
                    classes,
                    mult,
                    x,
                })
            }
            _ => Err(Error::Floor),
        }
    }
}
struct Residue {
    ty: usize,
    begin: usize,
    end: usize,
    size: usize,
    class: usize,
    passes: Vec<[Option<usize>; 8]>,
}
impl Residue {
    fn parse(r: &mut Bits<'_>, books: &[Book], b: &mut Budget<'_>) -> Result<Self> {
        let ty = r.n(16)?;
        let begin = r.n(24)?;
        let end = r.n(24)?;
        let size = r.n(24)? + 1;
        let count = r.n(6)? + 1;
        let class = r.index(8, books.len())?;
        need(ty <= 2 && begin <= end, Error::Residue)?;
        let mut masks = vec![];
        for _ in 0..count {
            let mut mask = r.n(3)?;
            if r.bit()? {
                mask |= r.n(5)? << 3
            }
            b.add(&mut masks, mask)?
        }
        let mut passes = vec![];
        for mask in masks {
            let mut row = [None; 8];
            for (i, v) in row.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    let j = r.index(8, books.len())?;
                    need(books[j].lookup.is_some(), Error::Book)?;
                    *v = Some(j)
                }
            }
            b.add(&mut passes, row)?
        }
        Ok(Self {
            ty,
            begin,
            end,
            size,
            class,
            passes,
        })
    }
}
struct Mapping {
    routes: Vec<usize>,
    coupling: Vec<(usize, usize)>,
    sub: Vec<(usize, usize)>,
}
struct Setup {
    books: Vec<Book>,
    floors: Vec<Floor>,
    residues: Vec<Residue>,
    maps: Vec<Mapping>,
    modes: Vec<(bool, usize)>,
}
fn setup(packet: &[u8], channels: usize, b: &mut Budget<'_>) -> Result<Setup> {
    let mut r = Bits::header(packet, 5, b)?;
    let mut books = vec![];
    for _ in 0..=r.n(8)? {
        let x = Book::parse(&mut r, b)?;
        b.add(&mut books, x)?
    }
    for _ in 0..=r.n(6)? {
        b.step()?;
        need(r.n(16)? == 0, Error::Header)?
    }
    let mut floors = vec![];
    for _ in 0..=r.n(6)? {
        let f = Floor::parse(&mut r, &books, b)?;
        b.add(&mut floors, f)?
    }
    let mut residues = vec![];
    for _ in 0..=r.n(6)? {
        let v = Residue::parse(&mut r, &books, b)?;
        b.add(&mut residues, v)?
    }
    let mut maps = vec![];
    for _ in 0..=r.n(6)? {
        need(r.n(16)? == 0, Error::Mapping)?;
        let n = if r.bit()? { r.n(4)? + 1 } else { 1 };
        let mut coupling = vec![];
        if r.bit()? {
            for _ in 0..=r.n(8)? {
                let width = ilog(channels - 1);
                let m = r.index(width, channels)?;
                let a = r.index(width, channels)?;
                need(m != a, Error::Mapping)?;
                b.add(&mut coupling, (m, a))?
            }
        }
        need(r.n(2)? == 0, Error::Mapping)?;
        let mut routes = vec![];
        for _ in 0..channels {
            b.add(&mut routes, if n == 1 { 0 } else { r.index(4, n)? })?
        }
        let mut sub = vec![];
        for _ in 0..n {
            r.n(8)?;
            let f = r.index(8, floors.len())?;
            let z = r.index(8, residues.len())?;
            b.add(&mut sub, (f, z))?
        }
        b.add(
            &mut maps,
            Mapping {
                routes,
                coupling,
                sub,
            },
        )?
    }
    let mut modes = vec![];
    for _ in 0..=r.n(6)? {
        let long = r.bit()?;
        need(r.n(16)? == 0 && r.n(16)? == 0, Error::Header)?;
        b.add(&mut modes, (long, r.index(8, maps.len())?))?
    }
    need(r.bit()?, Error::Header)?;
    Ok(Setup {
        books,
        floors,
        residues,
        maps,
        modes,
    })
}
// Vorbis I section 10.1, floor 1 amplitude levels.
const DB: [f64; 256] = [
    1.0649863e-07,
    1.1341951e-07,
    1.2079015e-07,
    1.2863978e-07,
    1.3699951e-07,
    1.4590251e-07,
    1.5538408e-07,
    1.6548181e-07,
    1.7623575e-07,
    1.8768855e-07,
    1.9988561e-07,
    2.1287530e-07,
    2.2670913e-07,
    2.4144197e-07,
    2.5713223e-07,
    2.7384213e-07,
    2.9163793e-07,
    3.1059021e-07,
    3.3077411e-07,
    3.5226968e-07,
    3.7516214e-07,
    3.9954229e-07,
    4.2550680e-07,
    4.5315863e-07,
    4.8260743e-07,
    5.1396998e-07,
    5.4737065e-07,
    5.8294187e-07,
    6.2082472e-07,
    6.6116941e-07,
    7.0413592e-07,
    7.4989464e-07,
    7.9862701e-07,
    8.5052630e-07,
    9.0579828e-07,
    9.6466216e-07,
    1.0273513e-06,
    1.0941144e-06,
    1.1652161e-06,
    1.2409384e-06,
    1.3215816e-06,
    1.4074654e-06,
    1.4989305e-06,
    1.5963394e-06,
    1.7000785e-06,
    1.8105592e-06,
    1.9282195e-06,
    2.0535261e-06,
    2.1869758e-06,
    2.3290978e-06,
    2.4804557e-06,
    2.6416497e-06,
    2.8133190e-06,
    2.9961443e-06,
    3.1908506e-06,
    3.3982101e-06,
    3.6190449e-06,
    3.8542308e-06,
    4.1047004e-06,
    4.3714470e-06,
    4.6555282e-06,
    4.9580707e-06,
    5.2802740e-06,
    5.6234160e-06,
    5.9888572e-06,
    6.3780469e-06,
    6.7925283e-06,
    7.2339451e-06,
    7.7040476e-06,
    8.2047000e-06,
    8.7378876e-06,
    9.3057248e-06,
    9.9104632e-06,
    1.0554501e-05,
    1.1240392e-05,
    1.1970856e-05,
    1.2748789e-05,
    1.3577278e-05,
    1.4459606e-05,
    1.5399272e-05,
    1.6400004e-05,
    1.7465768e-05,
    1.8600792e-05,
    1.9809576e-05,
    2.1096914e-05,
    2.2467911e-05,
    2.3928002e-05,
    2.5482978e-05,
    2.7139006e-05,
    2.8902651e-05,
    3.0780908e-05,
    3.2781225e-05,
    3.4911534e-05,
    3.7180282e-05,
    3.9596466e-05,
    4.2169667e-05,
    4.4910090e-05,
    4.7828601e-05,
    5.0936773e-05,
    5.4246931e-05,
    5.7772202e-05,
    6.1526565e-05,
    6.5524908e-05,
    6.9783085e-05,
    7.4317983e-05,
    7.9147585e-05,
    8.4291040e-05,
    8.9768747e-05,
    9.5602426e-05,
    0.00010181521,
    0.00010843174,
    0.00011547824,
    0.00012298267,
    0.00013097477,
    0.00013948625,
    0.00014855085,
    0.00015820453,
    0.00016848555,
    0.00017943469,
    0.00019109536,
    0.00020351382,
    0.00021673929,
    0.00023082423,
    0.00024582449,
    0.00026179955,
    0.00027881276,
    0.00029693158,
    0.00031622787,
    0.00033677814,
    0.00035866388,
    0.00038197188,
    0.00040679456,
    0.00043323036,
    0.00046138411,
    0.00049136745,
    0.00052329927,
    0.00055730621,
    0.00059352311,
    0.00063209358,
    0.00067317058,
    0.00071691700,
    0.00076350630,
    0.00081312324,
    0.00086596457,
    0.00092223983,
    0.00098217216,
    0.0010459992,
    0.0011139742,
    0.0011863665,
    0.0012634633,
    0.0013455702,
    0.0014330129,
    0.0015261382,
    0.0016253153,
    0.0017309374,
    0.0018434235,
    0.0019632195,
    0.0020908006,
    0.0022266726,
    0.0023713743,
    0.0025254795,
    0.0026895994,
    0.0028643847,
    0.0030505286,
    0.0032487691,
    0.0034598925,
    0.0036847358,
    0.0039241906,
    0.0041792066,
    0.0044507950,
    0.0047400328,
    0.0050480668,
    0.0053761186,
    0.0057254891,
    0.0060975636,
    0.0064938176,
    0.0069158225,
    0.0073652516,
    0.0078438871,
    0.0083536271,
    0.0088964928,
    0.009474637,
    0.010090352,
    0.010746080,
    0.011444421,
    0.012188144,
    0.012980198,
    0.013823725,
    0.014722068,
    0.015678791,
    0.016697687,
    0.017782797,
    0.018938423,
    0.020169149,
    0.021479854,
    0.022875735,
    0.024362330,
    0.025945531,
    0.027631618,
    0.029427276,
    0.031339626,
    0.033376252,
    0.035545228,
    0.037855157,
    0.040315199,
    0.042935108,
    0.045725273,
    0.048696758,
    0.051861348,
    0.055231591,
    0.058820850,
    0.062643361,
    0.066714279,
    0.071049749,
    0.075666962,
    0.080584227,
    0.085821044,
    0.091398179,
    0.097337747,
    0.10366330,
    0.11039993,
    0.11757434,
    0.12521498,
    0.13335215,
    0.14201813,
    0.15124727,
    0.16107617,
    0.17154380,
    0.18269168,
    0.19456402,
    0.20720788,
    0.22067342,
    0.23501402,
    0.25028656,
    0.26655159,
    0.28387361,
    0.30232132,
    0.32196786,
    0.34289114,
    0.36517414,
    0.38890521,
    0.41417847,
    0.44109412,
    0.46975890,
    0.50028648,
    0.53279791,
    0.56742212,
    0.60429640,
    0.64356699,
    0.68538959,
    0.72993007,
    0.77736504,
    0.82788260,
    0.88168307,
    0.9389798,
    1.0,
];
fn bark(f: f64) -> f64 {
    13.1 * (0.00074 * f).atan() + 2.24 * (1.85e-8 * f * f).atan() + 0.0001 * f
}
fn point(a: (usize, i64), c: (usize, i64), x: usize) -> i64 {
    a.1 + (c.1 - a.1) * (x - a.0) as i64 / (c.0 - a.0) as i64
}
impl Floor {
    fn decode(
        &self,
        r: &mut Bits<'_>,
        books: &[Book],
        n: usize,
        b: &mut Budget<'_>,
    ) -> Result<Option<Vec<f64>>> {
        match self {
            Self::Zero {
                order,
                rate,
                bark: bins,
                bits,
                offset,
                list,
            } => {
                let amp = r.n(*bits)?;
                if amp == 0 {
                    return Ok(None);
                }
                let book = &books[list[r.index(ilog(list.len()), list.len())?]];
                let mut lsp = vec![];
                let mut last = 0.0;
                while lsp.len() < *order {
                    book.vector(r, b, |_, v| {
                        if lsp.len() < *order {
                            lsp.push(v + last)
                        }
                        Ok(())
                    })?;
                    last = *lsp.last().ok_or(Error::Floor)?
                }
                let half = *rate as f64 * 0.5;
                let peak = bark(half);
                let gain = amp as f64 * (*offset as f64) / ((1u64 << bits) - 1) as f64;
                b.reserve(n)?;
                let mut y = vec![0.0; n];
                for (i, value) in y.iter_mut().enumerate() {
                    b.step()?;
                    let weight = (bark(half * i as f64 / n as f64) * (*bins as f64) / peak)
                        .floor()
                        .min((*bins - 1) as f64);
                    let w = 2.0 * (PI * weight / (*bins as f64)).cos();
                    let (mut even, mut odd) = (0.5, 0.5);
                    for (j, l) in lsp.iter().enumerate() {
                        b.step()?;
                        let term = w - 2.0 * l.cos();
                        if j % 2 == 0 {
                            even *= term
                        } else {
                            odd *= term
                        }
                    }
                    let denominator = if order % 2 == 1 {
                        even * even + odd * odd * (4.0 - w * w)
                    } else {
                        even * even * (2.0 + w) + odd * odd * (2.0 - w)
                    };
                    *value = 10.0f64.powf((gain / denominator.sqrt() - *offset as f64) / 20.0);
                    need(value.is_finite(), Error::Floor)?
                }
                Ok(Some(y))
            }
            Self::One {
                parts,
                classes,
                mult,
                x,
            } => {
                if !r.bit()? {
                    return Ok(None);
                }
                let range = [256i64, 128, 86, 64][*mult - 1];
                let width = ilog(range as usize - 1);
                let mut values = vec![r.n(width)? as i64, r.n(width)? as i64];
                for &p in parts {
                    let class = &classes[p];
                    let mut code = match class.master {
                        Some(j) => books[j].scalar(r, b)?,
                        None => 0,
                    };
                    for _ in 0..class.size {
                        let i = code & ((1 << class.bits) - 1);
                        code >>= class.bits;
                        let v = match class.books[i] {
                            Some(j) => books[j].scalar(r, b)?,
                            None => 0,
                        };
                        b.add(&mut values, v as i64)?
                    }
                }
                let mut active = vec![false; x.len()];
                active[0] = true;
                active[1] = true;
                for i in 2..x.len() {
                    b.step()?;
                    let left = (0..i)
                        .filter(|&j| x[j] < x[i])
                        .max_by_key(|&j| x[j])
                        .ok_or(Error::Floor)?;
                    let right = (0..i)
                        .filter(|&j| x[j] > x[i])
                        .min_by_key(|&j| x[j])
                        .ok_or(Error::Floor)?;
                    let pred = point((x[left], values[left]), (x[right], values[right]), x[i]);
                    let high = range - pred;
                    let low = pred;
                    let v = values[i];
                    if v != 0 {
                        active[left] = true;
                        active[right] = true;
                        active[i] = true
                    }
                    values[i] = if v >= 2 * high.min(low) {
                        if high > low {
                            v - low + pred
                        } else {
                            pred - v + high - 1
                        }
                    } else if v & 1 != 0 {
                        pred - (v + 1) / 2
                    } else {
                        pred + v / 2
                    };
                    values[i] = values[i].clamp(0, range - 1)
                }
                let mut points: Vec<_> = (0..x.len())
                    .filter(|&i| active[i])
                    .map(|i| (x[i], (values[i] * (*mult as i64)).clamp(0, 255)))
                    .collect();
                points.sort_unstable();
                b.reserve(n)?;
                let mut output = vec![0.0; n];
                let mut segment = 1;
                for (i, d) in output.iter_mut().enumerate() {
                    b.step()?;
                    while segment < points.len() && i >= points[segment].0 {
                        segment += 1
                    }
                    let prev = points[segment - 1];
                    let y = if segment == points.len() {
                        prev.1
                    } else {
                        point(prev, points[segment], i)
                    };
                    *d = DB[y.clamp(0, 255) as usize]
                }
                Ok(Some(output))
            }
        }
    }
}
impl Residue {
    fn decode(
        &self,
        r: &mut Bits<'_>,
        books: &[Book],
        out: &mut [Vec<f64>],
        mut channels: Vec<usize>,
        live: &[bool],
        b: &mut Budget<'_>,
    ) -> Result<()> {
        if !channels.iter().any(|&i| live[i]) {
            return Ok(());
        }
        let joined = self.ty == 2;
        if !joined {
            channels.retain(|&i| live[i])
        }
        let total = out[0].len() * if joined { channels.len() } else { 1 };
        let start = self.begin.min(total);
        let count = (self.end.min(total) - start) / self.size;
        if count == 0 {
            return Ok(());
        }
        let vectors = if joined { 1 } else { channels.len() };
        let phrase = &books[self.class];
        let stride = phrase.dim;
        b.reserve(vectors * count)?;
        let mut ids = vec![vec![0usize; count]; vectors];
        for pass in 0..8 {
            for base in (0..count).step_by(stride) {
                b.step()?;
                if pass == 0 {
                    for row in &mut ids {
                        let mut v = phrase.scalar(r, b)?;
                        for j in (0..stride).rev() {
                            b.step()?;
                            if base + j < count {
                                row[base + j] = v % self.passes.len()
                            }
                            v /= self.passes.len()
                        }
                    }
                }
                for p in base..(base + stride).min(count) {
                    for (ch, row) in ids.iter().enumerate() {
                        b.step()?;
                        let Some(i) = self.passes[row[p]][pass] else {
                            continue;
                        };
                        let book = &books[i];
                        let offset = start + p * self.size;
                        let steps = if self.ty == 0 {
                            self.size / book.dim
                        } else {
                            self.size.div_ceil(book.dim)
                        };
                        for k in 0..steps {
                            book.vector(r, b, |j, value| {
                                let local = if self.ty == 0 {
                                    k + j * steps
                                } else {
                                    k * book.dim + j
                                };
                                if local >= self.size {
                                    return Ok(());
                                }
                                let index = offset + local;
                                let (c, pos) = if joined {
                                    (channels[index % channels.len()], index / channels.len())
                                } else {
                                    (channels[ch], index)
                                };
                                out[c][pos] += value;
                                Ok(())
                            })?
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
fn uncouple(m: f64, a: f64) -> (f64, f64) {
    match (m > 0.0, a > 0.0) {
        (true, true) => (m, m - a),
        (true, false) => (m + a, m),
        (false, true) => (m, m + a),
        (false, false) => (m - a, m),
    }
}
fn taper(x: f64) -> f64 {
    (PI * 0.5 * (PI * 0.5 * x).sin().powi(2)).sin()
}
fn transform(f: &[f64], prev: usize, next: usize, b: &mut Budget<'_>) -> Result<Vec<f64>> {
    let n = f.len() * 2;
    let mut block = vec![];
    b.reserve(n)?;
    block.try_reserve_exact(n).map_err(|_| Error::Limit)?;
    let left = n.min(prev);
    let right = n.min(next);
    let start = (n - left) / 4;
    let end = 3 * n / 4 - right / 4;
    for i in 0..n {
        b.step()?;
        let factor = if i < start || i >= end + right / 2 {
            0.0
        } else if i < start + left / 2 {
            taper((2 * (i - start) + 1) as f64 / left as f64)
        } else if i >= end {
            taper((2 * (end + right / 2 - i) - 1) as f64 / right as f64)
        } else {
            1.0
        };
        let theta = PI * 2.0 / n as f64 * (i as f64 + 0.5 + n as f64 / 4.0);
        let mut sum = 0.0;
        if factor != 0.0 {
            for (k, &v) in f.iter().enumerate() {
                b.step()?;
                sum += v * (theta * (k as f64 + 0.5)).cos()
            }
        }
        need(sum.is_finite(), Error::Range)?;
        block.push(sum * factor)
    }
    Ok(block)
}
pub struct Decoder {
    info: Identification,
    setup: Setup,
    previous: Vec<Vec<f64>>,
}
impl Decoder {
    pub fn new(id: &[u8], comment: &[u8], setup_packet: &[u8], b: &mut Budget<'_>) -> Result<Self> {
        let info = identification(id, b)?;
        comments(comment, b)?;
        let setup = setup(setup_packet, info.channels, b)?;
        Ok(Self {
            info,
            setup,
            previous: vec![],
        })
    }
    pub fn info(&self) -> &Identification {
        &self.info
    }
    pub fn reset(&mut self) {
        self.previous.clear()
    }
    pub fn packet(&mut self, packet: &[u8], b: &mut Budget<'_>) -> Result<Vec<f32>> {
        b.check(packet)?;
        let mut r = Bits { s: packet, pos: 0 };
        need(!r.bit()?, Error::Packet)?;
        let s = &self.setup;
        let mode = r.index(ilog(s.modes.len() - 1), s.modes.len())?;
        let (long, map) = s.modes[mode];
        let map = &s.maps[map];
        let blocks = self.info.blocks;
        let n = blocks[long as usize];
        let previous = blocks[(long && r.bit()?) as usize];
        let next = blocks[(long && r.bit()?) as usize];
        let channels = self.info.channels;
        let mut floors = vec![];
        let mut live = vec![];
        for &route in &map.routes {
            let floor = match s.floors[map.sub[route].0].decode(&mut r, &s.books, n / 2, b) {
                Ok(f) => f,
                Err(Error::End) => None,
                Err(e) => return Err(e),
            };
            live.push(floor.is_some());
            floors.push(floor)
        }
        for &(m, a) in &map.coupling {
            b.step()?;
            if live[m] || live[a] {
                live[m] = true;
                live[a] = true
            }
        }
        b.reserve(channels * n / 2)?;
        let mut spectra = vec![vec![0.0; n / 2]; channels];
        for (sub, &(_, res)) in map.sub.iter().enumerate() {
            b.step()?;
            let indices = (0..channels).filter(|&i| map.routes[i] == sub).collect();
            match s.residues[res].decode(&mut r, &s.books, &mut spectra, indices, &live, b) {
                Ok(()) | Err(Error::End) => (),
                Err(e) => return Err(e),
            }
        }
        for &(m, a) in map.coupling.iter().rev() {
            for k in 0..n / 2 {
                b.step()?;
                let (x, y) = uncouple(spectra[m][k], spectra[a][k]);
                spectra[m][k] = x;
                spectra[a][k] = y
            }
        }
        let mut current = vec![];
        for (spec, floor) in spectra.iter_mut().zip(floors) {
            if let Some(y) = floor {
                for (v, gain) in spec.iter_mut().zip(y) {
                    b.step()?;
                    *v *= gain
                }
                current.push(transform(spec, previous, next, b)?)
            } else {
                b.reserve(n)?;
                current.push(vec![0.0; n])
            }
        }
        let mut pcm = vec![];
        if let Some(p) = self.previous.first() {
            let length = p.len() / 4 + n / 4;
            b.reserve(channels * length)?;
            pcm.try_reserve_exact(channels * length)
                .map_err(|_| Error::Limit)?;
            for i in 0..length {
                for (ch, block) in current.iter().enumerate() {
                    b.step()?;
                    let a = self.previous[ch]
                        .get(p.len() / 2 + i)
                        .copied()
                        .unwrap_or(0.0);
                    let c = (i + n / 2)
                        .checked_sub(length)
                        .and_then(|j| block.get(j))
                        .copied()
                        .unwrap_or(0.0);
                    let value = (a + c) as f32;
                    need(value.is_finite(), Error::Range)?;
                    pcm.push(value)
                }
            }
        }
        self.previous = current;
        Ok(pcm)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 100000,
            entries: 4096,
            cells: 100000,
            work: 1000000,
            stop: &|| false,
        }
    }
    fn pack(pairs: &[(usize, usize)]) -> Vec<u8> {
        let mut v = vec![];
        let mut pos = 0;
        for &(x, n) in pairs {
            for j in 0..n {
                if pos % 8 == 0 {
                    v.push(0)
                }
                v[pos / 8] |= (((x >> j) & 1) as u8) << (pos % 8);
                pos += 1
            }
        }
        v
    }
    fn packet(t: u8, pairs: &[(usize, usize)]) -> Vec<u8> {
        [vec![t], b"vorbis".to_vec(), pack(pairs)].concat()
    }
    fn headers(ty: usize) -> [Vec<u8>; 3] {
        let id = packet(
            1,
            &[
                (0, 32),
                (1, 8),
                (44100, 32),
                (0, 32),
                (0, 32),
                (0, 32),
                (6, 4),
                (7, 4),
                (1, 1),
            ],
        );
        let comment = packet(3, &[(0, 32), (0, 32), (1, 1)]);
        let setup = packet(
            5,
            &[
                (0, 8),
                (0x564342, 24),
                (1, 16),
                (1, 24),
                (0, 2),
                (0, 5),
                (2, 4),
                (0, 32),
                ((788 << 21) | 1, 32),
                (0, 4),
                (0, 1),
                (1, 1),
                (0, 6),
                (0, 16),
                (0, 6),
                (1, 16),
                (0, 5),
                (0, 2),
                (5, 4),
                (0, 6),
                (ty, 16),
                (0, 24),
                (32, 24),
                (31, 24),
                (0, 6),
                (0, 8),
                (1, 3),
                (0, 1),
                (0, 8),
                (0, 6),
                (0, 16),
                (0, 4),
                (0, 8),
                (0, 8),
                (0, 8),
                (0, 6),
                (0, 1),
                (0, 16),
                (0, 16),
                (0, 8),
                (1, 1),
            ],
        );
        [id, comment, setup]
    }
    #[test]
    fn nonzero_blocks_all_residue_types() {
        for ty in 0..3 {
            let [id, c, s] = headers(ty);
            let mut d = Decoder::new(&id, &c, &s, &mut b()).unwrap();
            let packet = pack(&[(0, 1), (1, 1), (255, 8), (255, 8), (0, 1), (0, 32)]);
            assert!(d.packet(&packet, &mut b()).unwrap().is_empty());
            let audio = d.packet(&packet, &mut b()).unwrap();
            assert_eq!(audio.len(), 32);
            assert!(audio.iter().any(|x| x.abs() > 0.01));
            assert!(audio.iter().all(|x| x.is_finite()));
            d.reset();
            assert!(d.packet(&[0], &mut b()).unwrap().is_empty());
            assert_eq!(d.packet(&[0], &mut b()).unwrap(), [0.0; 32])
        }
    }
    #[test]
    fn canonical_lengths_and_single_entry() {
        let w = assign(&[2, 3, 3, 1], &mut b()).unwrap();
        assert_eq!(w[&(2, 0)], 0);
        assert_eq!(w[&(3, 2)], 1);
        assert_eq!(w[&(3, 3)], 2);
        assert_eq!(w[&(1, 1)], 3);
        assert_eq!(assign(&[0, 1], &mut b()).unwrap()[&(1, 1)], 1);
        for invalid in [&[1, 1, 1][..], &[2, 2], &[2], &[0], &[33]] {
            assert_eq!(assign(invalid, &mut b()), Err(Error::Book))
        }
        assert_eq!(root(81, 4), 3);
        assert_eq!(root(80, 4), 2)
    }
    #[test]
    fn floor_zero_and_lookup_one() {
        let book = Book {
            dim: 2,
            entries: 1,
            words: assign(&[1], &mut b()).unwrap(),
            lookup: Some(Lookup {
                one: true,
                min: 0.5,
                delta: 0.5,
                sequence: true,
                values: vec![1],
            }),
        };
        let f = Floor::Zero {
            order: 2,
            rate: 16000,
            bark: 32,
            bits: 3,
            offset: 64,
            list: vec![0],
        };
        let curve = f
            .decode(&mut Bits { s: &[7], pos: 0 }, &[book], 32, &mut b())
            .unwrap()
            .unwrap();
        assert!(curve.iter().all(|x| x.is_finite() && *x > 0.0));
        assert_ne!(curve[0], curve[30])
    }
    #[test]
    fn window_identity_transform_and_coupling() {
        for i in 0..32 {
            let t = (i as f64 + 0.5) / 32.0;
            assert!((taper(t).powi(2) + taper(1.0 - t).powi(2) - 1.0).abs() < 1e-12)
        }
        let mut input = [0.0; 64];
        input[0] = 1.0;
        let data = transform(&input, 64, 64, &mut b()).unwrap();
        assert_eq!(data[..16], [0.0; 16]);
        assert_eq!(data[112..], [0.0; 16]);
        assert!((data[64] - (96.5 * PI / 128.0).cos()).abs() < 1e-12);
        assert_eq!(uncouple(-3.0, -1.0), (-2.0, -3.0));
        assert_eq!(uncouple(3.0, 1.0), (3.0, 2.0))
    }
    #[test]
    fn bad_headers_and_limits() {
        let [id, c, s] = headers(1);
        for i in 0..s.len() {
            assert!(Decoder::new(&id, &c, &s[..i], &mut b()).is_err())
        }
        assert!(matches!(
            Decoder::new(&id, &c, &s, &mut Budget { cells: 0, ..b() }),
            Err(Error::Limit)
        ));
        assert!(matches!(
            comments(
                &c,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ));
        let mut d = Decoder::new(&id, &c, &s, &mut b()).unwrap();
        assert_eq!(d.packet(&[1], &mut b()), Err(Error::Packet));
        assert_eq!(d.packet(&[], &mut b()), Err(Error::End))
    }
    fn page(n: u32, flags: u8, packets: &[&[u8]], granule: u64) -> Vec<u8> {
        let mut page = b"OggS\0".to_vec();
        page.push(flags);
        page.extend(granule.to_le_bytes());
        page.extend(13u32.to_le_bytes());
        page.extend(n.to_le_bytes());
        page.extend([0; 4]);
        page.push(packets.len() as u8);
        for p in packets {
            page.push(p.len() as u8)
        }
        for p in packets {
            page.extend(*p)
        }
        let sum = ogg::crc(&page, &mut b()).unwrap();
        page[22..26].copy_from_slice(&sum.to_le_bytes());
        page
    }
    #[test]
    fn ogg_link_and_granule_trim() {
        let [id, c, s] = headers(0);
        let mut data = [
            page(0, 2, &[&id], 0),
            page(1, 0, &[&c, &s], 0),
            page(2, 4, &[&[0], &[0]], 29),
        ]
        .concat();
        let links = ogg::unpack(&data, &mut b()).unwrap();
        let (info, samples) = links[0].decode(&mut b()).unwrap();
        assert_eq!(info.rate, 44100);
        assert_eq!(samples, [0.0; 29]);
        data[22] ^= 1;
        assert!(matches!(ogg::unpack(&data, &mut b()), Err(Error::Checksum)));
        data[0] = 0;
        assert!(matches!(ogg::unpack(&data, &mut b()), Err(Error::Page)))
    }
}
