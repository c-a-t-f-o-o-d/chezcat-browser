//! RFC 8949 generic data items. Container edges are indices, never recursive values.
#![allow(dead_code)]
use std::collections::BTreeMap;
pub type Id = usize;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Unsigned(u64),
    Negative(u64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Id>),
    Map(Vec<(Id, Id)>),
    Tag(u64, Id),
    Simple(u8),
    Float(u64),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    End,
    Trailing,
    Argument,
    Break,
    Chunk,
    Utf8,
    Duplicate,
    Index,
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub nodes: usize,
    pub depth: usize,
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        self.charge(1)
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
    fn size(&self, n: usize) -> Result<()> {
        if n > self.bytes {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Value>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Core,
    LengthFirst,
}
fn read<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = s.split_at_checked(n).ok_or(Error::End)?;
    *s = rest;
    Ok(v)
}
fn arg(s: &mut &[u8], a: u8) -> Result<u64> {
    match a {
        0..=23 => Ok(a.into()),
        24..=27 => {
            let mut x = 0;
            for &c in read(s, 1 << (a - 24))? {
                x = x << 8 | u64::from(c)
            }
            Ok(x)
        }
        _ => Err(Error::Argument),
    }
}
fn float(a: u8, n: u64) -> u64 {
    if a == 27 {
        return n;
    }
    let (exp, frac, bias) = if a == 25 { (5, 10, 15) } else { (8, 23, 127) };
    let sign = (n >> (exp + frac)) << 63;
    let mant = n & ((1u64 << frac) - 1);
    let mask = (1u64 << exp) - 1;
    let e = (n >> frac) & mask;
    if e == mask {
        return sign | (2047 << 52) | (mant << (52 - frac));
    }
    if e == 0 {
        if mant == 0 {
            return sign;
        }
        let top = 63 - mant.leading_zeros();
        let power = 1024 - bias - frac + top;
        return sign | (u64::from(power) << 52) | ((mant ^ (1 << top)) << (52 - top));
    }
    sign | ((e + 1023 - u64::from(bias)) << 52) | (mant << (52 - frac))
}
fn shorten(n: u64, exp: u32, frac: u32) -> Option<u64> {
    let sign = (n >> 63) << (exp + frac);
    let mant = n & ((1u64 << 52) - 1);
    let e = ((n >> 52) & 2047) as i32;
    let bias = (1i32 << (exp - 1)) - 1;
    let (bits, shift) = if e == 2047 {
        (sign | (((1u64 << exp) - 1) << frac), 52 - frac)
    } else if e == 0 {
        return (mant == 0).then_some(sign);
    } else {
        let p = e - 1023 + bias;
        if p > bias * 2 {
            return None;
        }
        if p <= 0 {
            let s = 53 - frac + (-p) as u32;
            if s > 52 {
                return None;
            }
            let m = mant | (1u64 << 52);
            return (m & ((1u64 << s) - 1) == 0).then_some(sign | (m >> s));
        }
        (sign | ((p as u64) << frac), 52 - frac)
    };
    (mant & ((1u64 << shift) - 1) == 0).then_some(bits | (mant >> shift))
}
fn head(v: &mut Vec<u8>, major: u8, n: u64) {
    let a = major << 5;
    if n < 24 {
        v.push(a | n as u8);
        return;
    }
    let (ai, width) = match n {
        0..=255 => (24, 1),
        256..=65535 => (25, 2),
        65536..=4294967295 => (26, 4),
        _ => (27, 8),
    };
    v.push(a | ai);
    v.extend(&n.to_be_bytes()[8 - width..])
}
fn encode_float(out: &mut Vec<u8>, mut n: u64, identity: bool) {
    if identity {
        if n << 1 == 0 {
            n = 0
        } else if f64::from_bits(n).is_nan() {
            n &= u64::MAX >> 1
        }
    }
    if let Some(x) = shorten(n, 5, 10) {
        out.push(249);
        out.extend((x as u16).to_be_bytes())
    } else if let Some(x) = shorten(n, 8, 23) {
        out.push(250);
        out.extend((x as u32).to_be_bytes())
    } else {
        out.push(251);
        out.extend(n.to_be_bytes())
    }
}
fn bytes(s: &mut &[u8], a: u8, major: u8, b: &mut Budget) -> Result<Vec<u8>> {
    let mut out = vec![];
    loop {
        b.step()?;
        let additional = if a == 31 {
            let c = read(s, 1)?[0];
            if c == 255 {
                break;
            }
            if c >> 5 != major || c & 31 == 31 {
                return Err(Error::Chunk);
            }
            c & 31
        } else {
            a
        };
        let n = usize::try_from(arg(s, additional)?).map_err(|_| Error::Limit)?;
        b.size(out.len().checked_add(n).ok_or(Error::Limit)?)?;
        b.charge(n)?;
        let v = read(s, n)?;
        if major == 3 {
            std::str::from_utf8(v).map_err(|_| Error::Utf8)?;
        }
        out.extend(v);
        if a != 31 {
            break;
        }
    }
    Ok(out)
}
struct Frame {
    major: u8,
    tag: u64,
    left: Option<usize>,
    children: Vec<Id>,
}
impl Frame {
    fn finish(self) -> Result<Value> {
        Ok(match self.major {
            4 => Value::Array(self.children),
            5 if self.children.len() % 2 == 0 => Value::Map(
                self.children
                    .chunks_exact(2)
                    .map(|v| (v[0], v[1]))
                    .collect(),
            ),
            6 if self.children.len() == 1 => Value::Tag(self.tag, self.children[0]),
            _ => return Err(Error::Break),
        })
    }
}
pub fn decode(mut s: &[u8], b: &mut Budget) -> Result<Tree> {
    b.size(s.len())?;
    let mut tree = Tree::default();
    let mut stack = vec![];
    loop {
        b.step()?;
        let c = read(&mut s, 1)?[0];
        let (m, a) = (c >> 5, c & 31);
        let mut v = match m {
            0 => Value::Unsigned(arg(&mut s, a)?),
            1 => Value::Negative(arg(&mut s, a)?),
            2 => Value::Bytes(bytes(&mut s, a, m, b)?),
            3 => Value::Text(String::from_utf8(bytes(&mut s, a, m, b)?).map_err(|_| Error::Utf8)?),
            4..=6 => {
                if stack.len() >= b.depth {
                    return Err(Error::Limit);
                }
                let n = if a == 31 && m != 6 {
                    None
                } else {
                    Some(arg(&mut s, a)?)
                };
                let left = if m == 6 {
                    Some(1)
                } else {
                    n.map(|x| {
                        usize::try_from(x)
                            .ok()
                            .and_then(|v| v.checked_mul(if m == 5 { 2 } else { 1 }))
                            .filter(|&x| x <= b.nodes)
                            .ok_or(Error::Limit)
                    })
                    .transpose()?
                };
                let f = Frame {
                    major: m,
                    tag: n.unwrap_or(0),
                    left,
                    children: vec![],
                };
                if left == Some(0) {
                    f.finish()?
                } else {
                    stack.push(f);
                    continue;
                }
            }
            7 if a == 31 => {
                let f = stack.pop().ok_or(Error::Break)?;
                if f.left.is_some() {
                    return Err(Error::Break);
                }
                f.finish()?
            }
            7 if a <= 24 => {
                let n = arg(&mut s, a)?;
                if a == 24 && n < 32 {
                    return Err(Error::Argument);
                }
                Value::Simple(n as u8)
            }
            7 if a <= 27 => Value::Float(float(a, arg(&mut s, a)?)),
            _ => return Err(Error::Argument),
        };
        loop {
            b.step()?;
            let i = tree.nodes.len();
            if i >= b.nodes {
                return Err(Error::Limit);
            }
            tree.nodes.push(v);
            let Some(parent) = stack.last_mut() else {
                if !s.is_empty() {
                    return Err(Error::Trailing);
                }
                tree.assemble(Order::Core, true, b)?;
                return Ok(tree);
            };
            parent.children.push(i);
            if let Some(n) = &mut parent.left {
                *n = n.checked_sub(1).ok_or(Error::Argument)?;
                if *n == 0 {
                    v = stack.pop().ok_or(Error::Break)?.finish()?;
                    continue;
                }
            }
            break;
        }
    }
}
/// Postorder trees own each child once. Key identity uses generic-data-model
/// equivalence, independent of the chosen wire ordering and signed zero.
impl Tree {
    fn assemble(&self, order: Order, identity: bool, b: &mut Budget) -> Result<Vec<u8>> {
        if self.nodes.len() > b.nodes {
            return Err(Error::Limit);
        }
        let mut done: Vec<Option<(Vec<u8>, usize)>> = vec![];
        for item in &self.nodes {
            b.step()?;
            let mut out = vec![];
            let mut depth = 0usize;
            let mut take = |i: Id, b: &mut Budget| -> Result<Vec<u8>> {
                b.step()?;
                let (v, d) = done.get_mut(i).and_then(Option::take).ok_or(Error::Index)?;
                depth = depth.max(d.checked_add(1).ok_or(Error::Limit)?);
                b.charge(v.len())?;
                Ok(v)
            };
            match item {
                Value::Unsigned(n) => head(&mut out, 0, *n),
                Value::Negative(n) => head(&mut out, 1, *n),
                Value::Simple(n) => {
                    if (24..32).contains(n) {
                        return Err(Error::Argument);
                    }
                    head(&mut out, 7, u64::from(*n))
                }
                Value::Float(n) => encode_float(&mut out, *n, identity),
                Value::Bytes(v) => {
                    b.charge(v.len())?;
                    head(&mut out, 2, v.len() as u64);
                    out.extend(v)
                }
                Value::Text(v) => {
                    b.charge(v.len())?;
                    head(&mut out, 3, v.len() as u64);
                    out.extend(v.as_bytes())
                }
                Value::Tag(n, i) => {
                    head(&mut out, 6, *n);
                    out.extend(take(*i, b)?)
                }
                Value::Array(a) => {
                    head(&mut out, 4, a.len() as u64);
                    for &i in a {
                        out.extend(take(i, b)?);
                        b.size(out.len())?
                    }
                    depth = depth.max(1)
                }
                Value::Map(m) => {
                    head(&mut out, 5, m.len() as u64);
                    let mut sorted = BTreeMap::new();
                    for &(k, v) in m {
                        let key = take(k, b)?;
                        let prefix = if order == Order::Core { 0 } else { key.len() };
                        if sorted.insert((prefix, key), take(v, b)?).is_some() {
                            return Err(Error::Duplicate);
                        }
                    }
                    for ((_, k), v) in sorted {
                        b.step()?;
                        out.extend(k);
                        out.extend(v);
                        b.size(out.len())?
                    }
                    depth = depth.max(1)
                }
            }
            if depth > b.depth {
                return Err(Error::Limit);
            }
            b.size(out.len())?;
            done.push(Some((out, depth)))
        }
        let result = done.pop().flatten().ok_or(Error::Index)?.0;
        if done.iter().any(Option::is_some) {
            return Err(Error::Index);
        }
        Ok(result)
    }
    pub fn encode(&self, order: Order, b: &mut Budget) -> Result<Vec<u8>> {
        self.assemble(Order::Core, true, b)?;
        self.assemble(order, false, b)
    }
    pub fn diagnostic(&self, b: &mut Budget) -> Result<String> {
        self.assemble(Order::Core, true, b)?;
        let mut done: Vec<Option<String>> = vec![];
        for v in &self.nodes {
            b.step()?;
            let mut child = |i: Id| done.get_mut(i).and_then(Option::take).ok_or(Error::Index);
            let s = match v {
                Value::Unsigned(x) => x.to_string(),
                Value::Negative(x) => (-1 - i128::from(*x)).to_string(),
                Value::Simple(n) => match n {
                    20 => "false".into(),
                    21 => "true".into(),
                    22 => "null".into(),
                    23 => "undefined".into(),
                    _ => format!("simple({n})"),
                },
                Value::Float(n) => {
                    let x = f64::from_bits(*n);
                    if x.is_infinite() {
                        if x < 0. {
                            "-Infinity".into()
                        } else {
                            "Infinity".into()
                        }
                    } else {
                        format!("{x:?}")
                    }
                }
                Value::Bytes(v) => {
                    let mut s = String::from("h'");
                    for x in v {
                        b.step()?;
                        s += &format!("{x:02x}");
                        b.size(s.len())?
                    }
                    s.push('\'');
                    s
                }
                Value::Text(v) => {
                    let mut s = String::from("\"");
                    for c in v.chars() {
                        b.step()?;
                        match c {
                            '"' => s += "\\\"",
                            '\\' => s += "\\\\",
                            '\n' => s += "\\n",
                            '\r' => s += "\\r",
                            '\t' => s += "\\t",
                            '\0'..='\x1f' => s += &format!("\\u{:04x}", c as u32),
                            _ => s.push(c),
                        }
                        b.size(s.len())?
                    }
                    s.push('"');
                    s
                }
                Value::Tag(n, i) => format!("{n}({})", child(*i)?),
                Value::Array(a) => {
                    let mut s = String::from("[");
                    for &i in a {
                        b.step()?;
                        if s.len() > 1 {
                            s += ", "
                        }
                        s += &child(i)?;
                        b.size(s.len())?
                    }
                    s.push(']');
                    s
                }
                Value::Map(m) => {
                    let mut s = String::from("{");
                    for &(k, v) in m {
                        b.step()?;
                        if s.len() > 1 {
                            s += ", "
                        }
                        s += &child(k)?;
                        s += ": ";
                        s += &child(v)?;
                        b.size(s.len())?
                    }
                    s.push('}');
                    s
                }
            };
            b.size(s.len())?;
            b.charge(s.len())?;
            done.push(Some(s))
        }
        done.pop().flatten().ok_or(Error::Index)
    }
}
pub fn deterministic(v: &[u8], order: Order, b: &mut Budget) -> Result<bool> {
    Ok(decode(v, b)?.assemble(order, false, b)? == v)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 4096,
            depth: 32,
            nodes: 2000,
            work: 500000,
            cancel: &|| false,
        }
    }
    fn hex(s: &str) -> Vec<u8> {
        s.as_bytes()
            .chunks_exact(2)
            .map(|v| u8::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap())
            .collect()
    }
    fn diag(s: &str) -> String {
        decode(&hex(s), &mut b())
            .unwrap()
            .diagnostic(&mut b())
            .unwrap()
    }
    #[test]
    fn appendix_scalars() {
        for (s, out) in [
            ("00", "0"),
            ("1818", "24"),
            ("1903e8", "1000"),
            ("1bffffffffffffffff", "18446744073709551615"),
            ("3bffffffffffffffff", "-18446744073709551616"),
            ("3903e7", "-1000"),
            ("f93e00", "1.5"),
            ("f98000", "-0.0"),
            ("fa47c35000", "100000.0"),
            ("fb3ff199999999999a", "1.1"),
            ("f97c00", "Infinity"),
            ("f9fc00", "-Infinity"),
            ("f97e00", "NaN"),
            ("f4", "false"),
            ("f5", "true"),
            ("f6", "null"),
            ("f7", "undefined"),
            ("f818", "invalid"),
            ("f820", "simple(32)"),
            ("62c3bc", "\"ü\""),
            ("63e6b0b4", "\"水\""),
            ("d818456449455446", "24(h'6449455446')"),
            ("c11a514b67b0", "1(1363896240)"),
        ] {
            if out == "invalid" {
                assert!(decode(&hex(s), &mut b()).is_err());
                continue;
            }
            assert_eq!(diag(s), out, "{s}");
            assert_eq!(deterministic(&hex(s), Order::Core, &mut b()), Ok(true))
        }
    }
    #[test]
    fn indefinite_and_nested_examples() {
        for (s, out) in [
            ("5f42010243030405ff", "h'0102030405'"),
            ("7f657374726561646d696e67ff", "\"streaming\""),
            ("9fff", "[]"),
            ("9f018202039f0405ffff", "[1, [2, 3], [4, 5]]"),
            ("bf61610161629f0203ffff", "{\"a\": 1, \"b\": [2, 3]}"),
            ("826161bf61626163ff", "[\"a\", {\"b\": \"c\"}]"),
        ] {
            assert_eq!(diag(s), out);
            let v = hex(s);
            assert!(!deterministic(&v, Order::Core, &mut b()).unwrap());
            let a = decode(&v, &mut b())
                .unwrap()
                .encode(Order::Core, &mut b())
                .unwrap();
            assert!(deterministic(&a, Order::Core, &mut b()).unwrap())
        }
    }
    #[test]
    fn all_half_patterns() {
        for n in 0..=65535 {
            let bits = float(25, n);
            assert_eq!(shorten(bits, 5, 10), Some(n));
            if !f64::from_bits(bits).is_nan() {
                assert_eq!((f64::from_bits(bits) as f32) as f64, f64::from_bits(bits))
            }
        }
        assert_eq!(f64::from_bits(float(25, 1)), 2f64.powi(-24));
        assert_eq!(f64::from_bits(float(25, 0x7bff)), 65504.);
        assert_eq!(float(26, 1), f64::from(f32::from_bits(1)).to_bits())
    }
    #[test]
    fn minimal_width_and_order() {
        for (s, expected) in [
            ("fb3ff8000000000000", "f93e00"),
            ("fa80000000", "f98000"),
            ("190001", "01"),
            ("a22000186401", "a21864012000"),
            ("fb7ff8000000000000", "f97e00"),
        ] {
            let v = hex(s);
            assert!(!deterministic(&v, Order::Core, &mut b()).unwrap());
            assert_eq!(
                decode(&v, &mut b())
                    .unwrap()
                    .encode(Order::Core, &mut b())
                    .unwrap(),
                hex(expected)
            )
        }
        assert!(deterministic(&hex("a22000186401"), Order::LengthFirst, &mut b()).unwrap())
    }
    #[test]
    fn equivalent_keys() {
        for s in [
            "a20100180101",
            "a2f9000001f9800002",
            "a26161007f6161ff01",
            "a2a20102030400a20304010201",
            "a2f97e0000faffc0000001",
        ] {
            assert_eq!(
                decode(&hex(s), &mut b()).unwrap_err(),
                Error::Duplicate,
                "{s}"
            )
        }
        for s in ["a20000f9000001", "a2f97e0000f97e0101"] {
            decode(&hex(s), &mut b()).unwrap();
        }
    }
    #[test]
    fn bad_headers_breaks_and_limits() {
        for s in [
            "",
            "ff",
            "0000",
            "1c",
            "1d",
            "1e",
            "1f",
            "df",
            "f81f",
            "f800",
            "5f60ff",
            "5f5fffff",
            "7f61c361bcff",
            "bf00ff",
            "81ff",
            "9f00",
            "c0",
            "5bffffffffffffffff",
        ] {
            assert!(decode(&hex(s), &mut b()).is_err(), "{s}")
        }
        assert_eq!(decode(&[129; 1000], &mut b()).unwrap_err(), Error::Limit);
        assert_eq!(
            decode(
                &[1],
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        );
        assert_eq!(
            Tree {
                nodes: vec![Value::Tag(42, 0)]
            }
            .encode(Order::Core, &mut b()),
            Err(Error::Index)
        )
    }
}
