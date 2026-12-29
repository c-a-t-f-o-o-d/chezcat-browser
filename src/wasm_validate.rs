use super::*;
use std::collections::BTreeSet;
use Ty::*;

#[derive(Debug, PartialEq, Eq)]
pub enum Invalid {
    Binary(Error),
    Index,
    Range,
    MultipleMemories,
    DuplicateExport,
    Start,
    Constant,
    Undeclared,
    Immutable,
    Alignment,
    Type,
    Stack,
    Label,
    Limit,
    Cancelled,
}
use Invalid as V;
type Check<T = ()> = Result<T, V>;
fn require(b: bool, err: V) -> Check {
    if b {
        Ok(())
    } else {
        Err(err)
    }
}
fn get<T>(v: &[T], i: u32) -> Check<&T> {
    v.get(i as usize).ok_or(V::Index)
}
#[derive(Debug)]
pub struct Validated(pub(super) Module);
impl Validated {
    pub fn module(&self) -> &Module {
        &self.0
    }
}
pub fn compile(
    bytes: &[u8],
    limits: Limits,
    stack: usize,
    cancel: &dyn Fn() -> bool,
) -> Check<Validated> {
    let m = decode(bytes, limits, cancel).map_err(V::Binary)?;
    validate(&m, stack, cancel)?;
    Ok(Validated(m))
}
struct Context<'a> {
    m: &'a Module,
    functions: Vec<u32>,
    tables: Vec<Ty>,
    globals: Vec<GlobalType>,
    memories: usize,
    refs: BTreeSet<u32>,
    stack: usize,
    cancel: &'a dyn Fn() -> bool,
}
impl Context<'_> {
    fn check(&self) -> Check {
        require(!(self.cancel)(), V::Cancelled)
    }
    fn function(&self, x: u32) -> Check<&Signature> {
        get(&self.m.types, *get(&self.functions, x)?)
    }
    fn table(&self, x: u32) -> Check<Ty> {
        get(&self.tables, x).copied()
    }
    fn memory(&self, x: u32) -> Check {
        require((x as usize) < self.memories, V::Index)
    }
    fn add(&mut self, d: ImportType) -> Check {
        if let ImportType::Table(_, r) | ImportType::Memory(r) = d {
            let max = if matches!(d, ImportType::Memory(_)) {
                65536
            } else {
                u32::MAX
            };
            require(
                r.min <= max && r.max.is_none_or(|n| n >= r.min && n <= max),
                V::Range,
            )?
        }
        match d {
            ImportType::Table(t, _) => self.tables.push(t),
            ImportType::Memory(_) => {
                self.memories += 1;
                require(self.memories == 1, V::MultipleMemories)?
            }
            ImportType::Global(t) => self.globals.push(t),
            ImportType::Function(i) => {
                get(&self.m.types, i)?;
                self.functions.push(i)
            }
        }
        Ok(())
    }
    fn declare(&mut self, i: u32) -> Check {
        self.function(i)?;
        self.refs.insert(i);
        Ok(())
    }
    fn constant(&mut self, e: &Expr, ty: Ty) -> Check {
        self.check()?;
        let [i, _] = e.as_slice() else {
            return Err(V::Constant);
        };
        let actual = match (i.op, &i.arg) {
            (65..=68, _) => [I32, I64, F32, F64][i.op as usize - 65],
            (208, Operand::Ref(t)) => *t,
            (210, Operand::Index(n)) => {
                self.declare(*n)?;
                Func
            }
            (35, Operand::Index(n)) => {
                let g = get(&self.globals, *n)?;
                require(!g.mutable, V::Constant)?;
                g.ty
            }
            _ => return Err(V::Constant),
        };
        require(actual == ty, V::Type)
    }
}
fn validate(m: &Module, stack: usize, cancel: &dyn Fn() -> bool) -> Check {
    let mut c = Context {
        m,
        functions: vec![],
        tables: vec![],
        globals: vec![],
        memories: 0,
        refs: BTreeSet::new(),
        stack,
        cancel,
    };
    c.check()?;
    for i in &m.imports {
        c.check()?;
        c.add(i.desc)?
    }
    for &f in &m.functions {
        c.check()?;
        c.add(ImportType::Function(f))?
    }
    for &(t, r) in &m.tables {
        c.check()?;
        c.add(ImportType::Table(t, r))?
    }
    for &r in &m.memories {
        c.add(ImportType::Memory(r))?
    }
    for (g, e) in &m.globals {
        c.constant(e, g.ty)?
    }
    for e in &m.elements {
        c.check()?;
        if let Mode::Active(n, offset) = &e.mode {
            require(c.table(*n)? == e.ty, V::Type)?;
            c.constant(offset, I32)?
        }
        match &e.items {
            Items::Functions(fs) => {
                for &f in fs {
                    c.check()?;
                    c.declare(f)?
                }
            }
            Items::Expressions(es) => {
                for x in es {
                    c.constant(x, e.ty)?
                }
            }
        }
    }
    for (mode, _) in &m.data {
        c.check()?;
        if let Mode::Active(n, e) = mode {
            c.memory(*n)?;
            c.constant(e, I32)?
        }
    }
    c.globals.extend(m.globals.iter().map(|p| p.0));
    let mut names = BTreeSet::new();
    for x in &m.exports {
        c.check()?;
        require(names.insert(&x.name), V::DuplicateExport)?;
        match x.kind {
            Kind::Table => {
                c.table(x.index)?;
            }
            Kind::Memory => c.memory(x.index)?,
            Kind::Global => {
                get(&c.globals, x.index)?;
            }
            Kind::Function => c.declare(x.index)?,
        }
    }
    if let Some(i) = m.start {
        let f = c.function(i)?;
        require(f.params.is_empty() && f.results.is_empty(), V::Start)?
    }
    for (&i, b) in m.functions.iter().zip(&m.bodies) {
        function(&c, b, get(&m.types, i)?)?
    }
    Ok(())
}

