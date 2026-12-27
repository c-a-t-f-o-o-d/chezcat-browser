use super::*;
use std::cmp::Ordering;

pub type Properties = BTreeMap<String, usize>;

// Child offsets refer to the same value. A missing slot is a hole.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Date(f64),
    String(Vec<u16>),
    Binary(Vec<u8>),
    Detached,
    Shared,
    Array(Vec<Option<usize>>, Properties),
    Object(Properties),
    Blob { bytes: Vec<u8>, mime: String, file: Option<(String, i64)> },
}

impl Node {
    pub fn text(s: &str) -> Self { Self::String(s.encode_utf16().collect()) }

    fn properties(&self) -> Option<&Properties> {
        match self {
            Self::Object(p) | Self::Array(_, p) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    nodes: Rc<Vec<Node>>,
    root: usize,
    size: usize,
    detached: bool,
}

impl Value {
    pub fn new(nodes: Vec<Node>, root: usize, work: &mut Work) -> Result<Self> {
        work.items(nodes.len())?;
        if root >= nodes.len() { return Err(Error::DataClone); }
        let mut size = 0;
        let mut detached = false;
        for node in &nodes {
            work.charge(1)?;
            let extra = match node {
                Node::Array(items, _) => {
                    work.items(items.len())?;
                    if items.iter().flatten().any(|&id| id >= nodes.len()) {
                        return Err(Error::DataClone);
                    }
                    items.len().checked_mul(8).ok_or(Error::Limit)?
                }
                Node::String(s) => s.len().checked_mul(2).ok_or(Error::Limit)?,
                Node::Binary(b) => b.len(),
                Node::Detached | Node::Shared => { detached = true; 0 }
                Node::Blob { bytes, mime, file } => {
                    sum(sum(bytes.len(), mime.len())?, file.as_ref().map_or(0, |f| f.0.len()))?
                }
                _ => 0,
            };
            size = sum(size, sum(24, extra)?)?;
            if let Some(props) = node.properties() {
                work.items(props.len())?;
                for (name, &id) in props {
                    if id >= nodes.len() { return Err(Error::DataClone); }
                    size = sum(size, sum(8, name.len())?)?;
                }
            }
        }
        work.bytes(size)?;
        Ok(Self { nodes: Rc::new(nodes), root, size, detached })
    }

    pub fn scalar(node: Node, work: &mut Work) -> Result<Self> {
        Self::new(vec![node], 0, work)
    }

    pub fn root(&self) -> &Node { &self.nodes[self.root] }
    pub fn nodes(&self) -> &[Node] { &self.nodes }
    pub fn size(&self) -> usize { self.size }

    pub(super) fn storable(&self, work: &mut Work) -> Result<()> {
        work.bytes(self.size)?;
        if self.detached { return Err(Error::DataClone); }
        Ok(())
    }

    pub fn compare(&self, other: &Self, work: &mut Work) -> Result<i8> {
        let left = self.key(work).map_err(data_error)?;
        let right = other.key(work).map_err(data_error)?;
        Ok(left.compare(&right))
    }

    pub fn key(&self, work: &mut Work) -> Result<Key> {
        self.key_at(self.root, 0, &mut BTreeSet::new(), work)
    }

    fn key_at(&self, root: usize, base: usize, seen: &mut BTreeSet<usize>, work: &mut Work) -> Result<Key> {
        let mut pending = vec![Some(root)];
        let mut out = Vec::new();
        let mut depth = 0;
        let mut size = 0;
        while let Some(item) = pending.pop() {
            work.charge(1)?;
            let atom = if let Some(id) = item {
                match &self.nodes[id] {
                    Node::Number(n) => Atom::Number(Scalar::new(*n)?),
                    Node::Date(n) => {
                        if n.abs() > 8.64e15 || n.fract() != 0.0 { return Err(Error::InvalidValue); }
                        Atom::Date(Scalar::new(*n)?)
                    }
                    Node::String(s) => {
                        size = sum(size, s.len().checked_mul(2).ok_or(Error::Limit)?)?;
                        work.bytes(size)?;
                        Atom::String(s.clone())
                    }
                    Node::Binary(b) => {
                        size = sum(size, b.len())?;
                        work.bytes(size)?;
                        Atom::Binary(b.clone())
                    }
                    Node::Detached => return Err(Error::InvalidValue),
                    Node::Array(items, _) => {
                        if !seen.insert(id) { return Err(Error::InvalidValue); }
                        depth += 1;
                        work.depth(depth + base)?;
                        work.items(sum(pending.len(), items.len())?)?;
                        pending.push(None);
                        for item in items.iter().rev() {
                            pending.push(Some(item.ok_or(Error::InvalidValue)?));
                        }
                        Atom::Array
                    }
                    _ if depth > 0 => return Err(Error::InvalidValue),
                    _ => return Err(Error::InvalidType),
                }
            } else {
                depth -= 1;
                Atom::End
            };
            size = sum(size, 9)?;
            if size > work.limits.bytes { return Err(Error::Limit); }
            out.push(atom);
        }
        Ok(Key(Rc::new(out), size))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Scalar(f64);

impl Scalar {
    fn new(n: f64) -> Result<Self> {
        if n.is_nan() { Err(Error::InvalidValue) } else { Ok(Self(if n == 0.0 { 0.0 } else { n })) }
    }
}

impl Eq for Scalar {}
impl PartialOrd for Scalar {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}
impl Ord for Scalar {
    fn cmp(&self, other: &Self) -> Ordering { self.0.total_cmp(&other.0) }
}

// End sorts before every child, making a shorter equal prefix sort first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Atom { End, Number(Scalar), Date(Scalar), String(Vec<u16>), Binary(Vec<u8>), Array }

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(Rc<Vec<Atom>>, usize);

impl Key {
    pub fn number(n: f64) -> Result<Self> {
        Ok(Self(Rc::new(vec![Atom::Number(Scalar::new(n)?)]), 9))
    }

    pub fn numeric(&self) -> Option<f64> {
        if let Some(Atom::Number(n)) = self.0.first() { Some(n.0) } else { None }
    }

    pub fn size(&self) -> usize { self.1 }

    pub fn compare(&self, other: &Self) -> i8 {
        match self.cmp(other) { Ordering::Less => -1, Ordering::Equal => 0, Ordering::Greater => 1 }
    }

    pub fn value(&self, work: &mut Work) -> Result<Value> {
        work.bytes(self.size())?;
        let mut nodes = Vec::new();
        let mut parents: Vec<usize> = Vec::new();
        for part in self.0.iter() {
            work.charge(1)?;
            let node = match part {
                Atom::End => { parents.pop(); continue; }
                Atom::Number(n) => Node::Number(n.0),
                Atom::Date(n) => Node::Date(n.0),
                Atom::String(s) => Node::String(s.clone()),
                Atom::Binary(b) => Node::Binary(b.clone()),
                Atom::Array => Node::Array(Vec::new(), Properties::new()),
            };
            let id = nodes.len();
            if let Some(&parent) = parents.last() {
                if let Node::Array(children, _) = &mut nodes[parent] { children.push(Some(id)); }
            }
            if matches!(part, Atom::Array) {
                parents.push(id);
                work.depth(parents.len())?;
            }
            nodes.push(node);
        }
        Value::new(nodes, 0, work)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    lower: Option<Key>,
    upper: Option<Key>,
    lower_open: bool,
    upper_open: bool,
}

impl Range {
    pub fn all() -> Self {
        Self { lower: None, upper: None, lower_open: true, upper_open: true }
    }

    pub fn only(key: Key) -> Self {
        Self { lower: Some(key.clone()), upper: Some(key), lower_open: false, upper_open: false }
    }

    pub fn lower(key: Key, open: bool) -> Self {
        Self { lower: Some(key), lower_open: open, ..Self::all() }
    }

    pub fn upper(key: Key, open: bool) -> Self {
        Self { upper: Some(key), upper_open: open, ..Self::all() }
    }

    pub fn bound(lower: Key, upper: Key, lower_open: bool, upper_open: bool) -> Result<Self> {
        if lower > upper { return Err(Error::Data); }
        Ok(Self { lower: Some(lower), upper: Some(upper), lower_open, upper_open })
    }

    pub fn bounds(&self) -> (Option<&Key>, Option<&Key>, bool, bool) {
        (self.lower.as_ref(), self.upper.as_ref(), self.lower_open, self.upper_open)
    }

    pub fn includes(&self, key: &Key) -> bool {
        self.lower.as_ref().is_none_or(|k| key > k || (!self.lower_open && key == k))
            && self.upper.as_ref().is_none_or(|k| key < k || (!self.upper_open && key == k))
    }

    pub fn query(value: &Value, required: bool, work: &mut Work) -> Result<Self> {
        if !required && matches!(value.root(), Node::Null | Node::Undefined) {
            return Ok(Self::all());
        }
        value.key(work).map(Self::only).map_err(data_error)
    }
}

fn data_error(e: Error) -> Error {
    match e { Error::InvalidValue | Error::InvalidType => Error::Data, other => other }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    paths: Vec<String>,
    sequence: bool,
}

impl Path {
    pub fn single(s: &str, work: &mut Work) -> Result<Self> {
        work.bytes(s.len())?;
        Self::new(vec![s.to_owned()], false, work)
    }

    pub fn list(paths: Vec<String>, work: &mut Work) -> Result<Self> {
        Self::new(paths, true, work)
    }

    fn new(paths: Vec<String>, sequence: bool, work: &mut Work) -> Result<Self> {
        if paths.is_empty() { return Err(Error::Syntax); }
        work.items(paths.len())?;
        let mut bytes = 0;
        for path in &paths {
            bytes = sum(bytes, sum(8, path.len())?)?;
            work.bytes(bytes)?;
            if !path.is_empty() {
                for (i, name) in path.split('.').enumerate() {
                    work.depth(i + 1)?;
                    if !identifier::valid(name) { return Err(Error::Syntax); }
                }
            }
        }
        Ok(Self { paths, sequence })
    }

    pub fn names(&self) -> &[String] { &self.paths }
    pub fn compound(&self) -> bool { self.sequence }
    pub fn injectable(&self) -> bool { !self.sequence && !self.paths[0].is_empty() }

    fn resolve(&self, path: &str, value: &Value, work: &mut Work) -> Result<Option<Value>> {
        let mut current = value.clone();
        if path.is_empty() { return Ok(Some(current)); }
        for name in path.split('.') {
            work.charge(1)?;
            let node = current.root();
            let special = match (node, name) {
                (Node::Array(a, _), "length") => Some(Node::Number(a.len() as f64)),
                (Node::String(s), "length") => Some(Node::Number(s.len() as f64)),
                (Node::Blob { bytes, .. }, "size") => Some(Node::Number(bytes.len() as f64)),
                (Node::Blob { mime, .. }, "type") => Some(Node::text(mime)),
                (Node::Blob { file: Some((n, _)), .. }, "name") => Some(Node::text(n)),
                (Node::Blob { file: Some((_, ms)), .. }, "lastModified") => Some(Node::Number(*ms as f64)),
                _ => None,
            };
            if let Some(n) = special {
                current = Value::scalar(n, work)?;
            } else if let Some(&id) = node.properties().and_then(|p| p.get(name)) {
                current.root = id;
                if matches!(current.root(), Node::Undefined) { return Ok(None); }
            } else {
                return Ok(None);
            }
        }
        Ok(Some(current))
    }

    pub fn extract(&self, value: &Value, work: &mut Work) -> Result<Option<Key>> {
        let mut seen = BTreeSet::new();
        let mut parts = vec![Atom::Array];
        let mut size = 18;
        let mut resolved = Vec::new();
        for path in &self.paths {
            let Some(v) = self.resolve(path, value, work)? else { return Ok(None) };
            resolved.push(v);
        }
        if self.sequence { work.depth(1)?; }
        for v in resolved {
            let key = v.key_at(v.root, usize::from(self.sequence), &mut seen, work).map_err(data_error)?;
            if !self.sequence { return Ok(Some(key)); }
            size = sum(size, key.size())?;
            work.bytes(size)?;
            parts.extend(key.0.iter().cloned());
        }
        parts.push(Atom::End);
        Ok(Some(Key(Rc::new(parts), size)))
    }

    pub(super) fn index_keys(&self, value: &Value, multi: bool, work: &mut Work)
        -> Result<BTreeSet<Key>>
    {
        let mut keys = BTreeSet::new();
        if multi {
            if self.sequence { return Err(Error::InvalidAccess); }
            let Some(v) = self.resolve(&self.paths[0], value, work)? else { return Ok(keys) };
            if let Node::Array(items, _) = v.root() {
                let mut size = 0;
                work.items(items.len())?;
                for &id in items.iter().flatten() {
                    match v.key_at(id, 0, &mut BTreeSet::new(), work) {
                        Ok(k) => {
                            if !keys.contains(&k) {
                                size = sum(size, k.size())?;
                                work.bytes(size)?;
                                keys.insert(k);
                            }
                        }
                        Err(Error::InvalidType | Error::InvalidValue) => {}
                        Err(e) => return Err(e),
                    }
                }
                return Ok(keys);
            }
        }
        match self.extract(value, work) {
            Ok(Some(key)) => { keys.insert(key); }
            Err(Error::Data) | Ok(None) => {}
            Err(e) => return Err(e),
        }
        Ok(keys)
    }

    pub(super) fn inject(&self, value: &Value, number: f64, work: &mut Work) -> Result<Value> {
        if !self.injectable() { return Err(Error::Data); }
        value.storable(work)?;
        let mut nodes = value.nodes.as_ref().clone();
        let mut id = value.root;
        let mut names = self.paths[0].split('.').peekable();
        while let Some(name) = names.next() {
            work.charge(1)?;
            let next = nodes.len();
            let props = match &mut nodes[id] {
                Node::Object(p) => p,
                Node::Array(_, p) if name != "length" => p,
                _ => return Err(Error::Data),
            };
            if names.peek().is_none() {
                props.insert(name.to_owned(), next);
                nodes.push(Node::Number(number));
            } else if let Some(&child) = props.get(name) {
                id = child;
            } else {
                props.insert(name.to_owned(), next);
                nodes.push(Node::Object(Properties::new()));
                id = next;
            }
        }
        Value::new(nodes, value.root, work)
    }
}
