use super::{
    validate::{mem_type, Validated},
    *,
};
use std::rc::Rc;
#[path = "wasm_instances.rs"]
pub mod instances;
#[path = "wasm_numeric.rs"]
mod numeric;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trap {
    Unreachable,
    DivideByZero,
    IntegerOverflow,
    InvalidConversion,
    MemoryBounds,
    TableBounds,
    NullFunction,
    IndirectType,
    Type,
    Index,
    Limit,
    Cancelled,
    Finished,
    ImportMismatch,
    HostFailure,
}
use Trap::*;
type Run<T = ()> = Result<T, Trap>;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Value {
    I32(u32),
    I64(u64),
    F32(u32),
    F64(u64),
    V128(u128),
    Func(Option<usize>),
    Extern(Option<u64>),
}
use Value::*;
impl Value {
    pub fn ty(self) -> Ty {
        match self {
            I32(_) => Ty::I32,
            I64(_) => Ty::I64,
            F32(_) => Ty::F32,
            F64(_) => Ty::F64,
            V128(_) => Ty::V128,
            Func(_) => Ty::Func,
            Extern(_) => Ty::Extern,
        }
    }
    fn zero(t: Ty) -> Self {
        match t {
            Ty::I32 => I32(0),
            Ty::I64 => I64(0),
            Ty::F32 => F32(0),
            Ty::F64 => F64(0),
            Ty::V128 => V128(0),
            Ty::Func => Func(None),
            Ty::Extern => Extern(None),
        }
    }
    fn bits(self) -> Run<u64> {
        match self {
            I32(v) | F32(v) => Ok(v.into()),
            I64(v) | F64(v) => Ok(v),
            _ => Err(Type),
        }
    }
    fn from_bits(t: Ty, b: u64) -> Run<Self> {
        Ok(match t {
            Ty::I32 => I32(b as u32),
            Ty::I64 => I64(b),
            Ty::F32 => F32(b as u32),
            Ty::F64 => F64(b),
            _ => return Err(Type),
        })
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub calls: usize,
    pub locals: usize,
    pub values: usize,
    pub labels: usize,
    pub pages: u32,
    pub entries: u32,
}
struct Memory {
    bytes: Vec<u8>,
    max: Option<u32>,
}
struct Table {
    ty: Ty,
    values: Vec<Value>,
    max: Option<u32>,
}
struct Global {
    desc: GlobalType,
    value: Value,
}
enum Function {
    Defined { instance: usize, body: usize },
    Host(Signature, Box<dyn instances::Host>),
}
struct Instance {
    module: Rc<Validated>,
    functions: Vec<usize>,
    memory: Option<usize>,
    tables: Vec<usize>,
    globals: Vec<usize>,
    elements: Vec<Vec<Value>>,
    data: Vec<Vec<u8>>,
}
#[derive(Default)]
pub struct Store {
    capacity: usize,
    instances: Vec<Instance>,
    functions: Vec<Function>,
    memories: Vec<Memory>,
    tables: Vec<Table>,
    globals: Vec<Global>,
}
fn at<T>(v: &[T], i: usize) -> Run<&T> {
    v.get(i).ok_or(Index)
}
fn resolve(v: &[usize], i: u32) -> Run<usize> {
    at(v, i as usize).copied()
}
impl Store {
    fn function(&self, n: usize) -> Run<(&Function, &Signature)> {
        let f = at(&self.functions, n)?;
        match f {
            Function::Host(sig, _) => Ok((f, sig)),
            Function::Defined { instance, body } => {
                let m = at(&self.instances, *instance)?.module.module();
                Ok((f, at(&m.types, resolve_type(m, *body)?)?))
            }
        }
    }
    fn check(&self, args: &[Value], ts: &[Ty]) -> Run {
        if args.len() != ts.len() {
            return Err(Type);
        }
        for (&v, &t) in args.iter().zip(ts) {
            if v.ty() != t {
                return Err(Type);
            }
            if let Func(Some(n)) = v {
                at(&self.functions, n)?;
            }
        }
        Ok(())
    }
}
fn resolve_type(m: &Module, i: usize) -> Run<usize> {
    Ok(*at(&m.functions, i)? as usize)
}
fn region(start: u64, n: usize, len: usize, trap: Trap) -> Run<std::ops::Range<usize>> {
    let i = usize::try_from(start).map_err(|_| trap)?;
    let end = i.checked_add(n).filter(|&end| end <= len).ok_or(trap)?;
    Ok(i..end)
}
fn grow<T: Copy>(
    v: &mut Vec<T>,
    unit: usize,
    by: u32,
    max: Option<u32>,
    limit: u32,
    value: T,
) -> Run<u32> {
    let old = (v.len() / unit) as u32;
    let Some(size) = old
        .checked_add(by)
        .filter(|&n| n <= max.unwrap_or(u32::MAX))
    else {
        return Ok(u32::MAX);
    };
    if size > limit {
        return Err(Limit);
    }
    let n = (size as usize).checked_mul(unit).ok_or(Limit)?;
    if v.try_reserve_exact(n - v.len()).is_err() {
        return Err(Limit);
    }
    v.resize(n, value);
    Ok(old)
}
#[derive(Clone, Copy)]
struct Label {
    base: usize,
    arity: usize,
    target: usize,
    repeat: bool,
}
struct Call {
    instance: usize,
    body: usize,
    pc: usize,
    labels: usize,
    base: usize,
    results: usize,
    locals: Vec<Value>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Paused,
    Returned(Vec<Value>),
}
pub struct Machine<'a> {
    store: &'a mut Store,
    budget: Budget,
    values: Vec<Value>,
    calls: Vec<Call>,
    labels: Vec<Label>,
    locals: usize,
    finished: bool,
    pending: Option<(usize, usize)>,
}
impl<'a> Machine<'a> {
    pub fn begin(
        store: &'a mut Store,
        address: usize,
        args: &[Value],
        budget: Budget,
    ) -> Run<Self> {
        store.check(args, &store.function(address)?.1.params)?;
        if args.len() > budget.values {
            return Err(Limit);
        }
        let mut vm = Self {
            store,
            budget,
            values: args.to_vec(),
            calls: vec![],
            labels: vec![],
            locals: 0,
            finished: false,
            pending: None,
        };
        vm.call(address, None)?;
        Ok(vm)
    }
    fn call(&mut self, address: usize, expected: Option<&Signature>) -> Run {
        let (f, sig) = self.store.function(address)?;
        if expected.is_some_and(|t| t != sig) {
            return Err(IndirectType);
        }
        if self.calls.len() >= self.budget.calls {
            return Err(Limit);
        }
        let base = self
            .values
            .len()
            .checked_sub(sig.params.len())
            .ok_or(Type)?;
        self.store.check(&self.values[base..], &sig.params)?;
        let Function::Defined { instance, body } = *f else {
            self.pending = Some((address, base));
            return Ok(());
        };
        let m = self.store.instances[instance].module.module();
        let b = at(&m.bodies, body)?;
        let mut n = sig.params.len();
        for &(count, _) in &b.locals {
            n = n.checked_add(count as usize).ok_or(Limit)?
        }
        self.locals = self
            .locals
            .checked_add(n)
            .filter(|&n| n <= self.budget.locals)
            .ok_or(Limit)?;
        let mut locals = Vec::new();
        locals.try_reserve_exact(n).map_err(|_| Limit)?;
        locals.extend(self.values.drain(base..));
        for &(count, t) in &b.locals {
            locals.resize(locals.len() + count as usize, Value::zero(t))
        }
        self.calls.push(Call {
            instance,
            body,
            pc: 0,
            labels: self.labels.len(),
            base,
            results: sig.results.len(),
            locals,
        });
        Ok(())
    }
    fn push(&mut self, v: Value) -> Run {
        if self.values.len() >= self.budget.values {
            return Err(Limit);
        }
        self.values.push(v);
        Ok(())
    }
    fn pop(&mut self) -> Run<Value> {
        self.values.pop().ok_or(Type)
    }
    fn int(&mut self) -> Run<u32> {
        if let I32(x) = self.pop()? {
            Ok(x)
        } else {
            Err(Type)
        }
    }
    fn keep(&mut self, base: usize, n: usize) -> Run {
        let i = self
            .values
            .len()
            .checked_sub(n)
            .filter(|&i| i >= base)
            .ok_or(Type)?;
        self.values.drain(base..i);
        Ok(())
    }
    fn leave(&mut self) -> Run {
        let f = self.calls.pop().ok_or(Type)?;
        self.labels.truncate(f.labels);
        self.locals -= f.locals.len();
        self.keep(f.base, f.results)
    }
    fn jump(&mut self, depth: u32) -> Run {
        let f = self.calls.last_mut().ok_or(Type)?;
        let len = self.labels.len() - f.labels;
        if depth as usize == len {
            return self.leave();
        }
        if depth as usize > len {
            return Err(Index);
        }
        let i = self.labels.len() - 1 - depth as usize;
        let l = self.labels[i];
        f.pc = l.target;
        self.labels.truncate(i + usize::from(l.repeat));
        self.keep(l.base, l.arity)
    }
    /// One unit per instruction, including calls and bulk operations. A pause leaves the next instruction untouched.
    pub fn run(&mut self, fuel: &mut u64, cancel: &dyn Fn() -> bool) -> Run<Outcome> {
        if self.finished {
            return Err(Finished);
        }
        while !self.calls.is_empty() || self.pending.is_some() {
            if cancel() {
                return Err(Cancelled);
            }
            if *fuel == 0 {
                return Ok(Outcome::Paused);
            }
            *fuel -= 1;
            if let Err(t) = self.step() {
                self.finished = true;
                return Err(t);
            }
        }
        self.finished = true;
        Ok(Outcome::Returned(std::mem::take(&mut self.values)))
    }
    fn step(&mut self) -> Run {
        if let Some((addr, base)) = self.pending.take() {
            let Function::Host(sig, host) = &mut self.store.functions[addr] else {
                return Err(Index);
            };
            if sig.results.len() > self.budget.values.saturating_sub(base) {
                return Err(Limit);
            }
            let results = host.invoke(&self.values[base..]).map_err(|_| HostFailure)?;
            self.store
                .check(&results, &self.store.function(addr)?.1.results)?;
            self.values.truncate(base);
            self.values.extend(results);
            return Ok(());
        }
        let k = self.calls.len() - 1;
        let f = &mut self.calls[k];
        let id = f.instance;
        let module = self.store.instances[id].module.clone();
        let m = module.module();
        let i = at(&at(&m.bodies, f.body)?.code, f.pc)?;
        f.pc += 1;
        let op = i.op;
        let (a, z) = i.indices();
        let index = a as usize;
        match (op, &i.arg) {
            (0, _) => return Err(Unreachable),
            (1, _) => (),
            (
                2..=4,
                Operand::Control {
                    block,
                    end,
                    alternate,
                },
            ) => {
                let (p, r) = match block {
                    Block::Empty => (0, 0),
                    Block::Value(_) => (0, 1),
                    Block::Index(n) => {
                        let t = at(&m.types, *n as usize)?;
                        (t.params.len(), t.results.len())
                    }
                };
                let skip = op == 4 && self.int()? == 0;
                if self.labels.len() >= self.budget.labels {
                    return Err(Limit);
                }
                let repeat = op == 3;
                let f = &mut self.calls[k];
                self.labels.push(Label {
                    base: self.values.len().checked_sub(p).ok_or(Type)?,
                    arity: if repeat { p } else { r },
                    target: if repeat { f.pc } else { end + 1 },
                    repeat,
                });
                if skip {
                    f.pc = alternate.map_or(*end, |x| x + 1)
                }
            }
            (5, _) => self.jump(0)?,
            (11, _) => {
                if self.labels.len() == f.labels {
                    self.leave()?
                } else {
                    self.labels.pop();
                }
            }
            (12 | 13, _) => {
                if op == 12 || self.int()? != 0 {
                    self.jump(a)?
                }
            }
            (14, Operand::Labels(ns, d)) => {
                let n = self.int()? as usize;
                self.jump(ns.get(n).copied().unwrap_or(*d))?
            }
            (15, _) => self.leave()?,
            (16, _) => self.call(resolve(&self.store.instances[id].functions, a)?, None)?,
            (17, _) => {
                let n = self.int()? as usize;
                let t = self.table(id, z)?;
                let Func(addr) = *t.values.get(n).ok_or(TableBounds)? else {
                    return Err(Type);
                };
                self.call(addr.ok_or(NullFunction)?, Some(at(&m.types, index)?))?
            }
            (26, _) => {
                self.pop()?;
            }
            (27 | 28, _) => {
                let cond = self.int()?;
                let y = self.pop()?;
                let x = self.pop()?;
                self.push(if cond == 0 { y } else { x })?
            }
            (32, _) => {
                let v = *at(&f.locals, index)?;
                self.push(v)?
            }
            (33 | 34, _) => {
                let v = self.pop()?;
                *self.calls[k].locals.get_mut(index).ok_or(Index)? = v;
                if op == 34 {
                    self.push(v)?
                }
            }
            (35 | 36, _) => {
                let g = resolve(&self.store.instances[id].globals, a)?;
                if op == 35 {
                    self.push(self.store.globals[g].value)?
                } else {
                    let v = self.pop()?;
                    self.store.globals[g].value = v
                }
            }
            (37, _) => {
                let n = self.int()? as usize;
                let v = *self.table(id, a)?.values.get(n).ok_or(TableBounds)?;
                self.push(v)?
            }
            (38, _) => {
                let v = self.pop()?;
                let n = self.int()? as usize;
                *self.table(id, a)?.values.get_mut(n).ok_or(TableBounds)? = v
            }
            (40..=64 | 0x108..=0x10b, _) => self.memory(id, op, a, z)?,
            (65..=68, Operand::Bits(b)) => self.push(Value::from_bits(
                [Ty::I32, Ty::I64, Ty::F32, Ty::F64][op as usize - 65],
                *b,
            )?)?,
            (208, Operand::Ref(t)) => self.push(Value::zero(*t))?,
            (209, _) => {
                let v = self.pop()?;
                self.push(I32(matches!(v, Func(None) | Extern(None)) as u32))?
            }
            (210, _) => self.push(Func(Some(resolve(&self.store.instances[id].functions, a)?)))?,
            (0x10c..=0x111, _) => self.tables(id, op, a, z)?,
            _ => {
                let v = numeric::eval(op, &mut self.values)?;
                self.push(v)?
            }
        }
        Ok(())
    }
    fn table(&mut self, id: usize, i: u32) -> Run<&mut Table> {
        let t = resolve(&self.store.instances[id].tables, i)?;
        self.store.tables.get_mut(t).ok_or(Index)
    }
    fn tables(&mut self, id: usize, op: u16, a: u32, z: u32) -> Run {
        if op == 0x10d {
            self.store.instances[id]
                .elements
                .get_mut(a as usize)
                .ok_or(Index)?
                .clear();
            return Ok(());
        }
        if op == 0x110 {
            let n = self.table(id, a)?.values.len();
            return self.push(I32(n as u32));
        }
        let n = self.int()?;
        if op == 0x10f {
            let v = self.pop()?;
            let cap = self.budget.entries;
            let t = self.table(id, a)?;
            let old = grow(&mut t.values, 1, n, t.max, cap, v)?;
            return self.push(I32(old));
        }
        let n = n as usize;
        let src = self.pop()?;
        let dst = self.int()? as u64;
        let inst = &self.store.instances[id];
        let d = resolve(&inst.tables, if op == 0x10c { z } else { a })?;
        let tables = &mut self.store.tables;
        let dr = region(dst, n, tables[d].values.len(), TableBounds)?;
        if op == 0x111 {
            tables[d].values[dr].fill(src);
            return Ok(());
        }
        let I32(x) = src else { return Err(Type) };
        if op == 0x10c {
            let e = at(&inst.elements, a as usize)?;
            let sr = region(x.into(), n, e.len(), TableBounds)?;
            tables[d].values[dr].copy_from_slice(&e[sr])
        } else {
            let s = resolve(&inst.tables, z)?;
            let sr = region(x.into(), n, tables[s].values.len(), TableBounds)?;
            if s == d {
                tables[d].values.copy_within(sr, dr.start)
            } else {
                for (to, from) in dr.zip(sr) {
                    tables[d].values[to] = tables[s].values[from]
                }
            }
        }
        Ok(())
    }
    fn memory(&mut self, id: usize, op: u16, a: u32, z: u32) -> Run {
        if op == 0x109 {
            self.store.instances[id]
                .data
                .get_mut(a as usize)
                .ok_or(Index)?
                .clear();
            return Ok(());
        }
        let mid = self.store.instances[id].memory.ok_or(Index)?;
        match op {
            40..=62 => {
                let store = op >= 54;
                let (ty, width) = mem_type(op);
                let n = 1usize << width;
                let bits = if store { self.pop()?.bits()? } else { 0 };
                let addr = u64::from(self.int()?) + u64::from(z);
                let mem = &mut self.store.memories[mid].bytes;
                let r = region(addr, n, mem.len(), MemoryBounds)?;
                if store {
                    mem[r].copy_from_slice(&bits.to_le_bytes()[..n])
                } else {
                    let mut buf = [0; 8];
                    buf[..n].copy_from_slice(&mem[r]);
                    let mut bits = u64::from_le_bytes(buf);
                    if matches!(op, 44 | 46 | 48 | 50 | 52) {
                        let shift = 64 - n * 8;
                        bits = (((bits << shift) as i64) >> shift) as u64
                    }
                    self.push(Value::from_bits(ty, bits)?)?
                }
            }
            63 => self.push(I32((self.store.memories[mid].bytes.len() / 65536) as u32))?,
            64 => {
                let n = self.int()?;
                let m = &mut self.store.memories[mid];
                let old = grow(
                    &mut m.bytes,
                    65536,
                    n,
                    Some(m.max.unwrap_or(65536)),
                    self.budget.pages,
                    0,
                )?;
                self.push(I32(old))?
            }
            _ => {
                let n = self.int()? as usize;
                let s = self.int()? as u64;
                let d = self.int()? as u64;
                let mem = &mut self.store.memories[mid].bytes;
                let dr = region(d, n, mem.len(), MemoryBounds)?;
                match op {
                    0x108 => {
                        let data = at(&self.store.instances[id].data, a as usize)?;
                        let sr = region(s, n, data.len(), MemoryBounds)?;
                        mem[dr].copy_from_slice(&data[sr])
                    }
                    0x10a => {
                        let sr = region(s, n, mem.len(), MemoryBounds)?;
                        mem.copy_within(sr, dr.start)
                    }
                    _ => mem[dr].fill(s as u8),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
const BUDGET: Budget = Budget {
    calls: 20000,
    locals: 20000,
    values: 20000,
    labels: 20000,
    pages: 3,
    entries: 8,
};
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(ops: &[u8]) -> Store {
        let mut body = vec![1, (ops.len() + 2) as u8, 0];
        body.extend(ops);
        body.push(11);
        let bytes = binary(&[
            (1, &[2, 96, 0, 1, 127, 96, 0, 0]),
            (3, &[1, 0]),
            (4, &[1, 112, 0, 2]),
            (5, &[1, 1, 1, 2]),
            (6, &[1, 127, 1, 65, 0, 11]),
            (7, &[1, 0, 0, 0]),
            (9, &[1, 1, 0, 1, 0]),
            (12, &[1]),
            (10, &body),
            (11, &[1, 1, 2, 255, 9]),
        ]);
        let module = Rc::new(validate::compile(&bytes, TEST, 100, &|| false).unwrap());
        Store {
            instances: vec![Instance {
                module,
                functions: vec![0],
                memory: Some(0),
                tables: vec![0],
                globals: vec![0],
                elements: vec![vec![Func(Some(0))]],
                data: vec![vec![255, 9]],
            }],
            capacity: 100,
            functions: vec![Function::Defined {
                instance: 0,
                body: 0,
            }],
            memories: vec![Memory {
                bytes: vec![0; 65536],
                max: Some(2),
            }],
            tables: vec![Table {
                ty: Ty::Func,
                values: vec![Func(None); 2],
                max: None,
            }],
            globals: vec![Global {
                desc: GlobalType {
                    ty: Ty::I32,
                    mutable: true,
                },
                value: I32(0),
            }],
        }
    }
    fn execute(ops: &[u8]) -> Run<Outcome> {
        Machine::begin(&mut fixture(ops), 0, &[], BUDGET)?.run(&mut 100000, &|| false)
    }
    fn result(v: u32) -> Run<Outcome> {
        Ok(Outcome::Returned(vec![I32(v)]))
    }
    #[test]
    fn fuel_and_frames() {
        let mut store = fixture(&[65, 1, 36, 0, 35, 0, 65, 2, 106]);
        assert!(matches!(
            Machine::begin(&mut store, 1, &[], BUDGET),
            Err(Index)
        ));
        assert!(matches!(
            Machine::begin(&mut store, 0, &[I32(0)], BUDGET),
            Err(Type)
        ));
        let mut vm = Machine::begin(&mut store, 0, &[], BUDGET).unwrap();
        assert_eq!(vm.run(&mut 1, &|| true), Err(Cancelled));
        for _ in 0..5 {
            assert_eq!(vm.run(&mut 1, &|| false), Ok(Outcome::Paused))
        }
        assert_eq!(vm.run(&mut 1, &|| false), result(3));
        assert_eq!(vm.run(&mut 1, &|| false), Err(Finished));
        assert_eq!(execute(&[16, 0]), Err(Limit));
        assert_eq!(execute(&[0]), Err(Unreachable));
        assert_eq!(execute(&[65, 0, 4, 127, 65, 1, 5, 65, 2, 11]), result(2));
        assert_eq!(execute(&[2, 127, 65, 2, 65, 0, 14, 1, 0, 0, 11]), result(2));
        assert_eq!(
            execute(&[65, 3, 36, 0, 3, 64, 35, 0, 65, 1, 107, 36, 0, 35, 0, 13, 0, 11, 35, 0]),
            result(0)
        )
    }
    #[test]
    fn memory_and_bulk() {
        assert_eq!(execute(&[65, 127, 40, 2, 1]), Err(MemoryBounds));
        assert_eq!(
            execute(&[65, 1, 65, 127, 58, 0, 0, 65, 1, 44, 0, 0]),
            result(u32::MAX)
        );
        assert_eq!(execute(&[65, 1, 64, 0, 26, 63, 0]), result(2));
        assert_eq!(execute(&[65, 2, 64, 0]), result(u32::MAX));
        assert_eq!(
            execute(&[
                65, 0, 65, 0, 65, 2, 252, 8, 0, 0, 252, 9, 0, 65, 1, 65, 0, 65, 2, 252, 10, 0, 0,
                65, 2, 45, 0, 0
            ]),
            result(9)
        );
        assert_eq!(
            execute(&[252, 9, 0, 65, 0, 65, 0, 65, 1, 252, 8, 0, 0, 65, 0]),
            Err(MemoryBounds)
        );
        assert_eq!(
            execute(&[65, 0, 65, 127, 65, 8, 252, 11, 0, 65, 4, 40, 0, 0]),
            result(u32::MAX)
        )
    }
    #[test]
    fn references() {
        assert_eq!(execute(&[65, 0, 17, 0, 0]), Err(NullFunction));
        assert_eq!(execute(&[65, 2, 17, 0, 0]), Err(TableBounds));
        assert_eq!(
            execute(&[65, 0, 210, 0, 38, 0, 65, 0, 17, 1, 0, 65, 0]),
            Err(IndirectType)
        );
        assert_eq!(
            execute(&[
                65, 0, 65, 0, 65, 1, 252, 12, 0, 0, 252, 13, 0, 65, 1, 65, 0, 65, 1, 252, 14, 0, 0,
                65, 1, 37, 0, 209
            ]),
            result(0)
        );
        assert_eq!(
            execute(&[208, 112, 65, 2, 252, 15, 0, 26, 252, 16, 0]),
            result(4)
        );
        assert_eq!(
            execute(&[65, 0, 210, 0, 65, 2, 252, 17, 0, 65, 1, 37, 0, 209]),
            result(0)
        )
    }
    #[test]
    fn integer_edges() {
        assert_eq!(execute(&[65, 1, 65, 0, 109]), Err(DivideByZero));
        assert_eq!(
            execute(&[65, 128, 128, 128, 128, 120, 65, 127, 109]),
            Err(IntegerOverflow)
        );
        assert_eq!(
            execute(&[65, 128, 128, 128, 128, 120, 65, 127, 111]),
            result(0)
        );
        assert_eq!(execute(&[65, 1, 65, 33, 116]), result(2));
        assert_eq!(execute(&[65, 255, 1, 192]), result(u32::MAX));
        assert_eq!(execute(&[65, 127, 65, 1, 72]), result(1));
        assert_eq!(execute(&[65, 127, 65, 1, 73]), result(0))
    }
    #[test]
    fn floating_edges() {
        let f = |x: f32| F32(x.to_bits());
        let d = |x: f64| F64(x.to_bits());
        for (op, v, r) in [
            (0x90, vec![f(2.5)], Ok(f(2.0))),
            (0x90, vec![f(-0.5)], Ok(f(-0.0))),
            (0x96, vec![f(0.), f(-0.)], Ok(f(-0.))),
            (0xa5, vec![d(-0.), d(0.)], Ok(d(0.))),
            (0x98, vec![F32(0x7f800001), f(-1.)], Ok(F32(0xff800001))),
            (0x92, vec![F32(0x7f800001), f(1.)], Ok(f(f32::NAN))),
            (0xb0, vec![d(9223372036854775808.)], Err(IntegerOverflow)),
            (0xb0, vec![d(-9223372036854775808.)], Ok(I64(1 << 63))),
            (0xaa, vec![d(-2147483648.9)], Ok(I32(1 << 31))),
            (0xab, vec![d(-0.99)], Ok(I32(0))),
            (0xa8, vec![f(f32::NAN)], Err(InvalidConversion)),
            (0x107, vec![d(f64::INFINITY)], Ok(I64(u64::MAX))),
            (0x100, vec![f(f32::NAN)], Ok(I32(0))),
        ] {
            assert_eq!(numeric::eval(op, &mut v.clone()), r)
        }
    }
}
