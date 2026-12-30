//! Page tree and navigation records. All text strings retain their PDF bytes.
#![allow(dead_code)]
use crate::pdf::*;
use std::collections::{BTreeMap as Map, BTreeSet};
pub type Rect = [f64; 4];
#[derive(Debug)]
pub struct Page {
    pub id: Id,
    pub media: Rect,
    pub crop: Rect,
    pub bleed: Rect,
    pub trim: Rect,
    pub art: Rect,
    pub rotation: u16,
    pub unit: f64,
    pub resources: Id,
    pub contents: Vec<Id>,
    pub links: Vec<Link>,
    pub label: Vec<u8>,
}
#[derive(Debug)]
pub struct Link {
    pub id: Id,
    pub rect: Rect,
    pub quads: Vec<[f64; 8]>,
    pub target: Option<Target>,
}
#[derive(Debug)]
pub struct Outline {
    pub id: Id,
    pub parent: Option<usize>,
    pub title: Vec<u8>,
    pub open: bool,
    pub target: Option<Target>,
}
#[derive(Debug, PartialEq)]
pub enum Target {
    Named(Id),
    Local(Destination),
    Uri(Vec<u8>),
    Action(Id),
}
#[derive(Debug, PartialEq)]
pub struct Destination {
    pub page: Id,
    pub view: View,
}
#[derive(Debug, PartialEq)]
pub enum View {
    Xyz(Option<f64>, Option<f64>, Option<f64>),
    Fit,
    FitH(Option<f64>),
    FitV(Option<f64>),
    FitR(Rect),
    FitB,
    FitBH(Option<f64>),
    FitBV(Option<f64>),
}
#[derive(Debug, Default)]
pub struct Catalog {
    pub id: Id,
    pub pages: Vec<Page>,
    pub outlines: Vec<Outline>,
    pub names: Map<Vec<u8>, Destination>,
    pub strings: Map<Vec<u8>, Destination>,
    pub info: Dict,
    pub xmp: Option<Vec<u8>>,
}
fn string(d: &Document, i: Id) -> Result<Vec<u8>> {
    match d.value(i)? {
        Value::String(v) => Ok(v.clone()),
        _ => Err(Error::Type),
    }
}
fn rect(d: &Document, i: Id, b: &mut Budget) -> Result<Rect> {
    let a = d.array(i)?;
    if a.len() != 4 {
        return Err(Error::Range);
    }
    let mut r = [0.; 4];
    for (x, &j) in r.iter_mut().zip(a) {
        *x = d.number(d.resolve(j, b)?)?
    }
    if r[0] > r[2] {
        r.swap(0, 2)
    }
    if r[1] > r[3] {
        r.swap(1, 3)
    }
    Ok(r)
}
fn explicit(d: &Document, mut i: Id, b: &mut Budget) -> Result<Destination> {
    if let Value::Dict(m) = d.value(i)? {
        i = d.need(m, b"D", b)?
    }
    let a = d.array(i)?;
    if a.len() < 2 {
        return Err(Error::Range);
    }
    let page = d.resolve(a[0], b)?;
    let m = d.dict(page)?;
    if d.name(d.need(m, b"Type", b)?)? != b"Page" {
        return Err(Error::Reference);
    }
    let name = d.name(d.resolve(a[1], b)?)?;
    let mut vals = vec![];
    for &j in &a[2..] {
        b.step()?;
        let k = d.resolve(j, b)?;
        vals.push(if matches!(d.value(k)?, Value::Null) {
            None
        } else {
            Some(d.number(k)?)
        })
    }
    let view = match (name, vals.as_slice()) {
        (b"XYZ", [x, y, z]) if !z.is_some_and(|z| z < 0.) => {
            View::Xyz(*x, *y, z.filter(|&x| x != 0.))
        }
        (b"Fit", []) => View::Fit,
        (b"FitH", [y]) => View::FitH(*y),
        (b"FitV", [x]) => View::FitV(*x),
        (b"FitR", [Some(x), Some(y), Some(u), Some(v)]) => View::FitR([*x, *y, *u, *v]),
        (b"FitB", []) => View::FitB,
        (b"FitBH", [y]) => View::FitBH(*y),
        (b"FitBV", [x]) => View::FitBV(*x),
        _ => return Err(Error::Type),
    };
    Ok(Destination { page, view })
}
fn target(d: &Document, m: &Dict, b: &mut Budget) -> Result<Option<Target>> {
    let dest = d.get(m, b"Dest", b)?;
    let action = d.get(m, b"A", b)?;
    let i = match (dest, action) {
        (Some(_), Some(_)) => return Err(Error::Syntax),
        (None, None) => return Ok(None),
        (Some(i), None) => i,
        (None, Some(i)) => {
            let a = d.dict(i)?;
            match d.name(d.need(a, b"S", b)?)? {
                b"URI" => return Ok(Some(Target::Uri(string(d, d.need(a, b"URI", b)?)?))),
                b"GoTo" => d.need(a, b"D", b)?,
                _ => return Ok(Some(Target::Action(i))),
            }
        }
    };
    Ok(Some(match d.value(i)? {
        Value::Name(_) | Value::String(_) => Target::Named(i),
        _ => Target::Local(explicit(d, i, b)?),
    }))
}
impl Catalog {
    pub fn destination<'a>(
        &'a self,
        d: &Document,
        t: &'a Target,
    ) -> Result<Option<&'a Destination>> {
        Ok(match t {
            Target::Local(v) => Some(v),
            Target::Named(i) => match d.value(*i)? {
                Value::Name(k) => self.names.get(k),
                Value::String(k) => self.strings.get(k),
                _ => return Err(Error::Type),
            },
            _ => None,
        })
    }
}
fn tree(
    d: &Document,
    start: Id,
    key: &[u8],
    b: &mut Budget,
    mut visit: impl FnMut(Id, Id, &mut Budget) -> Result<()>,
) -> Result<()> {
    let mut stack = vec![(start, 1usize)];
    let mut seen = BTreeSet::new();
    while let Some((i, depth)) = stack.pop() {
        b.step()?;
        if depth > b.depth {
            return Err(Error::Limit);
        }
        if !seen.insert(i) {
            return Err(Error::Cycle);
        }
        let m = d.dict(i)?;
        match (d.get(m, b"Kids", b)?, d.get(m, key, b)?) {
            (Some(k), None) => {
                for &child in d.array(k)?.iter().rev() {
                    b.step()?;
                    stack.push((
                        d.resolve(child, b)?,
                        depth.checked_add(1).ok_or(Error::Limit)?,
                    ))
                }
            }
            (None, Some(k)) => {
                let items = d.array(k)?;
                if items.len() % 2 != 0 {
                    return Err(Error::Syntax);
                }
                for pair in items.chunks_exact(2) {
                    b.step()?;
                    visit(d.resolve(pair[0], b)?, d.resolve(pair[1], b)?, b)?
                }
            }
            _ => return Err(Error::Type),
        }
    }
    Ok(())
}
fn label(d: &Document, labels: &Map<usize, Id>, index: usize, b: &mut Budget) -> Result<Vec<u8>> {
    let Some((&first, &i)) = labels.range(..=index).next_back() else {
        return Ok((index.checked_add(1).ok_or(Error::Range)?)
            .to_string()
            .into_bytes());
    };
    let m = d.dict(i)?;
    let mut v = d
        .get(m, b"P", b)?
        .map(|k| string(d, k))
        .transpose()?
        .unwrap_or_default();
    let start = d
        .get(m, b"St", b)?
        .map(|k| d.uint(k))
        .transpose()?
        .unwrap_or(1);
    if start == 0 {
        return Err(Error::Range);
    }
    let mut n = start.checked_add(index - first).ok_or(Error::Range)?;
    let Some(k) = d.get(m, b"S", b)? else {
        return Ok(v);
    };
    let style = d.name(k)?;
    let prefix = v.len();
    match style {
        b"D" => v.extend(n.to_string().bytes()),
        b"A" | b"a" => {
            let count = (n - 1) / 26 + 1;
            b.size(prefix.checked_add(count).ok_or(Error::Limit)?)?;
            b.charge(count)?;
            let x = style[0] + ((n - 1) % 26) as u8;
            for _ in 0..count {
                b.step()?;
                v.push(x)
            }
        }
        b"R" | b"r" => {
            for (u, s) in [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ] {
                while n >= u {
                    b.step()?;
                    n -= u;
                    v.extend(s.bytes());
                    b.size(v.len())?
                }
            }
            if style == b"r" {
                v[prefix..].make_ascii_lowercase()
            }
        }
        _ => return Err(Error::Type),
    }
    b.size(v.len())?;
    Ok(v)
}
fn links(d: &Document, m: &Dict, b: &mut Budget) -> Result<Vec<Link>> {
    let mut out = vec![];
    if let Some(a) = d.get(m, b"Annots", b)? {
        for &item in d.array(a)? {
            b.step()?;
            let id = d.resolve(item, b)?;
            if d.value(id)? == &Value::Null {
                continue;
            }
            let ann = d.dict(id)?;
            if d.name(d.need(ann, b"Subtype", b)?)? != b"Link" {
                continue;
            }
            let rect = rect(d, d.need(ann, b"Rect", b)?, b)?;
            let mut quads = vec![];
            if let Some(k) = d.get(ann, b"QuadPoints", b)? {
                let a = d.array(k)?;
                if a.len() % 8 != 0 {
                    return Err(Error::Range);
                }
                for row in a.chunks_exact(8) {
                    b.step()?;
                    let mut q = [0.; 8];
                    for (x, &v) in q.iter_mut().zip(row) {
                        *x = d.number(d.resolve(v, b)?)?
                    }
                    quads.push(q)
                }
            }
            out.push(Link {
                id,
                rect,
                quads,
                target: target(d, ann, b)?,
            })
        }
    }
    Ok(out)
}
fn outlines(d: &Document, m: &Dict, b: &mut Budget) -> Result<Vec<Outline>> {
    let mut out = vec![];
    let Some(root) = d.get(m, b"Outlines", b)? else {
        return Ok(out);
    };
    let mut stack = vec![];
    let mut seen = BTreeSet::new();
    if let Some(i) = d.get(d.dict(root)?, b"First", b)? {
        stack.push((i, None, 1usize))
    }
    while let Some((id, parent, level)) = stack.pop() {
        b.step()?;
        if level > b.depth {
            return Err(Error::Limit);
        }
        if !seen.insert(id) {
            return Err(Error::Cycle);
        }
        let m = d.dict(id)?;
        if let Some(next) = d.get(m, b"Next", b)? {
            stack.push((next, parent, level))
        }
        if let Some(child) = d.get(m, b"First", b)? {
            stack.push((
                child,
                Some(out.len()),
                level.checked_add(1).ok_or(Error::Limit)?,
            ))
        }
        let open = match d.get(m, b"Count", b)? {
            Some(i) => matches!(d.value(i)?,Value::Int(x)if *x>0),
            None => false,
        };
        out.push(Outline {
            id,
            parent,
            title: string(d, d.need(m, b"Title", b)?)?,
            open,
            target: target(d, m, b)?,
        })
    }
    Ok(out)
}
#[derive(Default, Clone, Copy)]
struct Inherited {
    media: Option<Id>,
    crop: Option<Id>,
    rotation: Option<Id>,
    resources: Option<Id>,
}
pub fn read(d: &Document, b: &mut Budget) -> Result<Catalog> {
    let id = d.need(&d.trailer, b"Root", b)?;
    let m = d.dict(id)?;
    if d.name(d.need(m, b"Type", b)?)? != b"Catalog" {
        return Err(Error::Type);
    }
    let mut result = Catalog {
        id,
        outlines: outlines(d, m, b)?,
        ..Default::default()
    };
    if let Some(i) = d.get(&d.trailer, b"Info", b)? {
        result.info = d.dict(i)?.clone()
    }
    if let Some(i) = d.get(m, b"Metadata", b)? {
        result.xmp = Some(d.stream(i, b)?)
    }
    if let Some(i) = d.get(m, b"Dests", b)? {
        for (name, &v) in d.dict(i)? {
            b.step()?;
            result
                .names
                .insert(name.clone(), explicit(d, d.resolve(v, b)?, b)?);
        }
    }
    if let Some(i) = d.get(m, b"Names", b)? {
        if let Some(j) = d.get(d.dict(i)?, b"Dests", b)? {
            tree(d, j, b"Names", b, |k, v, b| {
                if result
                    .strings
                    .insert(string(d, k)?, explicit(d, v, b)?)
                    .is_some()
                {
                    return Err(Error::Syntax);
                }
                Ok(())
            })?
        }
    }
    let mut labels = Map::new();
    if let Some(i) = d.get(m, b"PageLabels", b)? {
        tree(d, i, b"Nums", b, |k, v, _| {
            if labels.insert(d.uint(k)?, v).is_some() {
                return Err(Error::Syntax);
            }
            Ok(())
        })?;
        if !labels.contains_key(&0) {
            return Err(Error::Range);
        }
    }
    enum Work {
        Enter(Id, Option<Id>, Inherited, usize),
        Check(usize, usize),
    }
    let mut stack = vec![Work::Enter(
        d.need(m, b"Pages", b)?,
        None,
        Inherited::default(),
        1,
    )];
    let mut seen = BTreeSet::new();
    while let Some(work) = stack.pop() {
        b.step()?;
        let (id, parent, mut inherit, level) = match work {
            Work::Check(before, count) => {
                if result.pages.len() - before != count {
                    return Err(Error::Range);
                }
                continue;
            }
            Work::Enter(i, p, h, l) => (i, p, h, l),
        };
        if level > b.depth {
            return Err(Error::Limit);
        }
        if !seen.insert(id) {
            return Err(Error::Cycle);
        }
        let node = d.dict(id)?;
        if d.get(node, b"Parent", b)? != parent {
            return Err(Error::Reference);
        }
        inherit.media = d.get(node, b"MediaBox", b)?.or(inherit.media);
        inherit.crop = d.get(node, b"CropBox", b)?.or(inherit.crop);
        inherit.rotation = d.get(node, b"Rotate", b)?.or(inherit.rotation);
        inherit.resources = d.get(node, b"Resources", b)?.or(inherit.resources);
        match d.name(d.need(node, b"Type", b)?)? {
            b"Pages" => {
                let count = d.uint(d.need(node, b"Count", b)?)?;
                stack.push(Work::Check(result.pages.len(), count));
                let kids = d.array(d.need(node, b"Kids", b)?)?;
                for &child in kids.iter().rev() {
                    b.step()?;
                    stack.push(Work::Enter(
                        d.resolve(child, b)?,
                        Some(id),
                        inherit,
                        level.checked_add(1).ok_or(Error::Limit)?,
                    ))
                }
            }
            b"Page" if parent.is_some() => {
                let media = rect(d, inherit.media.ok_or(Error::Reference)?, b)?;
                let crop = inherit
                    .crop
                    .map(|i| rect(d, i, b))
                    .transpose()?
                    .unwrap_or(media);
                let mut other = |key: &[u8]| -> Result<Rect> {
                    Ok(d.get(node, key, b)?
                        .map(|i| rect(d, i, b))
                        .transpose()?
                        .unwrap_or(crop))
                };
                let (bleed, trim, art) =
                    (other(b"BleedBox")?, other(b"TrimBox")?, other(b"ArtBox")?);
                let rotation = match inherit.rotation.map(|i| d.value(i)).transpose()? {
                    None => 0,
                    Some(Value::Int(n)) if n % 90 == 0 => n.rem_euclid(360) as u16,
                    _ => return Err(Error::Range),
                };
                let unit = d
                    .get(node, b"UserUnit", b)?
                    .map(|i| d.number(i))
                    .transpose()?
                    .unwrap_or(1.);
                if unit <= 0. {
                    return Err(Error::Range);
                }
                let resources = inherit.resources.ok_or(Error::Reference)?;
                d.dict(resources)?;
                let mut contents = vec![];
                if let Some(i) = d.get(node, b"Contents", b)? {
                    match d.value(i)? {
                        Value::Stream(..) => contents.push(i),
                        Value::Array(a) => {
                            for &item in a {
                                b.step()?;
                                let v = d.resolve(item, b)?;
                                if !matches!(d.value(v)?, Value::Stream(..)) {
                                    return Err(Error::Type);
                                }
                                contents.push(v)
                            }
                        }
                        _ => return Err(Error::Type),
                    }
                }
                result.pages.push(Page {
                    id,
                    media,
                    crop,
                    bleed,
                    trim,
                    art,
                    rotation,
                    unit,
                    resources,
                    contents,
                    links: links(d, node, b)?,
                    label: label(d, &labels, result.pages.len(), b)?,
                })
            }
            _ => return Err(Error::Type),
        }
    }
    if labels
        .keys()
        .next_back()
        .is_some_and(|&i| i >= result.pages.len())
    {
        return Err(Error::Range);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            depth: 20,
            objects: 500,
            work: 60000,
            bytes: 10000,
            cancel: &|| false,
        }
    }
    fn fixture(extra: &str, page: &str) -> String {
        format!("%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R {extra} >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [100 100 0 0] /Resources << >> /Rotate -90 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /CropBox [1 2 30 40] {page} >> endobj
4 0 obj << /Length 4 >> stream\n<x/>\nendstream endobj
trailer << /Root 1 0 R /Info << /Title (Book) >> >>")
    }
    fn doc(s: &str) -> Document {
        parse(s.as_bytes(), true, &mut b()).unwrap()
    }
    #[test]
    fn inheritance_metadata_and_labels() {
        let d = doc(&fixture(
            "/Metadata 4 0 R /PageLabels << /Nums [0 << /S /r /St 14 /P (P) >>] >>",
            "",
        ));
        let c = read(&d, &mut b()).unwrap();
        let p = &c.pages[0];
        assert_eq!(p.media, [0., 0., 100., 100.]);
        assert_eq!(p.art, p.crop);
        assert_eq!(p.rotation, 270);
        assert_eq!(p.label, b"Pxiv");
        assert_eq!(c.xmp.unwrap(), b"<x/>");
        assert_eq!(string(&d, c.info[&b"Title"[..]]).unwrap(), b"Book")
    }
    #[test]
    fn destinations_and_outlines() {
        let d=doc(&fixture("/Dests << /X [3 0 R /Fit] >> /Names << /Dests << /Names [(X) << /D [3 0 R /XYZ null 20 0] >>] >> >> /Outlines << /First << /Title (A) /Dest /X /First << /Title (B) /Dest (X) >> >> >>",""));
        let c = read(&d, &mut b()).unwrap();
        assert_eq!(c.outlines[1].parent, Some(0));
        for (i, v) in [View::Fit, View::Xyz(None, Some(20.), None)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                c.destination(&d, c.outlines[i].target.as_ref().unwrap())
                    .unwrap()
                    .unwrap()
                    .view,
                v
            )
        }
    }
    #[test]
    fn uri_link_and_quads() {
        let d=doc(&fixture("/PageLabels << /Nums [0 << /S /A /St 28 >>] >>","/Annots [ << /Subtype /Link /Rect [0 0 2 2] /QuadPoints [0 0 2 0 2 2 0 2] /A << /S /URI /URI (a) >> >> ]"));
        let c = read(&d, &mut b()).unwrap();
        assert_eq!(c.pages[0].label, b"BB");
        let l = &c.pages[0].links[0];
        assert_eq!(l.quads.len(), 1);
        assert_eq!(l.target, Some(Target::Uri(vec![97])))
    }
    #[test]
    fn cycles_counts_rotation_and_depth() {
        let s = fixture("", "");
        for (t, e) in [
            (s.replace("Kids [3", "Kids [2"), Error::Cycle),
            (s.replace("Count 1", "Count 2"), Error::Range),
            (s.replace("-90", "45"), Error::Range),
            (s.replace("Parent 2", "Parent 1"), Error::Reference),
        ] {
            assert_eq!(read(&doc(&t), &mut b()).unwrap_err(), e)
        }
        assert_eq!(
            read(&doc(&s), &mut Budget { depth: 1, ..b() }).unwrap_err(),
            Error::Limit
        );
        assert_eq!(
            read(
                &doc(&s),
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
}
