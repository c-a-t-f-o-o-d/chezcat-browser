//! Validated PDF display operations. Operand IDs refer to the local operand arena.
#![allow(dead_code)]
use crate::pdf::*;
use std::collections::BTreeSet;
pub type Matrix = [f64; 6];
pub const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
pub fn concat([a, b, c, d, x, y]: Matrix, [e, f, g, h, u, v]: Matrix) -> Result<Matrix> {
    let m = [
        a * e + c * f,
        b * e + d * f,
        a * g + c * h,
        b * g + d * h,
        a * u + c * v + x,
        b * u + d * v + y,
    ];
    if m.iter().all(|x| x.is_finite()) {
        Ok(m)
    } else {
        Err(Error::Range)
    }
}
fn shift(m: Matrix, x: f64, y: f64) -> Result<Matrix> {
    concat(m, [1., 0., 0., 1., x, y])
}
macro_rules! operators{($($id:ident $op:literal $args:literal),*)=>{
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum Op{$($id,)*EndForm}
fn lookup(word:&[u8])->Option<(Op,&'static [u8])>{match word{$($op=>Some((Op::$id,$args)),)*_=>None}}
}}
operators! {
Save b"q" b"",Restore b"Q" b"",Transform b"cm" b"nnnnnn",Width b"w" b"n",Cap b"J" b"i",Join b"j" b"i",Miter b"M" b"n",Dash b"d" b"an",Intent b"ri" b"/",Flat b"i" b"n",State b"gs" b"/",
Move b"m" b"nn",Line b"l" b"nn",Curve b"c" b"nnnnnn",CurveV b"v" b"nnnn",CurveY b"y" b"nnnn",Close b"h" b"",Rectangle b"re" b"nnnn",
Stroke b"S" b"",CloseStroke b"s" b"",Fill b"f" b"",OldFill b"F" b"",EvenFill b"f*" b"",Both b"B" b"",EvenBoth b"B*" b"",CloseBoth b"b" b"",EvenCloseBoth b"b*" b"",EndPath b"n" b"",Clip b"W" b"",EvenClip b"W*" b"",
BeginText b"BT" b"",EndText b"ET" b"",CharSpace b"Tc" b"n",WordSpace b"Tw" b"n",Scale b"Tz" b"n",Leading b"TL" b"n",Font b"Tf" b"/n",Render b"Tr" b"i",Rise b"Ts" b"n",TextMove b"Td" b"nn",TextLeadMove b"TD" b"nn",TextMatrix b"Tm" b"nnnnnn",Next b"T*" b"",Show b"Tj" b"s",Adjusted b"TJ" b"a",NextShow b"'" b"s",SpacedShow b"\"" b"nns",GlyphWidth b"d0" b"nn",GlyphBox b"d1" b"nnnnnn",
StrokeSpace b"CS" b"/",FillSpace b"cs" b"/",StrokeColor b"SC" b"*",FillColor b"sc" b"*",StrokeSpecial b"SCN" b"*",FillSpecial b"scn" b"*",StrokeGray b"G" b"n",Gray b"g" b"n",StrokeRgb b"RG" b"nnn",Rgb b"rg" b"nnn",StrokeCmyk b"K" b"nnnn",Cmyk b"k" b"nnnn",Shade b"sh" b"/",XObject b"Do" b"/",Inline b"BI" b"",
Point b"MP" b"/",PointProps b"DP" b"/p",BeginMark b"BMC" b"/",BeginProps b"BDC" b"/p",EndMark b"EMC" b"",Compat b"BX" b"",EndCompat b"EX" b""}
#[derive(Debug)]
pub enum Extra {
    None,
    Image(Id),
    Form(Id, [f64; 4]),
    Inline(Dict, Vec<u8>),
}
#[derive(Debug)]
pub struct Item {
    pub op: Op,
    pub operands: Vec<Id>,
    pub ctm: Matrix,
    pub text: Option<Matrix>,
    pub resources: Id,
    pub extra: Extra,
}
#[derive(Default, Debug)]
pub struct List {
    pub arena: Document,
    pub items: Vec<Item>,
}
#[derive(Clone, Copy)]
struct Graphics {
    ctm: Matrix,
    leading: f64,
    size: f64,
    scale: f64,
    rise: f64,
    channels: [Option<usize>; 2],
}
impl Default for Graphics {
    fn default() -> Self {
        Self {
            ctm: IDENTITY,
            leading: 0.,
            size: 0.,
            scale: 1.,
            rise: 0.,
            channels: [Some(1); 2],
        }
    }
}
struct Frame {
    bytes: Vec<u8>,
    p: usize,
    resources: Id,
    form: Option<Id>,
    state: Graphics,
    saved: Vec<Graphics>,
    text: Option<Matrix>,
    line: Matrix,
    marked: usize,
    compat: usize,
    path: bool,
}
impl Frame {
    fn new(bytes: Vec<u8>, resources: Id, state: Graphics, form: Option<Id>) -> Self {
        Self {
            bytes,
            p: 0,
            resources,
            form,
            state,
            saved: vec![],
            text: None,
            line: IDENTITY,
            marked: 0,
            compat: 0,
            path: false,
        }
    }
}
fn operands(
    l: &mut Lexer,
    d: &mut Document,
    b: &mut Budget,
    compat: usize,
) -> Result<Option<(Op, Vec<Id>)>> {
    let mut a = vec![];
    loop {
        l.skip(b)?;
        if l.peek().is_none() {
            return if a.is_empty() {
                Ok(None)
            } else {
                Err(Error::Operator)
            };
        }
        let p = l.p;
        if let Token::Word(word) = l.token(b)? {
            let Some((op, sig)) = lookup(word) else {
                if compat > 0 {
                    a.clear();
                    continue;
                }
                return Err(Error::Operator);
            };
            if sig == b"*" {
                if a.is_empty() {
                    return Err(Error::Operator);
                }
                for (j, &i) in a.iter().enumerate() {
                    b.step()?;
                    if !(j + 1 == a.len()
                        && matches!(op, Op::StrokeSpecial | Op::FillSpecial)
                        && d.name(i).is_ok())
                    {
                        d.number(i)?;
                    }
                }
            } else {
                if a.len() != sig.len() {
                    return Err(Error::Operator);
                }
                for (&c, &i) in sig.iter().zip(&a) {
                    let v = d.value(i)?;
                    let ok = match c {
                        b'n' => d.number(i).is_ok(),
                        b'i' => d.uint(i).is_ok(),
                        b's' => matches!(v, Value::String(_)),
                        b'/' => d.name(i).is_ok(),
                        b'a' => d.array(i).is_ok(),
                        b'p' => matches!(v, Value::Name(_) | Value::Dict(_)),
                        _ => false,
                    };
                    if !ok {
                        return Err(Error::Type);
                    }
                }
            }
            return Ok(Some((op, a)));
        }
        l.p = p;
        a.push(l.object(d, b, false)?)
    }
}
fn inline(l: &mut Lexer, d: &mut Document, b: &mut Budget) -> Result<Extra> {
    let mut m = Dict::new();
    loop {
        b.step()?;
        match l.token(b)? {
            Token::Word(b"ID") => break,
            Token::Atom(Value::Name(k)) => {
                let v = l.object(d, b, false)?;
                if m.insert(k, v).is_some() {
                    return Err(Error::Syntax);
                }
            }
            _ => return Err(Error::Syntax),
        }
    }
    let get = |x: &[u8], y: &[u8]| m.get(x).or_else(|| m.get(y)).copied();
    let w = d.uint(get(b"W", b"Width").ok_or(Error::Type)?)?;
    let h = d.uint(get(b"H", b"Height").ok_or(Error::Type)?)?;
    if w == 0 || h == 0 {
        return Err(Error::Range);
    }
    let mask = matches!(
        get(b"IM", b"ImageMask").map(|i| d.value(i)).transpose()?,
        Some(Value::Bool(true))
    );
    let n = if mask {
        1
    } else {
        d.uint(get(b"BPC", b"BitsPerComponent").ok_or(Error::Type)?)?
    };
    if !matches!(n, 1 | 2 | 4 | 8 | 16) {
        return Err(Error::Range);
    }
    let channels = if mask {
        Some(1)
    } else {
        let i = get(b"CS", b"ColorSpace").ok_or(Error::Type)?;
        match d.name(i).ok() {
            Some(b"G" | b"DeviceGray" | b"I" | b"Indexed") => Some(1),
            Some(b"RGB" | b"DeviceRGB") => Some(3),
            Some(b"CMYK" | b"DeviceCMYK") => Some(4),
            _ => None,
        }
    };
    let filter = get(b"F", b"Filter");
    if !l.eat(b"\r\n") {
        if l.peek().is_some_and(white) {
            l.p += 1
        } else if !matches!(
            filter.and_then(|i| d.name(i).ok()),
            Some(b"AHx" | b"A85" | b"ASCIIHexDecode" | b"ASCII85Decode")
        ) {
            return Err(Error::Syntax);
        }
    }
    let start = l.p;
    let end = if let (Some(c), None) = (channels, filter) {
        let size = w
            .checked_mul(c)
            .and_then(|x| x.checked_mul(n))
            .and_then(|x| x.div_ceil(8).checked_mul(h))
            .ok_or(Error::Range)?;
        l.p = start.checked_add(size).ok_or(Error::Range)?;
        if !l.peek().is_some_and(white) {
            return Err(Error::End);
        }
        l.p
    } else {
        loop {
            b.step()?;
            let Some(x) = l.peek() else {
                return Err(Error::End);
            };
            if white(x)
                && l.data[l.p + 1..].starts_with(b"EI")
                && l.data.get(l.p + 3).is_none_or(|&v| white(v))
            {
                break l.p;
            }
            l.p += 1
        }
    };
    if l.word(b)? != b"EI" {
        return Err(Error::Operator);
    }
    b.charge(end - start)?;
    Ok(Extra::Inline(m, l.data[start..end].to_vec()))
}
fn resource(d: &Document, r: Id, group: &[u8], name: &[u8], b: &mut Budget) -> Result<Id> {
    let dict = d.need(d.dict(r)?, group, b)?;
    d.need(d.dict(dict)?, name, b)
}
fn numbers<const N: usize>(d: &Document, i: Id, b: &mut Budget) -> Result<[f64; N]> {
    let a = d.array(i)?;
    if a.len() != N {
        return Err(Error::Range);
    }
    let mut x = [0.; N];
    for (k, &j) in x.iter_mut().zip(a) {
        *k = d.number(d.resolve(j, b)?)?
    }
    Ok(x)
}
fn inc(n: &mut usize, b: &Budget) -> Result<()> {
    if *n >= b.depth {
        return Err(Error::Limit);
    }
    *n += 1;
    Ok(())
}
fn dec(n: &mut usize) -> Result<()> {
    *n = n.checked_sub(1).ok_or(Error::State)?;
    Ok(())
}
pub fn page(d: &Document, p: &crate::pdf_pages::Page, b: &mut Budget) -> Result<List> {
    let mut data = vec![];
    for &i in &p.contents {
        b.step()?;
        let bytes = d.stream(i, b)?;
        b.size(data.len().checked_add(bytes.len()).ok_or(Error::Limit)?)?;
        data.extend(bytes)
    }
    parse(d, data, p.resources, b)
}
pub fn parse(doc: &Document, data: Vec<u8>, resources: Id, b: &mut Budget) -> Result<List> {
    use Op::*;
    b.size(data.len())?;
    let mut result = List::default();
    let d = &mut result.arena;
    let mut frames = vec![Frame::new(data, resources, Graphics::default(), None)];
    let mut active = BTreeSet::new();
    while let Some(f) = frames.last_mut() {
        b.step()?;
        let mut l = Lexer {
            data: &f.bytes,
            p: f.p,
        };
        let Some((op, a)) = operands(&mut l, d, b, f.compat)? else {
            if f.text.is_some() || f.marked != 0 || f.compat != 0 || !f.saved.is_empty() {
                return Err(Error::State);
            }
            if let Some(i) = f.form {
                active.remove(&i);
                if result.items.len() >= b.objects {
                    return Err(Error::Limit);
                }
                result.items.push(Item {
                    op: EndForm,
                    operands: vec![],
                    ctm: f.state.ctm,
                    text: None,
                    resources: f.resources,
                    extra: Extra::None,
                })
            }
            frames.pop();
            continue;
        };
        let num = |i: usize| d.number(*a.get(i).ok_or(Error::Operator)?);
        let mut extra = Extra::None;
        let mut child = None;
        let mut adjustment = 0.;
        let s = &mut f.state;
        if matches!(
            op,
            TextMove
                | TextLeadMove
                | Next
                | TextMatrix
                | Show
                | NextShow
                | SpacedShow
                | Adjusted
                | EndText
        ) && f.text.is_none()
        {
            return Err(Error::State);
        }
        match op {
            Save => {
                if f.saved.len() >= b.depth {
                    return Err(Error::Limit);
                }
                f.saved.push(*s)
            }
            Restore => *s = f.saved.pop().ok_or(Error::State)?,
            Transform | TextMatrix => {
                let m = [num(0)?, num(1)?, num(2)?, num(3)?, num(4)?, num(5)?];
                if op == Transform {
                    s.ctm = concat(s.ctm, m)?
                } else {
                    f.line = m;
                    f.text = Some(m)
                }
            }
            Width if num(0)? < 0. => return Err(Error::Range),
            Cap | Join if num(0)? > 2. => return Err(Error::Range),
            Render if num(0)? > 7. => return Err(Error::Range),
            Miter if num(0)? < 1. => return Err(Error::Range),
            Flat if !(0.0..=100.).contains(&num(0)?) => return Err(Error::Range),
            Dash => {
                let arr = d.array(a[0])?;
                let mut ok = arr.is_empty();
                for &i in arr {
                    b.step()?;
                    let n = d.number(i)?;
                    if n < 0. {
                        return Err(Error::Range);
                    }
                    ok |= n > 0.
                }
                if !ok || num(1)? < 0. {
                    return Err(Error::Range);
                }
            }
            Move | Rectangle => f.path = true,
            Line | Curve | CurveV | CurveY | Close | Clip | EvenClip if !f.path => {
                return Err(Error::State)
            }
            Stroke | CloseStroke | Fill | OldFill | EvenFill | Both | EvenBoth | CloseBoth
            | EvenCloseBoth | EndPath => f.path = false,
            BeginText => {
                if f.text.is_some() {
                    return Err(Error::State);
                }
                f.line = IDENTITY;
                f.text = Some(IDENTITY)
            }
            EndText => f.text = None,
            Font => s.size = num(1)?,
            Scale => s.scale = num(0)? / 100.,
            Rise => s.rise = num(0)?,
            Leading => s.leading = num(0)?,
            TextMove | TextLeadMove | Next | NextShow | SpacedShow => {
                let (x, y) = if matches!(op, TextMove | TextLeadMove) {
                    (num(0)?, num(1)?)
                } else {
                    (0., -s.leading)
                };
                if op == TextLeadMove {
                    s.leading = -y
                }
                f.line = shift(f.line, x, y)?;
                f.text = Some(f.line)
            }
            Adjusted => {
                for &i in d.array(a[0])? {
                    b.step()?;
                    if !matches!(d.value(i)?, Value::String(_)) {
                        adjustment -= d.number(i)? * s.size * s.scale / 1000.
                    }
                }
            }
            StrokeGray | Gray | StrokeRgb | Rgb | StrokeCmyk | Cmyk => {
                s.channels[usize::from(matches!(op, StrokeGray | StrokeRgb | StrokeCmyk))] =
                    Some(a.len())
            }
            StrokeSpace | FillSpace => {
                s.channels[usize::from(op == StrokeSpace)] = match d.name(a[0])? {
                    b"DeviceGray" => Some(1),
                    b"DeviceRGB" => Some(3),
                    b"DeviceCMYK" => Some(4),
                    _ => None,
                }
            }
            StrokeColor | FillColor | StrokeSpecial | FillSpecial => {
                let c = s.channels[usize::from(matches!(op, StrokeColor | StrokeSpecial))];
                if c.is_some_and(|n| n != a.len() || d.name(a[n - 1]).is_ok()) {
                    return Err(Error::Operator);
                }
            }
            BeginMark | BeginProps => inc(&mut f.marked, b)?,
            EndMark => dec(&mut f.marked)?,
            Compat => inc(&mut f.compat, b)?,
            EndCompat => dec(&mut f.compat)?,
            Inline => extra = inline(&mut l, d, b)?,
            XObject => {
                let i = resource(doc, f.resources, b"XObject", d.name(a[0])?, b)?;
                let m = doc.dict(i)?;
                if !matches!(doc.value(i)?, Value::Stream(..)) {
                    return Err(Error::Type);
                }
                match doc.name(doc.need(m, b"Subtype", b)?)? {
                    b"Image" => extra = Extra::Image(i),
                    b"Form" => {
                        if !active.insert(i) {
                            return Err(Error::Cycle);
                        }
                        if active.len() > b.depth {
                            return Err(Error::Limit);
                        }
                        let bbox = numbers(doc, doc.need(m, b"BBox", b)?, b)?;
                        let mut state = *s;
                        if let Some(id) = doc.get(m, b"Matrix", b)? {
                            state.ctm = concat(s.ctm, numbers(doc, id, b)?)?
                        }
                        let r = doc.get(m, b"Resources", b)?.unwrap_or(f.resources);
                        doc.dict(r)?;
                        extra = Extra::Form(i, bbox);
                        child = Some(Frame::new(doc.stream(i, b)?, r, state, Some(i)))
                    }
                    _ => return Err(Error::Type),
                }
            }
            _ => {}
        }
        let text = f
            .text
            .map(|m| concat(m, [s.size * s.scale, 0., 0., s.size, 0., s.rise]))
            .transpose()?;
        if adjustment != 0. {
            f.text = Some(shift(f.text.ok_or(Error::State)?, adjustment, 0.)?)
        }
        f.p = l.p;
        if result.items.len() >= b.objects {
            return Err(Error::Limit);
        }
        result.items.push(Item {
            op,
            operands: a,
            ctm: s.ctm,
            text,
            resources: f.resources,
            extra,
        });
        if let Some(c) = child {
            frames.push(c)
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            depth: 8,
            objects: 1000,
            bytes: 4096,
            work: 50000,
            cancel: &|| false,
        }
    }
    fn run(x: &[u8]) -> Result<List> {
        parse(&Document::default(), x.to_vec(), 0, &mut b())
    }
    #[test]
    fn text_line_state_and_adjustment() {
        let list=run(b"BT /A 10 Tf 100 Tz 2 Ts 1 0 0 1 12 40 Tm 0 -12 TD [(A) -200] TJ (B) Tj (C) ' 2 3 (D) \" ET").unwrap();
        let at = |op| {
            list.items
                .iter()
                .find(|i| i.op == op)
                .unwrap()
                .text
                .unwrap()
        };
        assert_eq!(at(Op::Show), [10., 0., 0., 10., 14., 30.]);
        assert_eq!(at(Op::NextShow)[5], 18.);
        assert_eq!(at(Op::SpacedShow)[5], 6.)
    }
    #[test]
    fn paths_clips_and_marked_content() {
        let list=run(b"q 2 0 0 3 5 6 cm /Figure << /MCID 4 >> BDC 1 w 2 J 0 j [3 2] 1 d 0 0 m 1 1 l 1 1 2 3 v 1 2 3 4 y h W* n /DeviceRGB cs 0 1 0 sc 0 0 1 1 re f* /S sh EMC Q BX 1 future EX").unwrap();
        assert_eq!(list.items[2].ctm, [2., 0., 0., 3., 5., 6.]);
        assert_eq!(list.items.last().unwrap().ctm, IDENTITY)
    }
    #[test]
    fn inline_binary_and_filtered() {
        let l =
            run(b"BI /W 4 /H 1 /BPC 8 /CS /G ID  EI  EI BI /W 1 /H 1 /IM true /F /AHx ID 01> EI")
                .unwrap();
        for (i, v) in [b" EI ".as_slice(), b"01>"].into_iter().enumerate() {
            let Extra::Inline(_, bytes) = &l.items[i].extra else {
                panic!()
            };
            assert_eq!(bytes, v)
        }
    }
    fn form(bytes: &str, depth: usize) -> Result<List> {
        let pdf=format!("%PDF-1.4\n1 0 obj << /Type /Catalog /XObject << /Fo 2 0 R >> >> endobj\n2 0 obj << /Subtype /Form /BBox [0 0 1 1] /Matrix [1 0 0 1 2 3] /Length {} >> stream\n{bytes}\nendstream endobj\ntrailer << /Root 1 0 R >>",bytes.len());
        let doc = crate::pdf::parse(pdf.as_bytes(), true, &mut b())?;
        let id = doc.objects[&(1, 0)];
        parse(
            &doc,
            b"/Fo Do /Fo Do".to_vec(),
            id,
            &mut Budget { depth, ..b() },
        )
    }
    #[test]
    fn nested_form_isolation_and_limit() {
        let list = form("0 0 1 1 re S", 2).unwrap();
        assert_eq!(list.items[1].ctm[4], 2.);
        assert_eq!(list.items[4].ctm, IDENTITY);
        assert_eq!(form("/Fo Do", 4).unwrap_err(), Error::Cycle);
        assert_eq!(form("q Q", 0).unwrap_err(), Error::Limit)
    }
    #[test]
    fn operator_errors() {
        for s in [
            "q",
            "Q",
            "0 w w",
            "(x) Tj",
            "BT BT ET ET",
            "[0 0] 1 d",
            "1 0 0 sc",
            "/A BDC",
            "/A BMC",
            "ET",
            "BI /W 1 ID x EI",
            "BT [null] TJ ET",
            "4 J",
            "1 l",
            "0 0 l",
            "bad",
            "q q q q q q q q q",
            "1 2",
        ] {
            assert!(run(s.as_bytes()).is_err(), "{s}")
        }
        assert_eq!(concat([f64::MAX; 6], [2.; 6]), Err(Error::Range));
        assert_eq!(
            parse(
                &Document::default(),
                vec![],
                0,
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
