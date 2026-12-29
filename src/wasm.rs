#![allow(dead_code)]

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub vector: usize,
    pub instructions: usize,
    pub nesting: usize,
    pub locals: u32,
    pub sections: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Magic,
    Version,
    Truncated,
    LebLength,
    LebRange,
    Utf8,
    Section,
    Order,
    Size,
    Type,
    Descriptor,
    Flag,
    Opcode,
    VectorInstruction,
    Else,
    Reserved,
    BlockType,
    Locals,
    FunctionCount,
    DataCount,
    MissingDataCount,
    Limit,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub kind: ErrorKind,
}
type Read<T> = Result<T, Error>;
use ErrorKind as E;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    I32,
    I64,
    F32,
    F64,
    V128,
    Func,
    Extern,
}
impl Ty {
    fn byte(b: u8) -> Option<Self> {
        Some(match b {
            0x7f => Self::I32,
            0x7e => Self::I64,
            0x7d => Self::F32,
            0x7c => Self::F64,
            0x7b => Self::V128,
            0x70 => Self::Func,
            0x6f => Self::Extern,
            _ => return None,
        })
    }
    fn reference(self) -> bool {
        matches!(self, Self::Func | Self::Extern)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    pub params: Vec<Ty>,
    pub results: Vec<Ty>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub min: u32,
    pub max: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalType {
    pub ty: Ty,
    pub mutable: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportType {
    Function(u32),
    Table(Ty, Range),
    Memory(Range),
    Global(GlobalType),
}
#[derive(Debug)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub desc: ImportType,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Table,
    Memory,
    Global,
}
#[derive(Debug)]
pub struct Export {
    pub name: String,
    pub kind: Kind,
    pub index: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Empty,
    Value(Ty),
    Index(u32),
}
#[derive(Debug)]
pub enum Operand {
    None,
    Index(u32),
    Pair(u32, u32),
    Bits(u64),
    Ref(Ty),
    Select(Vec<Ty>),
    Labels(Vec<u32>, u32),
    Control {
        block: Block,
        alternate: Option<usize>,
        end: usize,
    },
}
#[derive(Debug)]
pub struct Instruction {
    pub offset: usize,
    /// Scalar opcode, or 0x100 plus the subopcode after a 0xfc prefix.
    pub op: u16,
    pub arg: Operand,
}
pub type Expr = Vec<Instruction>;
#[derive(Debug)]
pub enum Mode {
    Passive,
    Declarative,
    Active(u32, Expr),
}
#[derive(Debug)]
pub enum Items {
    Functions(Vec<u32>),
    Expressions(Vec<Expr>),
}
#[derive(Debug)]
pub struct Element {
    pub mode: Mode,
    pub ty: Ty,
    pub items: Items,
}
#[derive(Debug)]
pub struct Body {
    pub locals: Vec<(u32, Ty)>,
    pub code: Expr,
}
#[derive(Debug)]
pub struct Custom {
    pub offset: usize,
    pub name: String,
    pub bytes: Vec<u8>,
}
#[derive(Debug, Default)]
pub struct Module {
    pub types: Vec<Signature>,
    pub imports: Vec<Import>,
    pub functions: Vec<u32>,
    pub tables: Vec<(Ty, Range)>,
    pub memories: Vec<Range>,
    pub globals: Vec<(GlobalType, Expr)>,
    pub exports: Vec<Export>,
    pub start: Option<u32>,
    pub elements: Vec<Element>,
    pub count: Option<u32>,
    pub bodies: Vec<Body>,
    pub data: Vec<(Mode, Vec<u8>)>,
    pub custom: Vec<Custom>,
}
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    end: usize,
    limits: Limits,
    cancel: &'a dyn Fn() -> bool,
    remaining: usize,
    data_use: Option<usize>,
}
impl<'a> Reader<'a> {
    fn error(&self, kind: E) -> Error {
        Error {
            offset: self.pos,
            kind,
        }
    }
    fn check(&self, ok: bool) -> Read<()> {
        if (self.cancel)() {
            Err(self.error(E::Cancelled))
        } else if !ok {
            Err(self.error(E::Limit))
        } else {
            Ok(())
        }
    }
    fn take(&mut self, n: usize) -> Read<&'a [u8]> {
        if n > self.end - self.pos {
            return Err(Error {
                offset: self.end,
                kind: E::Truncated,
            });
        }
        let at = self.pos;
        self.pos += n;
        Ok(&self.bytes[at..self.pos])
    }
    fn byte(&mut self) -> Read<u8> {
        Ok(self.take(1)?[0])
    }
    fn expect(&mut self, value: u8, kind: E) -> Read<()> {
        let err = self.error(kind);
        if self.byte()? != value {
            Err(err)
        } else {
            Ok(())
        }
    }
    fn leb(&mut self, bits: u32, signed: bool) -> Read<u64> {
        let mut value = 0;
        let mut shift = 0;
        loop {
            let at = self.pos;
            let b = self.byte()?;
            let left = bits - shift;
            if left <= 7 {
                if b >= 128 {
                    return Err(Error {
                        offset: at,
                        kind: E::LebLength,
                    });
                }
                let extended = if signed && b & (1 << (left - 1)) != 0 {
                    b as i16 - 128
                } else {
                    b as i16
                };
                let bound = 1i16 << (left - u32::from(signed));
                if extended >= bound || extended < -bound {
                    return Err(Error {
                        offset: at,
                        kind: E::LebRange,
                    });
                }
            }
            value |= u64::from(b & 127) << shift;
            shift += 7;
            if b < 128 {
                if signed && b & 64 != 0 && shift < 64 {
                    value |= u64::MAX << shift
                }
                return Ok(value);
            }
        }
    }
    fn u(&mut self) -> Read<u32> {
        Ok(self.leb(32, false)? as u32)
    }
    fn vec<T>(&mut self, mut f: impl FnMut(&mut Self) -> Read<T>) -> Read<Vec<T>> {
        let n = self.u()? as usize;
        self.check(n <= self.limits.vector)?;
        let mut v = Vec::new();
        for _ in 0..n {
            self.check(true)?;
            v.try_reserve(1).map_err(|_| self.error(E::Limit))?;
            v.push(f(self)?)
        }
        Ok(v)
    }
    fn raw(&mut self) -> Read<&'a [u8]> {
        let n = self.u()? as usize;
        self.check(n <= self.limits.vector)?;
        self.take(n)
    }
    fn name(&mut self) -> Read<String> {
        let raw = self.raw()?;
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|e| Error {
                offset: self.pos - raw.len() + e.valid_up_to(),
                kind: E::Utf8,
            })
    }
    fn sized<T>(&mut self, f: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        let n = self.u()? as usize;
        let end = self.end;
        if n > end - self.pos {
            return Err(Error {
                offset: end,
                kind: E::Truncated,
            });
        }
        self.end = self.pos + n;
        let v = f(self)?;
        if self.pos != self.end {
            return Err(self.error(E::Size));
        }
        self.end = end;
        Ok(v)
    }
    fn ty(&mut self) -> Read<Ty> {
        let e = self.error(E::Type);
        Ty::byte(self.byte()?).ok_or(e)
    }
    fn reference(&mut self) -> Read<Ty> {
        let e = self.error(E::Type);
        let t = self.ty()?;
        if t.reference() {
            Ok(t)
        } else {
            Err(e)
        }
    }
    fn flag(&mut self) -> Read<bool> {
        let e = self.error(E::Flag);
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(e),
        }
    }
    fn range(&mut self) -> Read<Range> {
        let max = self.flag()?;
        Ok(Range {
            min: self.u()?,
            max: if max { Some(self.u()?) } else { None },
        })
    }
    fn table(&mut self) -> Read<(Ty, Range)> {
        Ok((self.reference()?, self.range()?))
    }
    fn global(&mut self) -> Read<GlobalType> {
        Ok(GlobalType {
            ty: self.ty()?,
            mutable: self.flag()?,
        })
    }
    fn kind(&mut self) -> Read<Kind> {
        let e = self.error(E::Descriptor);
        Ok(match self.byte()? {
            0 => Kind::Function,
            1 => Kind::Table,
            2 => Kind::Memory,
            3 => Kind::Global,
            _ => return Err(e),
        })
    }
    fn import(&mut self) -> Read<Import> {
        let module = self.name()?;
        let name = self.name()?;
        let desc = match self.kind()? {
            Kind::Function => ImportType::Function(self.u()?),
            Kind::Table => ImportType::Table(self.reference()?, self.range()?),
            Kind::Memory => ImportType::Memory(self.range()?),
            Kind::Global => ImportType::Global(self.global()?),
        };
        Ok(Import { module, name, desc })
    }
    fn block(&mut self) -> Read<Block> {
        let e = self.error(E::BlockType);
        let b = self.byte()?;
        if b == 64 {
            return Ok(Block::Empty);
        }
        if let Some(t) = Ty::byte(b) {
            return Ok(Block::Value(t));
        }
        self.pos -= 1;
        u32::try_from(self.leb(33, true)?)
            .map(Block::Index)
            .map_err(|_| e)
    }
    fn expr(&mut self) -> Read<Expr> {
        use Operand::*;
        let mut code = Expr::new();
        let mut open: Vec<usize> = Vec::new();
        loop {
            self.check(self.remaining > 0)?;
            self.remaining -= 1;
            let offset = self.pos;
            let mut op = u16::from(self.byte()?);
            let pc = code.len();
            let arg = match op {
                2..=4 => {
                    self.check(open.len() < self.limits.nesting)?;
                    open.push(pc);
                    Control {
                        block: self.block()?,
                        alternate: Option::None,
                        end: 0,
                    }
                }
                5 => {
                    let err = Error {
                        offset,
                        kind: E::Else,
                    };
                    let i = *open.last().ok_or(err)?;
                    match &mut code[i] {
                        Instruction {
                            op: 4,
                            arg: Control { alternate, .. },
                            ..
                        } if alternate.is_none() => *alternate = Some(pc),
                        _ => return Err(err),
                    }
                    None
                }
                11 => {
                    if let Some(i) = open.pop() {
                        if let Control { end, .. } = &mut code[i].arg {
                            *end = pc
                        }
                    } else {
                        code.push(Instruction {
                            offset,
                            op,
                            arg: None,
                        });
                        return Ok(code);
                    }
                    None
                }
                12 | 13 | 16 | 0x20..=0x26 | 0xd2 => Index(self.u()?),
                14 => Labels(self.vec(Self::u)?, self.u()?),
                17 | 0x28..=0x3e => Pair(self.u()?, self.u()?),
                0x1c => Select(self.vec(Self::ty)?),
                0x3f | 0x40 => {
                    self.expect(0, E::Reserved)?;
                    None
                }
                0x41 => Bits(self.leb(32, true)? as u32 as u64),
                0x42 => Bits(self.leb(64, true)?),
                0x43 | 0x44 => {
                    let n = if op == 0x43 { 4 } else { 8 };
                    let mut bytes = [0; 8];
                    bytes[..n].copy_from_slice(self.take(n)?);
                    Bits(u64::from_le_bytes(bytes))
                }
                0xd0 => Ref(self.reference()?),
                0 | 1 | 15 | 0x1a | 0x1b | 0x45..=0xc4 | 0xd1 => None,
                0xfc => {
                    let err = self.error(E::Opcode);
                    let sub = self.u()?;
                    if sub > 17 {
                        return Err(err);
                    }
                    op = 0x100 + sub as u16;
                    match sub {
                        0..=7 => None,
                        8 | 9 => {
                            self.data_use.get_or_insert(offset);
                            let idx = self.u()?;
                            if sub == 8 {
                                self.expect(0, E::Reserved)?
                            }
                            Index(idx)
                        }
                        10 | 11 => {
                            self.expect(0, E::Reserved)?;
                            if sub == 10 {
                                self.expect(0, E::Reserved)?
                            }
                            None
                        }
                        12 | 14 => Pair(self.u()?, self.u()?),
                        _ => Index(self.u()?),
                    }
                }
                0xfd => {
                    return Err(Error {
                        offset,
                        kind: E::VectorInstruction,
                    })
                }
                _ => {
                    return Err(Error {
                        offset,
                        kind: E::Opcode,
                    })
                }
            };
            code.push(Instruction { offset, op, arg })
        }
    }
    fn element(&mut self) -> Read<Element> {
        let e = self.error(E::Flag);
        let flag = self.u()?;
        if flag > 7 {
            return Err(e);
        }
        let mode = match flag & 3 {
            0 => Mode::Active(0, self.expr()?),
            1 => Mode::Passive,
            2 => Mode::Active(self.u()?, self.expr()?),
            _ => Mode::Declarative,
        };
        let ty = if flag & 3 == 0 {
            Ty::Func
        } else if flag < 4 {
            self.expect(0, E::Reserved)?;
            Ty::Func
        } else {
            self.reference()?
        };
        let items = if flag < 4 {
            Items::Functions(self.vec(Self::u)?)
        } else {
            Items::Expressions(self.vec(Self::expr)?)
        };
        Ok(Element { mode, ty, items })
    }
    fn data(&mut self) -> Read<(Mode, Vec<u8>)> {
        let e = self.error(E::Flag);
        let mode = match self.u()? {
            0 => Mode::Active(0, self.expr()?),
            1 => Mode::Passive,
            2 => Mode::Active(self.u()?, self.expr()?),
            _ => return Err(e),
        };
        Ok((mode, self.raw()?.to_vec()))
    }
    fn body(&mut self) -> Read<Body> {
        self.sized(|r| {
            let mut total = 0u32;
            let locals = r.vec(|r| {
                let e = r.error(E::Locals);
                let n = r.u()?;
                total = total.checked_add(n).ok_or(e)?;
                r.check(total <= r.limits.locals)?;
                Ok((n, r.ty()?))
            })?;
            Ok(Body {
                locals,
                code: r.expr()?,
            })
        })
    }
    fn module(mut self) -> Read<Module> {
        self.check(self.end <= self.limits.bytes)?;
        for b in *b"\0asm" {
            self.expect(b, E::Magic)?
        }
        for b in [1, 0, 0, 0] {
            self.expect(b, E::Version)?
        }
        let mut m = Module::default();
        let mut last = 0;
        let mut sections = 0;
        while self.pos < self.end {
            sections += 1;
            self.check(sections <= self.limits.sections)?;
            let offset = self.pos;
            let id = self.byte()?;
            let order = match id {
                0..=9 => id,
                12 => 10,
                10 | 11 => id + 1,
                _ => {
                    return Err(Error {
                        offset,
                        kind: E::Section,
                    })
                }
            };
            if id != 0 {
                if order <= last {
                    return Err(Error {
                        offset,
                        kind: E::Order,
                    });
                }
                last = order
            }
            self.sized(|r| {
                match id {
                    0 => {
                        let name = r.name()?;
                        let bytes = r.take(r.end - r.pos)?.to_vec();
                        m.custom.push(Custom {
                            offset,
                            name,
                            bytes,
                        })
                    }
                    1 => {
                        m.types = r.vec(|r| {
                            r.expect(0x60, E::Type)?;
                            Ok(Signature {
                                params: r.vec(Self::ty)?,
                                results: r.vec(Self::ty)?,
                            })
                        })?
                    }
                    2 => m.imports = r.vec(Self::import)?,
                    3 => m.functions = r.vec(Self::u)?,
                    4 => m.tables = r.vec(Self::table)?,
                    5 => m.memories = r.vec(Self::range)?,
                    6 => m.globals = r.vec(|r| Ok((r.global()?, r.expr()?)))?,
                    7 => {
                        m.exports = r.vec(|r| {
                            Ok(Export {
                                name: r.name()?,
                                kind: r.kind()?,
                                index: r.u()?,
                            })
                        })?
                    }
                    8 => m.start = Some(r.u()?),
                    9 => m.elements = r.vec(Self::element)?,
                    12 => m.count = Some(r.u()?),
                    10 => {
                        r.data_use = None;
                        m.bodies = r.vec(Self::body)?;
                        if let (None, Some(offset)) = (m.count, r.data_use) {
                            return Err(Error {
                                offset,
                                kind: E::MissingDataCount,
                            });
                        }
                    }
                    _ => m.data = r.vec(Self::data)?,
                }
                Ok(())
            })?;
        }
        if m.functions.len() != m.bodies.len() {
            return Err(self.error(E::FunctionCount));
        }
        if m.count.is_some_and(|n| n as usize != m.data.len()) {
            return Err(self.error(E::DataCount));
        }
        Ok(m)
    }
}
pub fn decode(bytes: &[u8], limits: Limits, cancel: &dyn Fn() -> bool) -> Read<Module> {
    Reader {
        bytes,
        pos: 0,
        end: bytes.len(),
        limits,
        cancel,
        remaining: limits.instructions,
        data_use: None,
    }
    .module()
}
#[cfg(test)]
const TEST: Limits = Limits {
    bytes: 1 << 20,
    vector: 65536,
    instructions: 50000,
    nesting: 20000,
    locals: u32::MAX,
    sections: 100,
};
#[cfg(test)]
fn binary(sections: &[(u8, &[u8])]) -> Vec<u8> {
    let mut b = b"\0asm\x01\0\0\0".to_vec();
    for &(id, p) in sections {
        b.push(id);
        let mut n = p.len();
        while n >= 128 {
            b.push(n as u8 | 128);
            n >>= 7
        }
        b.push(n as u8);
        b.extend(p)
    }
    b
}
#[cfg(test)]
mod decoding {
    use super::*;
    fn read(b: &[u8]) -> Read<Module> {
        decode(b, TEST, &|| false)
    }
    fn reader(b: &[u8]) -> Reader<'_> {
        Reader {
            bytes: b,
            pos: 0,
            end: b.len(),
            limits: TEST,
            cancel: &|| false,
            remaining: TEST.instructions,
            data_use: None,
        }
    }
    #[test]
    fn leb_padding_and_range() {
        for (b, s, v) in [
            ([0x83, 0], false, Ok(3)),
            ([0xfe, 0x7f], true, Ok(-2)),
            ([0x83, 16], false, Err(E::LebRange)),
            ([0x83, 62], true, Err(E::LebRange)),
            ([255, 123], true, Err(E::LebRange)),
            ([128, 128], true, Err(E::LebLength)),
        ] {
            assert_eq!(
                reader(&b).leb(8, s).map(|v| v as i64).map_err(|e| e.kind),
                v
            )
        }
        for signed in [true, false] {
            for bits in [32u32, 33, 64] {
                let mut b = vec![128; bits.div_ceil(7) as usize];
                assert_eq!(reader(&b).leb(bits, signed).unwrap_err().kind, E::LebLength);
                *b.last_mut().unwrap() = 1 << ((bits - 1) % 7);
                assert_eq!(reader(&b).leb(bits, signed).is_err(), signed);
            }
        }
        assert_eq!(
            reader(&[255, 255, 255, 255, 15]).block(),
            Ok(Block::Index(u32::MAX))
        );
    }
    #[test]
    fn sections() {
        let mut elems = vec![8];
        for f in 0..8 {
            elems.push(f);
            if f & 3 == 2 {
                elems.push(2)
            }
            if f & 1 == 0 {
                elems.extend([65, 0, 11])
            }
            if f & 3 != 0 {
                elems.push(if f < 4 { 0 } else { 111 })
            }
            elems.push(0)
        }
        let b = binary(&[
            (0, &[1, 120, 255]),
            (1, &[1, 96, 7, 127, 126, 125, 124, 123, 112, 111, 0]),
            (
                2,
                &[
                    4, 0, 0, 0, 0, 0, 0, 1, 112, 0, 1, 0, 0, 2, 1, 1, 2, 0, 0, 3, 127, 1,
                ],
            ),
            (3, &[1, 0]),
            (4, &[1, 111, 0, 0]),
            (5, &[1, 0, 0]),
            (6, &[1, 127, 0, 65, 0, 11]),
            (7, &[1, 0, 0, 1]),
            (8, &[0]),
            (9, &elems),
            (12, &[3]),
            (10, &[1, 8, 1, 2, 127, 252, 8, 0, 0, 11]),
            (11, &[3, 0, 65, 0, 11, 0, 1, 1, 9, 2, 0, 65, 0, 11, 0]),
            (0, &[0]),
        ]);
        let m = read(&b).unwrap();
        assert_eq!(m.custom[0].bytes, [255]);
        assert_eq!(m.elements.len(), 8);
        assert_eq!(m.imports.len(), 4);
        assert_eq!(m.data.len(), 3);
        for i in 0..b.len() {
            if let Err(e) = read(&b[..i]) {
                assert!(e.offset <= i)
            }
        }
    }
    #[test]
    fn malformed() {
        for (id, p, k) in [
            (0, &[1, 255][..], E::Utf8),
            (13, &[], E::Section),
            (1, &[0, 0], E::Size),
            (1, &[1, 0], E::Type),
            (2, &[1, 0, 0, 4], E::Descriptor),
            (5, &[1, 2], E::Flag),
            (8, &[], E::Truncated),
            (3, &[1, 0], E::FunctionCount),
            (12, &[1], E::DataCount),
            (10, &[1, 5, 0, 252, 9, 0, 11], E::MissingDataCount),
            (
                10,
                &[1, 10, 2, 255, 255, 255, 255, 15, 127, 1, 127, 11],
                E::Locals,
            ),
        ] {
            assert_eq!(read(&binary(&[(id, p)])).unwrap_err().kind, k)
        }
        assert_eq!(read(&binary(&[(0, &[2, 65, 255])])).unwrap_err().offset, 12);
        assert_eq!(
            read(&binary(&[(1, &[0]), (1, &[0])])).unwrap_err().kind,
            E::Order
        );
        for (i, k) in [(0, E::Magic), (4, E::Version)] {
            let mut b = binary(&[]);
            b[i] = 9;
            assert_eq!(read(&b).unwrap_err(), Error { offset: i, kind: k })
        }
        for (p, k) in [
            (&[5][..], E::Else),
            (&[4, 64, 5, 5], E::Else),
            (&[63, 128, 0], E::Reserved),
            (&[2, 110], E::BlockType),
            (&[253], E::VectorInstruction),
            (&[252, 18], E::Opcode),
            (&[255], E::Opcode),
            (&[2, 64, 11], E::Truncated),
        ] {
            assert_eq!(reader(p).expr().unwrap_err().kind, k)
        }
    }
    #[test]
    fn instruction_immediates() {
        let mut b = vec![
            4, 64, 5, 11, 14, 2, 1, 0, 0, 17, 1, 2, 28, 1, 127, 65, 127, 66, 0, 67, 1, 2, 3, 4, 68,
            0, 0, 0, 0, 0, 0, 0, 128, 208, 112, 209, 210, 0,
        ];
        for op in 40..=62 {
            b.extend([op, 0, 0])
        }
        b.extend(69..=196);
        for sub in 0..=17 {
            b.extend([252, sub]);
            if sub >= 8 {
                b.push(0)
            }
            if matches!(sub, 8 | 10 | 12 | 14) {
                b.push(0)
            }
        }
        b.push(11);
        let v = reader(&b).expr().unwrap();
        assert!(matches!(
            v[0].arg,
            Operand::Control {
                alternate: Some(1),
                end: 2,
                ..
            }
        ));
        assert!(matches!(v[9].arg, Operand::Bits(0x8000000000000000)));
    }
    #[test]
    fn bounded_flat_control() {
        let mut b = [2, 64].repeat(20000);
        b.extend(vec![11; 20001]);
        assert!(reader(&b).expr().is_ok());
        let mut r = reader(&b);
        r.limits.nesting -= 1;
        assert_eq!(r.expr().unwrap_err().kind, E::Limit);
        let m = binary(&[]);
        assert_eq!(decode(&m, TEST, &|| true).unwrap_err().kind, E::Cancelled);
        assert_eq!(
            decode(&m, Limits { bytes: 7, ..TEST }, &|| false)
                .unwrap_err()
                .kind,
            E::Limit
        )
    }
}

#[path = "wasm_exec.rs"]
pub mod exec;
#[path = "wasm_validate.rs"]
pub mod validate;