struct Frame<'a> {
    kind: u16,
    base: usize,
    input: &'a [Ty],
    output: &'a [Ty],
    dead: bool,
}
struct Stack<'a> {
    values: Vec<Option<Ty>>,
    frames: Vec<Frame<'a>>,
    max: usize,
}
impl<'a> Stack<'a> {
    fn pop(&mut self) -> Check<Option<Ty>> {
        let f = self.frames.last().ok_or(V::Stack)?;
        if self.values.len() == f.base {
            require(f.dead, V::Stack)?;
            Ok(None)
        } else {
            self.values.pop().ok_or(V::Stack)
        }
    }
    fn take(&mut self, t: Ty) -> Check {
        require(self.pop()?.is_none_or(|x| x == t), V::Type)
    }
    fn push(&mut self, t: Option<Ty>) -> Check {
        require(self.values.len() < self.max, V::Limit)?;
        self.values.push(t);
        Ok(())
    }
    fn apply(&mut self, input: &[Ty], output: &[Ty]) -> Check {
        for &t in input.iter().rev() {
            self.take(t)?
        }
        for &t in output {
            self.push(Some(t))?
        }
        Ok(())
    }
    fn label(&self, n: u32) -> Check<&'a [Ty]> {
        let f = self.frames.iter().rev().nth(n as usize).ok_or(V::Label)?;
        Ok(if f.kind == 3 { f.input } else { f.output })
    }
    fn dead(&mut self) -> Check {
        let f = self.frames.last_mut().ok_or(V::Stack)?;
        self.values.truncate(f.base);
        f.dead = true;
        Ok(())
    }
    fn finish(&mut self, alt: bool) -> Check {
        let out = self.frames.last().ok_or(V::Stack)?.output;
        self.apply(out, &[])?;
        let f = self.frames.pop().ok_or(V::Stack)?;
        require(self.values.len() == f.base, V::Stack)?;
        if alt {
            self.frames.push(Frame {
                kind: 5,
                dead: false,
                ..f
            });
            self.apply(&[], f.input)
        } else {
            require(f.kind != 4 || f.input == out, V::Type)?;
            self.apply(&[], out)
        }
    }
}
pub(super) fn mem_type(op: u16) -> (Ty, u32) {
    match op {
        40 | 54 => (I32, 2),
        41 | 55 => (I64, 3),
        42 | 56 => (F32, 2),
        43 | 57 => (F64, 3),
        44 | 45 | 58 => (I32, 0),
        46 | 47 | 59 => (I32, 1),
        48 | 49 | 60 => (I64, 0),
        50 | 51 | 61 => (I64, 1),
        _ => (I64, 2),
    }
}
fn numeric(s: &mut Stack, op: u16) -> Check {
    let (a, b, arity) = match op {
        0x45 => (I32, I32, 1),
        0x46..=0x4f => (I32, I32, 2),
        0x50 => (I64, I32, 1),
        0x51..=0x5a => (I64, I32, 2),
        0x5b..=0x60 => (F32, I32, 2),
        0x61..=0x66 => (F64, I32, 2),
        0x67..=0x69 | 0xc0 | 0xc1 => (I32, I32, 1),
        0x6a..=0x78 => (I32, I32, 2),
        0x79..=0x7b | 0xc2..=0xc4 => (I64, I64, 1),
        0x7c..=0x8a => (I64, I64, 2),
        0x8b..=0x91 => (F32, F32, 1),
        0x92..=0x98 => (F32, F32, 2),
        0x99..=0x9f => (F64, F64, 1),
        0xa0..=0xa6 => (F64, F64, 2),
        0xa7 => (I64, I32, 1),
        0xa8 | 0xa9 | 0xbc | 0x100 | 0x101 => (F32, I32, 1),
        0xaa | 0xab | 0x102 | 0x103 => (F64, I32, 1),
        0xac | 0xad => (I32, I64, 1),
        0xae | 0xaf | 0x104 | 0x105 => (F32, I64, 1),
        0xb0 | 0xb1 | 0xbd | 0x106 | 0x107 => (F64, I64, 1),
        0xb2 | 0xb3 | 0xbe => (I32, F32, 1),
        0xb4 | 0xb5 => (I64, F32, 1),
        0xb6 => (F64, F32, 1),
        0xb7 | 0xb8 => (I32, F64, 1),
        0xb9 | 0xba | 0xbf => (I64, F64, 1),
        0xbb => (F32, F64, 1),
        _ => return Err(V::Type),
    };
    s.apply(&[a, a][..arity], &[b])
}
impl Instruction {
    pub(super) fn indices(&self) -> (u32, u32) {
        match self.arg {
            Operand::Index(a) => (a, 0),
            Operand::Pair(a, b) => (a, b),
            _ => (0, 0),
        }
    }
}
fn function(c: &Context, b: &Body, f: &Signature) -> Check {
    let mut s = Stack {
        values: vec![],
        frames: vec![Frame {
            kind: 0,
            input: &[],
            output: &f.results,
            base: 0,
            dead: false,
        }],
        max: c.stack,
    };
    let mut ends = Vec::new();
    let mut total = f.params.len() as u64;
    for &(n, t) in &b.locals {
        total += u64::from(n);
        ends.push((total, t))
    }
    require(total <= u32::MAX as u64, V::Limit)?;
    for i in &b.code {
        c.check()?;
        let (a, z) = i.indices();
        let op = i.op;
        match (op, &i.arg) {
            (0, _) => s.dead()?,
            (1, _) => (),
            (2..=4, Operand::Control { block, .. }) => {
                let (input, output): (&[Ty], &[Ty]) = match block {
                    Block::Empty => (&[], &[]),
                    Block::Value(t) => (&[], std::slice::from_ref(t)),
                    Block::Index(n) => {
                        let t = get(&c.m.types, *n)?;
                        (&t.params, &t.results)
                    }
                };
                if op == 4 {
                    s.take(I32)?
                }
                s.apply(input, &[])?;
                s.frames.push(Frame {
                    kind: op,
                    input,
                    output,
                    base: s.values.len(),
                    dead: false,
                });
                s.apply(&[], input)?
            }
            (5 | 11, _) => s.finish(op == 5)?,
            (12 | 13, _) => {
                if op == 13 {
                    s.take(I32)?
                }
                let ts = s.label(a)?;
                s.apply(ts, if op == 13 { ts } else { &[] })?;
                if op == 12 {
                    s.dead()?
                }
            }
            (14, Operand::Labels(targets, d)) => {
                s.take(I32)?;
                let out = s.label(*d)?;
                for &n in targets {
                    c.check()?;
                    let ts = s.label(n)?;
                    require(ts.len() == out.len(), V::Type)?;
                    let mut saved = Vec::new();
                    for &t in ts.iter().rev() {
                        let v = s.pop()?;
                        require(v.is_none_or(|v| v == t), V::Type)?;
                        saved.push(v)
                    }
                    for v in saved.into_iter().rev() {
                        s.push(v)?
                    }
                }
                s.apply(out, &[])?;
                s.dead()?
            }
            (15, _) => {
                s.apply(&f.results, &[])?;
                s.dead()?
            }
            (16 | 17, _) => {
                let sig = if op == 16 {
                    c.function(a)?
                } else {
                    require(c.table(z)? == Func, V::Type)?;
                    s.take(I32)?;
                    get(&c.m.types, a)?
                };
                s.apply(&sig.params, &sig.results)?
            }
            (26, _) => {
                s.pop()?;
            }
            (27, _) => {
                s.take(I32)?;
                let x = s.pop()?;
                let y = s.pop()?;
                require(
                    !x.or(y).is_some_and(Ty::reference) && (x.is_none() || y.is_none() || x == y),
                    V::Type,
                )?;
                s.push(x.or(y))?
            }
            (28, Operand::Select(t)) => {
                require(t.len() == 1, V::Type)?;
                s.apply(&[t[0], t[0], I32], t)?
            }
            (32..=34, _) => {
                let t = if let Some(&t) = f.params.get(a as usize) {
                    t
                } else {
                    ends.get(ends.partition_point(|p| p.0 <= u64::from(a)))
                        .ok_or(V::Index)?
                        .1
                };
                if op != 32 {
                    s.take(t)?
                }
                if op != 33 {
                    s.push(Some(t))?
                }
            }
            (35 | 36, _) => {
                let g = get(&c.globals, a)?;
                if op == 35 {
                    s.push(Some(g.ty))?
                } else {
                    require(g.mutable, V::Immutable)?;
                    s.take(g.ty)?
                }
            }
            (37, _) => s.apply(&[I32], &[c.table(a)?])?,
            (38, _) => s.apply(&[I32, c.table(a)?], &[])?,
            (40..=62, _) => {
                c.memory(0)?;
                let (t, n) = mem_type(op);
                require(a <= n, V::Alignment)?;
                if op < 54 {
                    s.apply(&[I32], &[t])?
                } else {
                    s.apply(&[I32, t], &[])?
                }
            }
            (63 | 64, _) => {
                c.memory(0)?;
                if op == 64 {
                    s.take(I32)?
                }
                s.push(Some(I32))?
            }
            (65..=68, _) => s.push(Some([I32, I64, F32, F64][op as usize - 65]))?,
            (208, Operand::Ref(t)) => s.push(Some(*t))?,
            (209, _) => {
                require(s.pop()?.is_none_or(Ty::reference), V::Type)?;
                s.push(Some(I32))?
            }
            (210, _) => {
                c.function(a)?;
                require(c.refs.contains(&a), V::Undeclared)?;
                s.push(Some(Func))?
            }
            (0x108..=0x10b, _) => {
                if op <= 0x109 {
                    get(&c.m.data, a)?;
                }
                if op != 0x109 {
                    c.memory(0)?;
                    s.apply(&[I32; 3], &[])?
                }
            }
            (0x10c, _) => {
                require(get(&c.m.elements, a)?.ty == c.table(z)?, V::Type)?;
                s.apply(&[I32; 3], &[])?
            }
            (0x10d, _) => {
                get(&c.m.elements, a)?;
            }
            (0x10e, _) => {
                require(c.table(a)? == c.table(z)?, V::Type)?;
                s.apply(&[I32; 3], &[])?
            }
            (0x10f, _) => s.apply(&[c.table(a)?, I32], &[I32])?,
            (0x110, _) => {
                c.table(a)?;
                s.push(Some(I32))?
            }
            (0x111, _) => s.apply(&[I32, c.table(a)?, I32], &[])?,
            _ => numeric(&mut s, op)?,
        }
    }
    require(s.frames.is_empty(), V::Stack)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(v: &[(u8, &[u8])]) -> Check {
        compile(&binary(v), TEST, 100, &|| false).map(drop)
    }
    fn code(ops: &[u8], max: usize) -> Check {
        let mut body = vec![1, (ops.len() + 2) as u8, 0];
        body.extend(ops);
        body.push(11);
        compile(
            &binary(&[
                (1, &[2, 96, 0, 0, 96, 2, 127, 126, 2, 126, 127]),
                (3, &[1, 0]),
                (5, &[1, 0, 1]),
                (6, &[1, 127, 0, 65, 0, 11]),
                (10, &body),
            ]),
            TEST,
            max,
            &|| false,
        )
        .map(drop)
    }
    #[test]
    fn control() {
        assert_eq!(code(&[0, 106, 26], 1), Ok(()));
        assert_eq!(code(&[0, 66, 0, 106, 26], 5), Err(V::Type));
        assert_eq!(
            code(&[65, 0, 66, 0, 2, 1, 26, 26, 66, 1, 65, 1, 11, 26, 26], 2),
            Ok(())
        );
        assert_eq!(code(&[65, 0, 66, 0, 3, 1, 12, 0, 11, 26, 26], 2), Ok(()));
        assert_eq!(code(&[65, 0, 4, 127, 65, 1, 11, 26], 2), Err(V::Type));
        assert_eq!(code(&[65, 0, 4, 127, 65, 1, 5, 65, 2, 11, 26], 2), Ok(()));
        assert_eq!(code(&[2, 64, 65, 0, 14, 1, 0, 1, 11], 1), Ok(()));
        assert_eq!(code(&[12, 1], 1), Err(V::Label));
        assert_eq!(code(&[26], 1), Err(V::Stack));
        assert_eq!(code(&[65, 0], 1), Err(V::Stack));
        assert_eq!(code(&[65, 0, 26], 0), Err(V::Limit));
    }
    #[test]
    fn module_rules() {
        assert_eq!(check(&[(2, &[1, 0, 0, 0, 0])]), Err(V::Index));
        assert_eq!(check(&[(4, &[1, 112, 1, 2, 1])]), Err(V::Range));
        assert_eq!(check(&[(5, &[1, 0, 129, 128, 4])]), Err(V::Range));
        assert_eq!(
            check(&[(2, &[1, 0, 0, 2, 0, 0]), (5, &[1, 0, 1])]),
            Err(V::MultipleMemories)
        );
        assert_eq!(
            check(&[(5, &[1, 0, 1]), (7, &[2, 0, 2, 0, 0, 2, 0])]),
            Err(V::DuplicateExport)
        );
        assert_eq!(
            check(&[(1, &[1, 96, 1, 127, 0]), (2, &[1, 0, 0, 0, 0]), (8, &[0])]),
            Err(V::Start)
        );
        assert_eq!(
            check(&[(2, &[1, 0, 0, 3, 127, 1]), (6, &[1, 127, 0, 35, 0, 11])]),
            Err(V::Constant)
        );
        assert_eq!(
            check(&[(2, &[1, 0, 0, 3, 127, 0]), (6, &[1, 127, 0, 35, 0, 11])]),
            Ok(())
        );
        assert_eq!(
            check(&[(6, &[1, 127, 0, 65, 0, 11]), (11, &[1, 1, 0])]),
            Ok(())
        );
        assert_eq!(check(&[(11, &[1, 0, 65, 0, 11, 0])]), Err(V::Index));
        assert_eq!(
            check(&[(4, &[1, 111, 0, 1]), (9, &[1, 0, 65, 0, 11, 0])]),
            Err(V::Type)
        );
        assert_eq!(validate(&Module::default(), 0, &|| true), Err(V::Cancelled));
        assert!(matches!(
            compile(&[], TEST, 0, &|| false),
            Err(V::Binary(_))
        ));
    }
    #[test]
    fn operands() {
        assert_eq!(code(&[210, 0, 26], 3), Err(V::Undeclared));
        assert_eq!(code(&[65, 0, 36, 0], 2), Err(V::Immutable));
        assert_eq!(code(&[65, 0, 40, 3, 0, 26], 2), Err(V::Alignment));
        assert_eq!(code(&[65, 0, 40, 2, 0, 26], 2), Ok(()));
        assert_eq!(code(&[0, 28, 0], 2), Err(V::Type));
        assert_eq!(code(&[0, 32, 0], 2), Err(V::Index));
        for op in (69..=196).chain(256..=263) {
            let mut s = Stack {
                frames: vec![Frame {
                    kind: 0,
                    base: 0,
                    input: &[],
                    output: &[],
                    dead: true,
                }],
                values: vec![],
                max: 1,
            };
            numeric(&mut s, op).unwrap();
            assert_eq!(s.values.len(), 1)
        }
    }
}
