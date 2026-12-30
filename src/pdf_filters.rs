use super::*;
pub(super) fn hex(data: &[u8], b: &mut Budget) -> Result<(Vec<u8>, usize)> {
    let mut out = vec![];
    let mut hi = None;
    for (i, &c) in data.iter().enumerate() {
        b.step()?;
        if white(c) {
            continue;
        }
        if c == b'>' {
            if let Some(x) = hi {
                out.push(x << 4)
            }
            b.size(out.len())?;
            return Ok((out, i + 1));
        }
        let n = digit(c)?;
        if let Some(x) = hi.take() {
            out.push((x << 4) | n);
            b.size(out.len())?
        } else {
            hi = Some(n)
        }
    }
    Err(Error::End)
}
fn a85(data: &[u8], b: &mut Budget) -> Result<Vec<u8>> {
    let mut v = vec![];
    let mut acc = 0u64;
    let mut n = 0;
    for (i, &x) in data.iter().enumerate() {
        b.step()?;
        if white(x) {
            continue;
        }
        match x {
            b'z' if n == 0 => v.extend([0; 4]),
            b'~' if data.get(i + 1) == Some(&b'>') && n != 1 => {
                if n > 0 {
                    for _ in n..5 {
                        acc = acc * 85 + 84
                    }
                    v.extend(&u32::try_from(acc).map_err(|_| Error::Filter)?.to_be_bytes()[..n - 1])
                }
                b.size(v.len())?;
                return Ok(v);
            }
            b'!'..=b'u' => {
                acc = acc * 85 + u64::from(x - 33);
                n += 1;
                if n == 5 {
                    v.extend(u32::try_from(acc).map_err(|_| Error::Filter)?.to_be_bytes());
                    acc = 0;
                    n = 0
                }
            }
            _ => return Err(Error::Filter),
        }
        b.size(v.len())?
    }
    Err(Error::End)
}
fn runs(data: &[u8], b: &mut Budget) -> Result<Vec<u8>> {
    let mut l = Lexer::new(data);
    let mut out = vec![];
    loop {
        b.step()?;
        match l.byte()? {
            128 => return Ok(out),
            n @ 0..=127 => {
                for _ in 0..=n {
                    out.push(l.byte()?)
                }
            }
            n => out.extend(std::iter::repeat_n(l.byte()?, 257 - usize::from(n))),
        }
        b.size(out.len())?
    }
}
fn bits(data: &[u8], p: usize, n: usize) -> Result<usize> {
    let mut v = 0;
    for i in p..p.checked_add(n).ok_or(Error::Range)? {
        v = v << 1 | usize::from((data.get(i / 8).ok_or(Error::End)? >> (7 - i % 8)) & 1)
    }
    Ok(v)
}
fn lzw(data: &[u8], early: usize, b: &mut Budget) -> Result<Vec<u8>> {
    if early > 1 {
        return Err(Error::Filter);
    }
    let mut table: Vec<Vec<u8>> = (0..=255).map(|x| vec![x]).collect();
    table.extend([vec![], vec![]]);
    let (mut width, mut pos, mut prev) = (9, 0, None::<usize>);
    let mut out = vec![];
    loop {
        b.step()?;
        let code = bits(data, pos, width)?;
        if pos == 0 && code != 256 {
            return Err(Error::Filter);
        }
        pos += width;
        match code {
            256 => {
                width = 9;
                table.truncate(258);
                prev = None;
                continue;
            }
            257 => {
                if bits(data, pos, (8 - pos % 8) % 8)? != 0 {
                    return Err(Error::Filter);
                }
                return Ok(out);
            }
            _ => {}
        }
        if let Some(k) = prev {
            if table.len() >= 4096 || code > table.len() {
                return Err(Error::Filter);
            }
            let mut e = table[k].clone();
            e.push(if code == table.len() {
                e[0]
            } else {
                table[code][0]
            });
            table.push(e);
            if width < 12 && table.len() + early == (1 << width) {
                width += 1
            }
        }
        let entry = table.get(code).ok_or(Error::Filter)?;
        b.size(out.len().checked_add(entry.len()).ok_or(Error::Limit)?)?;
        out.extend(entry);
        prev = Some(code)
    }
}
fn predictor(
    mut v: Vec<u8>,
    pred: usize,
    cols: usize,
    colors: usize,
    n: usize,
    b: &mut Budget,
) -> Result<Vec<u8>> {
    if pred == 1 {
        return Ok(v);
    }
    if !matches!(pred, 2 | 10..=15) || cols == 0 || colors == 0 || !matches!(n, 1 | 2 | 4 | 8 | 16)
    {
        return Err(Error::Filter);
    }
    let pixel = colors.checked_mul(n).ok_or(Error::Range)?;
    let row = pixel.checked_mul(cols).ok_or(Error::Range)?.div_ceil(8);
    let stride = pixel.div_ceil(8);
    if pred == 2 {
        if v.len() % row != 0 {
            return Err(Error::Filter);
        }
        for chunk in v.chunks_mut(row) {
            for i in colors..cols * colors {
                b.step()?;
                let p = i * n;
                let x = bits(chunk, p, n)? + bits(chunk, p - pixel, n)?;
                for j in 0..n {
                    let shift = 7 - (p + j) % 8;
                    let q = &mut chunk[(p + j) / 8];
                    *q = (*q & !(1 << shift)) | ((((x >> (n - 1 - j)) & 1) as u8) << shift)
                }
            }
        }
        return Ok(v);
    }
    if v.len() % (row + 1) != 0 {
        return Err(Error::Filter);
    }
    let mut out = vec![];
    for r in v.chunks(row + 1) {
        for (j, &x) in r[1..].iter().enumerate() {
            b.step()?;
            let i = out.len();
            let a = if j >= stride { out[i - stride] } else { 0u8 };
            let u = if i >= row { out[i - row] } else { 0 };
            let c = if j >= stride && i >= row {
                out[i - row - stride]
            } else {
                0
            };
            let y = match r[0] {
                0 => 0,
                1 => a,
                2 => u,
                3 => ((u16::from(a) + u16::from(u)) / 2) as u8,
                4 => {
                    let s = i32::from(a) + i32::from(u) - i32::from(c);
                    let dist = |v: u8| (s - i32::from(v)).abs();
                    if dist(a) <= dist(u) && dist(a) <= dist(c) {
                        a
                    } else if dist(u) <= dist(c) {
                        u
                    } else {
                        c
                    }
                }
                _ => return Err(Error::Filter),
            };
            out.push(x.wrapping_add(y))
        }
    }
    Ok(out)
}
pub fn decode(doc: &Document, d: &Dict, raw: &[u8], b: &mut Budget) -> Result<Vec<u8>> {
    b.size(raw.len())?;
    b.charge(raw.len())?;
    let mut data = raw.to_vec();
    let list = |k: &[u8], b: &mut Budget| -> Result<Vec<Id>> {
        Ok(match doc.get(d, k, b)? {
            None => vec![],
            Some(i) => match doc.value(i)? {
                Value::Array(a) => a.clone(),
                _ => vec![i],
            },
        })
    };
    let f = list(b"Filter", b)?;
    let parms = list(b"DecodeParms", b)?;
    if !parms.is_empty() && parms.len() != f.len() {
        return Err(Error::Filter);
    }
    for (j, i) in f.into_iter().enumerate() {
        b.step()?;
        let name = doc.name(doc.resolve(i, b)?)?;
        let empty = Dict::new();
        let p = match parms.get(j) {
            Some(&x) => {
                let k = doc.resolve(x, b)?;
                if doc.value(k)? == &Value::Null {
                    &empty
                } else {
                    doc.dict(k)?
                }
            }
            None => &empty,
        };
        let mut opt = |k: &[u8], default| {
            doc.get(p, k, b)?
                .map(|i| doc.uint(i))
                .unwrap_or(Ok(default))
        };
        data = match name {
            b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW" => {
                let (pred, cols, colors, n, e) = (
                    opt(b"Predictor", 1)?,
                    opt(b"Columns", 1)?,
                    opt(b"Colors", 1)?,
                    opt(b"BitsPerComponent", 8)?,
                    opt(b"EarlyChange", 1)?,
                );
                let v = if name.starts_with(b"Fl") {
                    crate::compression::zlib(&data, b.bytes.min(b.work), &|| {
                        if (b.cancel)() {
                            Err("cancelled".into())
                        } else {
                            Ok(())
                        }
                    })
                    .map_err(|_| {
                        if (b.cancel)() {
                            Error::Cancelled
                        } else {
                            Error::Filter
                        }
                    })?
                } else {
                    lzw(&data, e, b)?
                };
                predictor(v, pred, cols, colors, n, b)?
            }
            b"ASCIIHexDecode" | b"AHx" => hex(&data, b)?.0,
            b"ASCII85Decode" | b"A85" => a85(&data, b)?,
            b"RunLengthDecode" | b"RL" => runs(&data, b)?,
            b"Crypt" => return Err(Error::Encrypted),
            _ => return Err(Error::Filter),
        };
        b.charge(data.len())?
    }
    Ok(data)
}
#[cfg(test)]
mod tests {
    use super::super::tests::budget;
    use super::*;
    #[test]
    fn ascii_and_runs() {
        let b = &mut budget();
        assert_eq!(
            a85(b"z87cURD_*#TDfTZ)+T~>", b).unwrap(),
            b"\0\0\0\0Hello, world!"
        );
        assert!(a85(b"!~>", b).is_err());
        assert_eq!(runs(&[0, 1, 255, 2, 128], b).unwrap(), [1, 2, 2]);
        assert!(runs(&[1, 1], b).is_err());
    }
    #[test]
    fn clear_and_special_code() {
        let b = &mut budget();
        let mut data = [0; 5];
        for (i, n) in [256, 65, 258, 257].into_iter().enumerate() {
            for j in 0..9 {
                let p = i * 9 + j;
                data[p / 8] |= (((n >> (8 - j)) & 1) as u8) << (7 - p % 8)
            }
        }
        assert_eq!(lzw(&data, 1, b).unwrap(), b"AAA");
        assert!(lzw(&[0, 0], 0, b).is_err());
        assert!(lzw(&[], 2, b).is_err())
    }
    #[test]
    fn packed_samples_and_png_rows() {
        let b = &mut budget();
        assert_eq!(predictor(vec![0x55], 2, 4, 1, 2, b).unwrap(), [0x6c]);
        assert_eq!(
            predictor(vec![1, 3, 2, 4, 1, 2], 15, 2, 1, 8, b).unwrap(),
            [3, 5, 4, 7]
        );
        assert!(predictor(vec![6, 9], 10, 1, 1, 8, b).is_err())
    }
}
