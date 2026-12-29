use super::*;

pub trait Host {
    fn invoke(&mut self, args: &[Value]) -> Result<Vec<Value>, HostError>;
}
#[derive(Debug)]
pub struct HostError;
/// Addresses are local to a single store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum External {
    Function(usize),
    Table(usize),
    Memory(usize),
    Global(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstanceId(usize);
pub struct Instantiation<'a> {
    id: InstanceId,
    start: Option<Machine<'a>>,
}
impl Instantiation<'_> {
    pub fn resume(&mut self, fuel: &mut u64, cancel: &dyn Fn() -> bool) -> Run<Option<InstanceId>> {
        if let Some(vm) = &mut self.start {
            if vm.run(fuel, cancel)? == Outcome::Paused {
                return Ok(None);
            }
            self.start = None;
        }
        Ok(Some(self.id))
    }
}
fn matches_range(size: usize, max: Option<u32>, expected: Range) -> bool {
    size >= expected.min as usize && expected.max.is_none_or(|n| max.is_some_and(|m| m <= n))
}
fn constant(store: &Store, inst: &Instance, e: &Expr) -> Run<Value> {
    let i = e.first().ok_or(Type)?;
    match (i.op, &i.arg) {
        (65..=68, Operand::Bits(b)) => {
            Value::from_bits([Ty::I32, Ty::I64, Ty::F32, Ty::F64][i.op as usize - 65], *b)
        }
        (35, Operand::Index(x)) => Ok(at(&store.globals, resolve(&inst.globals, *x)?)?.value),
        (208, Operand::Ref(t)) => Ok(Value::zero(*t)),
        (210, Operand::Index(x)) => Ok(Func(Some(resolve(&inst.functions, *x)?))),
        _ => Err(Type),
    }
}
fn offset(store: &Store, inst: &Instance, e: &Expr) -> Run<u64> {
    if let I32(n) = constant(store, inst, e)? {
        Ok(n.into())
    } else {
        Err(Type)
    }
}
fn checkpoint(cancel: &dyn Fn() -> bool) -> Run {
    if cancel() {
        Err(Cancelled)
    } else {
        Ok(())
    }
}
impl Store {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }
    fn room(&self, counts: &[usize]) -> Run {
        let mut left = self.capacity;
        for n in [
            self.instances.len(),
            self.memories.len(),
            self.tables.len(),
            self.functions.len(),
            self.globals.len(),
        ]
        .iter()
        .chain(counts)
        {
            left = left.checked_sub(*n).ok_or(Limit)?;
        }
        Ok(())
    }
    pub fn host(&mut self, sig: Signature, host: impl Host + 'static) -> Run<External> {
        self.room(&[1])?;
        let id = self.functions.len();
        self.functions.push(Function::Host(sig, Box::new(host)));
        Ok(External::Function(id))
    }
    pub fn memory(&mut self, r: Range, b: Budget) -> Run<External> {
        self.room(&[1])?;
        if r.min > 65536 || r.max.is_some_and(|m| m > 65536 || m < r.min) {
            return Err(Type);
        }
        let mut bytes = vec![];
        grow(&mut bytes, 65536, r.min, r.max, b.pages, 0)?;
        let id = self.memories.len();
        self.memories.push(Memory { bytes, max: r.max });
        Ok(External::Memory(id))
    }
    pub fn table(&mut self, ty: Ty, r: Range, b: Budget) -> Run<External> {
        self.room(&[1])?;
        if !ty.reference() || r.max.is_some_and(|m| m < r.min) {
            return Err(Type);
        }
        let mut values = vec![];
        grow(&mut values, 1, r.min, r.max, b.entries, Value::zero(ty))?;
        let id = self.tables.len();
        self.tables.push(Table {
            values,
            ty,
            max: r.max,
        });
        Ok(External::Table(id))
    }
    pub fn global(&mut self, value: Value, mutable: bool) -> Run<External> {
        self.room(&[1])?;
        self.check(&[value], &[value.ty()])?;
        let id = self.globals.len();
        self.globals.push(Global {
            desc: GlobalType {
                ty: value.ty(),
                mutable,
            },
            value,
        });
        Ok(External::Global(id))
    }
    pub fn bytes(&mut self, id: usize) -> Run<&mut [u8]> {
        Ok(&mut self.memories.get_mut(id).ok_or(Index)?.bytes)
    }
    pub fn entries(&self, id: usize) -> Run<&[Value]> {
        Ok(&at(&self.tables, id)?.values)
    }
    pub fn value(&self, id: usize) -> Run<Value> {
        Ok(at(&self.globals, id)?.value)
    }
    pub fn export(&self, id: InstanceId, name: &str) -> Run<External> {
        let i = at(&self.instances, id.0)?;
        let x = i
            .module
            .module()
            .exports
            .iter()
            .find(|x| x.name == name)
            .ok_or(Index)?;
        Ok(match x.kind {
            Kind::Function => External::Function(resolve(&i.functions, x.index)?),
            Kind::Memory => External::Memory(i.memory.ok_or(Index)?),
            Kind::Table => External::Table(resolve(&i.tables, x.index)?),
            Kind::Global => External::Global(resolve(&i.globals, x.index)?),
        })
    }
    /// Supply externals in declaration order, including repeated module/name pairs.
    pub fn instantiate(
        &mut self,
        module: Rc<Validated>,
        imports: &[External],
        budget: Budget,
        cancel: &dyn Fn() -> bool,
    ) -> Run<Instantiation<'_>> {
        checkpoint(cancel)?;
        let m = module.module();
        let id = self.instances.len();
        if imports.len() != m.imports.len() {
            return Err(ImportMismatch);
        }
        let mut i = Instance {
            module: module.clone(),
            functions: vec![],
            globals: vec![],
            memory: None,
            tables: vec![],
            elements: vec![],
            data: vec![],
        };
        for (req, &ext) in m.imports.iter().zip(imports) {
            checkpoint(cancel)?;
            match (req.desc, ext) {
                (ImportType::Function(x), External::Function(n))
                    if self.function(n)?.1 == at(&m.types, x as usize)? =>
                {
                    i.functions.push(n)
                }
                (ImportType::Global(t), External::Global(n)) if at(&self.globals, n)?.desc == t => {
                    i.globals.push(n)
                }
                (ImportType::Table(t, r), External::Table(n)) => {
                    let a = at(&self.tables, n)?;
                    if t != a.ty || !matches_range(a.values.len(), a.max, r) {
                        return Err(ImportMismatch);
                    }
                    i.tables.push(n)
                }
                (ImportType::Memory(r), External::Memory(n)) => {
                    let a = at(&self.memories, n)?;
                    if !matches_range(a.bytes.len() / 65536, a.max, r) {
                        return Err(ImportMismatch);
                    }
                    i.memory = Some(n)
                }
                _ => return Err(ImportMismatch),
            }
        }
        self.room(&[
            1,
            m.bodies.len(),
            m.memories.len(),
            m.tables.len(),
            m.globals.len(),
        ])?;
        let before = (
            self.functions.len(),
            self.tables.len(),
            self.memories.len(),
            self.globals.len(),
        );
        let prepare = (|| -> Run {
            for body in 0..m.bodies.len() {
                checkpoint(cancel)?;
                i.functions.push(self.functions.len());
                self.functions
                    .push(Function::Defined { instance: id, body })
            }
            for &(t, r) in &m.tables {
                checkpoint(cancel)?;
                i.tables.push(self.tables.len());
                self.table(t, r, budget)?;
            }
            for &r in &m.memories {
                checkpoint(cancel)?;
                i.memory = Some(self.memories.len());
                self.memory(r, budget)?;
            }
            for (ty, expr) in &m.globals {
                checkpoint(cancel)?;
                let v = constant(self, &i, expr)?;
                i.globals.push(self.globals.len());
                self.global(v, ty.mutable)?;
            }
            for e in &m.elements {
                checkpoint(cancel)?;
                let mut values = vec![];
                match &e.items {
                    Items::Functions(fs) => {
                        for &f in fs {
                            checkpoint(cancel)?;
                            values.push(Func(Some(resolve(&i.functions, f)?)))
                        }
                    }
                    Items::Expressions(es) => {
                        for expr in es {
                            checkpoint(cancel)?;
                            values.push(constant(self, &i, expr)?)
                        }
                    }
                }
                i.elements.push(values)
            }
            for (_, bytes) in &m.data {
                checkpoint(cancel)?;
                i.data.push(bytes.clone())
            }
            Ok(())
        })();
        if let Err(t) = prepare {
            self.functions.truncate(before.0);
            self.tables.truncate(before.1);
            self.memories.truncate(before.2);
            self.globals.truncate(before.3);
            return Err(t);
        }
        let start = m.start.map(|n| resolve(&i.functions, n)).transpose()?;
        // Publish addresses before writes. A shared table can retain a live function after a later trap.
        self.instances.push(i);
        for (n, e) in m.elements.iter().enumerate() {
            checkpoint(cancel)?;
            match &e.mode {
                Mode::Active(x, expr) => {
                    let inst = &self.instances[id];
                    let d = offset(self, inst, expr)?;
                    let t = resolve(&inst.tables, *x)?;
                    let vals = &inst.elements[n];
                    let table = &mut self.tables[t].values;
                    let r = region(d, vals.len(), table.len(), TableBounds)?;
                    table[r].copy_from_slice(vals)
                }
                Mode::Declarative => (),
                Mode::Passive => continue,
            }
            self.instances[id].elements[n].clear()
        }
        for (n, (mode, _)) in m.data.iter().enumerate() {
            checkpoint(cancel)?;
            if let Mode::Active(_, expr) = mode {
                let inst = &self.instances[id];
                let d = offset(self, inst, expr)?;
                let data = &inst.data[n];
                let mem = &mut self.memories[inst.memory.ok_or(Index)?].bytes;
                let r = region(d, data.len(), mem.len(), MemoryBounds)?;
                mem[r].copy_from_slice(data);
                self.instances[id].data[n].clear()
            }
        }
        let start = if let Some(addr) = start {
            Some(Machine::begin(self, addr, &[], budget)?)
        } else {
            None
        };
        Ok(Instantiation {
            id: InstanceId(id),
            start,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn module(s: &[(u8, &[u8])]) -> Rc<Validated> {
        Rc::new(validate::compile(&binary(s), TEST, 100, &|| false).unwrap())
    }
    fn ready(s: &mut Store, m: Rc<Validated>, imports: &[External]) -> Run<InstanceId> {
        s.instantiate(m, imports, BUDGET, &|| false)?
            .resume(&mut 50, &|| false)?
            .ok_or(Limit)
    }
    struct Plus;
    impl Host for Plus {
        fn invoke(&mut self, a: &[Value]) -> Result<Vec<Value>, HostError> {
            match a {
                [I32(7)] => Ok(vec![I32(8)]),
                [I32(0)] => Ok(vec![I64(1)]),
                _ => Err(HostError),
            }
        }
    }
    #[test]
    fn host_and_start() {
        let mut s = Store::new(20);
        let m = module(&[
            (1, &[2, 96, 1, 127, 1, 127, 96, 0, 0]),
            (2, &[1, 1, 97, 1, 98, 0, 0]),
            (3, &[1, 1]),
            (6, &[1, 127, 1, 65, 0, 11]),
            (7, &[2, 1, 120, 3, 0, 1, 102, 0, 0]),
            (8, &[1]),
            (10, &[1, 8, 0, 65, 7, 16, 0, 36, 0, 11]),
        ]);
        let h = s
            .host(
                Signature {
                    params: vec![Ty::I32],
                    results: vec![Ty::I32],
                },
                Plus,
            )
            .unwrap();
        let bad = s.host(Signature::default(), Plus).unwrap();
        assert_eq!(ready(&mut s, m.clone(), &[bad]), Err(ImportMismatch));
        assert_eq!(ready(&mut s, m.clone(), &[]), Err(ImportMismatch));
        let mut link = s.instantiate(m, &[h], BUDGET, &|| false).unwrap();
        assert_eq!(link.resume(&mut 2, &|| false), Ok(None));
        let id = link.resume(&mut 3, &|| false).unwrap().unwrap();
        drop(link);
        assert_eq!(s.export(id, "f"), Ok(h));
        assert_eq!(s.export(id, "x"), Ok(External::Global(0)));
        assert_eq!(s.value(0), Ok(I32(8)));
        for (arg, error) in [(0, Type), (1, HostFailure)] {
            assert_eq!(
                Machine::begin(&mut s, 0, &[I32(arg)], BUDGET)
                    .unwrap()
                    .run(&mut 1, &|| false),
                Err(error)
            )
        }
    }
    const IMPORTS: &[u8] = &[2, 0, 0, 1, 112, 1, 1, 4, 0, 0, 2, 1, 1, 2];
    fn shared(s: &mut Store) -> [External; 2] {
        [
            s.table(
                Ty::Func,
                Range {
                    min: 1,
                    max: Some(2),
                },
                BUDGET,
            )
            .unwrap(),
            s.memory(
                Range {
                    min: 1,
                    max: Some(2),
                },
                BUDGET,
            )
            .unwrap(),
        ]
    }
    #[test]
    fn partial_effects() {
        let mut s = Store::new(30);
        let imports = shared(&mut s);
        let m = module(&[
            (1, &[1, 96, 0, 1, 127]),
            (2, IMPORTS),
            (3, &[1, 0]),
            (9, &[1, 0, 65, 0, 11, 1, 0]),
            (10, &[1, 4, 0, 65, 9, 11]),
            (
                11,
                &[2, 0, 65, 0, 11, 1, 42, 0, 65, 255, 255, 3, 11, 2, 7, 8],
            ),
        ]);
        assert_eq!(ready(&mut s, m, &imports), Err(MemoryBounds));
        assert_eq!(s.bytes(0).unwrap()[0], 42);
        assert_eq!(s.bytes(0).unwrap()[65535], 0);
        assert_eq!(s.entries(0).unwrap(), [Func(Some(0))]);
        let other = module(&[
            (1, &[1, 96, 0, 1, 127]),
            (2, IMPORTS),
            (3, &[1, 0]),
            (7, &[3, 1, 116, 1, 0, 1, 109, 2, 0, 1, 102, 0, 0]),
            (10, &[1, 13, 0, 65, 0, 17, 0, 0, 65, 0, 45, 0, 0, 106, 11]),
        ]);
        let id = ready(&mut s, other, &imports).unwrap();
        assert_eq!(s.export(id, "m"), Ok(imports[1]));
        assert_eq!(s.export(id, "t"), Ok(imports[0]));
        assert_eq!(
            Machine::begin(&mut s, 1, &[], BUDGET)
                .unwrap()
                .run(&mut 20, &|| false),
            Ok(Outcome::Returned(vec![I32(51)]))
        )
    }
    #[test]
    fn limits_and_types() {
        let mut s = Store::new(8);
        let g = s.global(I32(1), false).unwrap();
        let req = module(&[(2, &[1, 0, 0, 3, 127, 1])]);
        assert_eq!(ready(&mut s, req, &[g]), Err(ImportMismatch));
        let m = module(&[(2, IMPORTS)]);
        let mut imports = shared(&mut s);
        imports[1] = s.memory(Range { min: 1, max: None }, BUDGET).unwrap();
        assert_eq!(ready(&mut s, m.clone(), &imports), Err(ImportMismatch));
        imports[0] = s
            .table(
                Ty::Extern,
                Range {
                    min: 1,
                    max: Some(1),
                },
                BUDGET,
            )
            .unwrap();
        assert_eq!(ready(&mut s, m.clone(), &imports), Err(ImportMismatch));
        assert!(matches!(
            s.instantiate(m, &imports, BUDGET, &|| true),
            Err(Cancelled)
        ));
        assert_eq!(ready(&mut s, module(&[(5, &[1, 0, 4])]), &[]), Err(Limit));
        assert_eq!(ready(&mut Store::new(0), module(&[]), &[]), Err(Limit))
    }
    #[test]
    fn segment_order_and_start_trap() {
        let mut s = Store::new(20);
        let imports = shared(&mut s);
        let fail = module(&[
            (2, IMPORTS),
            (9, &[1, 0, 65, 2, 11, 0]),
            (11, &[1, 0, 65, 0, 11, 1, 9]),
        ]);
        assert_eq!(ready(&mut s, fail, &imports), Err(TableBounds));
        assert_eq!(s.bytes(0).unwrap()[0], 0);
        let m = module(&[
            (1, &[1, 96, 0, 0]),
            (2, IMPORTS),
            (3, &[1, 0]),
            (8, &[0]),
            (10, &[1, 3, 0, 0, 11]),
            (11, &[2, 0, 65, 0, 11, 1, 9, 0, 65, 0, 11, 1, 3]),
        ]);
        assert_eq!(ready(&mut s, m, &imports), Err(Unreachable));
        assert_eq!(s.bytes(0).unwrap()[0], 3);
    }
}
