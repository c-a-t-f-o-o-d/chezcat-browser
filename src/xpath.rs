//! XPath 1.0 over a stable document-order snapshot.
#![allow(dead_code)]

#[path = "xpath_parse.rs"]
mod parse;
#[path = "xpath_values.rs"]
mod values;
#[path = "xpath_xml.rs"]
pub(crate) mod xml;

use parse::{Expr, Test};
use std::collections::{BTreeSet, HashMap};
use values::{boolean, compare, number};

const XML: &str = "http://www.w3.org/XML/1998/namespace";

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Syntax, Namespace, Variable, Function, Type, Tree, Size, Depth, Work, Cancelled, Invalidated,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: usize,
    pub depth: usize,
    pub work: usize,
}

struct Budget<'a> {
    limits: Limits,
    stop: &'a mut dyn FnMut() -> bool,
}

impl Budget<'_> {
    fn spend(&mut self, n: usize) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.limits.work = self.limits.work.checked_sub(n).ok_or(Error::Work)?;
        Ok(())
    }

    fn size(&mut self, n: usize) -> Result<()> {
        if n > self.limits.bytes {
            return Err(Error::Size);
        }
        self.spend(n)
    }

    fn depth(&self, n: usize) -> Result<()> {
        if n > self.limits.depth { Err(Error::Depth) } else { Ok(()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Root, Element, Namespace, Attribute, Text, Comment, Instruction,
}

#[derive(Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<usize>,
    pub name: String,
    pub uri: String,
    pub value: String,
    pub is_id: bool,
    pub source: Option<usize>,
}

impl Node {
    fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or("")
    }

    fn property(&self) -> bool {
        matches!(self.kind, Kind::Attribute | Kind::Namespace)
    }
}

/// Nodes are in preorder. Namespace and attribute nodes follow their owner.
pub trait Tree {
    fn nodes(&self) -> &[Node];
}

impl Tree for Vec<Node> {
    fn nodes(&self) -> &[Node] { self }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Value {
    Nodes(Vec<usize>),
    String(String),
    Number(f64),
    Boolean(bool),
}

impl Value {
    pub fn cursor(&self, revision: u64) -> Result<Cursor<'_>> {
        match self {
            Self::Nodes(ids) => Ok(Cursor { ids: ids.iter(), revision, invalid: false }),
            _ => Err(Error::Type),
        }
    }

    fn nodes(self) -> Result<Vec<usize>> {
        match self {
            Self::Nodes(v) => Ok(v),
            _ => Err(Error::Type),
        }
    }
}

/// A traversal of a node snapshot. Supply the document revision on every read.
pub struct Cursor<'a> {
    ids: std::slice::Iter<'a, usize>,
    revision: u64,
    invalid: bool,
}

impl Cursor<'_> {
    pub fn next(&mut self, revision: u64) -> Result<Option<usize>> {
        self.invalid |= revision != self.revision;
        if self.invalid { return Err(Error::Invalidated); }
        Ok(self.ids.next().copied())
    }
}

#[derive(Default)]
pub struct Bindings {
    pub namespaces: HashMap<String, String>,
    /// Keys are the namespace URI and local name.
    pub variables: HashMap<(String, String), Value>,
}

impl Bindings {
    fn expand(&self, name: &str, budget: &mut Budget<'_>) -> Result<(String, String)> {
        let Some((prefix, local)) = name.split_once(':') else {
            return Ok((String::new(), name.into()));
        };
        let uri = if prefix == "xml" {
            XML
        } else {
            self.namespaces.get(prefix).filter(|s| !s.is_empty()).ok_or(Error::Namespace)?
        };
        budget.size(uri.len())?;
        Ok((uri.into(), local.into()))
    }
}

#[derive(Clone, Copy)]
struct Focus {
    node: usize,
    position: usize,
    size: usize,
}

struct Engine<'a, 'b> {
    nodes: &'a [Node],
    end: Vec<usize>,
    budget: Budget<'b>,
}

impl Engine<'_, '_> {
    fn index(&mut self) -> Result<()> {
        let mut path: Vec<usize> = Vec::new();
        let mut bytes = 0usize;
        for (i, n) in self.nodes.iter().enumerate() {
            bytes = bytes.saturating_add(1 + n.name.len() + n.uri.len() + n.value.len());
            if bytes > self.budget.limits.bytes {
                return Err(Error::Size);
            }
            self.budget.spend(1)?;
            while path.last().copied() != n.parent {
                let closed = path.pop().ok_or(Error::Tree)?;
                self.end[closed] = i;
            }
            if i == 0 {
                if n.kind != Kind::Root { return Err(Error::Tree); }
            } else {
                let p = &self.nodes[n.parent.ok_or(Error::Tree)?];
                if n.kind == Kind::Root || !(p.kind == Kind::Element
                    || (p.kind == Kind::Root && !n.property()))
                {
                    return Err(Error::Tree);
                }
            }
            self.budget.depth(path.len())?;
            path.push(i);
        }
        Ok(())
    }

    fn axis(&mut self, origin: usize, axis: &str, test: &Test) -> Result<Vec<usize>> {
        let start = &self.nodes[origin];
        let principal = match axis {
            "namespace" => Kind::Namespace,
            "attribute" => Kind::Attribute,
            _ => Kind::Element,
        };
        let mut result = Vec::new();
        let range = match axis {
            "self" => origin..origin + 1,
            "parent" => start.parent.map_or(0..0, |p| p..p + 1),
            "child" | "attribute" | "namespace" | "descendant" => origin + 1..self.end[origin],
            "descendant-or-self" => origin..self.end[origin],
            "following" | "following-sibling" => self.end[origin]..self.nodes.len(),
            "ancestor-or-self" => 0..origin + 1,
            _ => 0..origin,
        };
        for i in range {
            self.budget.spend(1)?;
            let n = &self.nodes[i];
            let on_axis = match axis {
                "self" | "parent" => true,
                "child" => n.parent == Some(origin) && !n.property(),
                "namespace" | "attribute" => n.parent == Some(origin) && n.kind == principal,
                "descendant" | "descendant-or-self" => i == origin || !n.property(),
                "ancestor" | "ancestor-or-self" => self.end[i] > origin,
                "following-sibling" | "preceding-sibling" => {
                    !start.property() && !n.property() && n.parent == start.parent
                }
                "preceding" => !n.property() && self.end[i] <= origin,
                "following" => !n.property(),
                _ => return Err(Error::Syntax),
            };
            if on_axis && match test {
                Test::Any => true,
                Test::Kind(kind) => *kind == n.kind,
                Test::Target(name) => n.kind == Kind::Instruction && n.name == *name,
                Test::Star => n.kind == principal,
                Test::Name(uri, local) => n.kind == principal && n.uri == *uri
                    && (local == "*" || n.local() == local),
            } {
                result.push(i);
            }
        }
        if matches!(axis, "ancestor" | "ancestor-or-self" | "preceding" | "preceding-sibling") {
            result.reverse();
        }
        Ok(result)
    }
}

struct Selection {
    expr: usize,
    origins: std::vec::IntoIter<usize>,
    found: BTreeSet<usize>,
    candidates: Vec<usize>,
    kept: Vec<usize>,
    predicate: usize,
    pos: usize,
}

enum Task {
    Eval(usize, Focus),
    Binary(usize, Focus),
    Apply(usize, Focus),
    Begin(usize),
    Next(Selection),
    Filter(Selection),
    Accept(Selection),
}

pub fn evaluate(tree: &dyn Tree, context: usize, expression: &str, bindings: &Bindings,
    limits: Limits, stop: &mut dyn FnMut() -> bool) -> Result<Value>
{
    let mut budget = Budget { limits, stop };
    budget.size(expression.len())?;
    let nodes = tree.nodes();
    if context >= nodes.len() { return Err(Error::Tree); }
    budget.size(nodes.len())?;
    let mut engine = Engine { nodes, end: vec![nodes.len(); nodes.len()], budget };
    engine.index()?;
    let code = parse::parse(expression, bindings, &mut engine.budget)?;
    let focus = Focus { node: context, position: 1, size: 1 };
    let mut tasks = vec![Task::Eval(0, focus)];
    let mut stack = Vec::<Value>::new();
    while let Some(task) = tasks.pop() {
        engine.budget.spend(1)?;
        match task {
            Task::Eval(i, f) => match &code[i] {
                Expr::Context => stack.push(Value::Nodes(vec![f.node])),
                Expr::Root => stack.push(Value::Nodes(vec![0])),
                Expr::Constant(v) => stack.push(v.clone()),
                Expr::Variable(key) => {
                    let v = bindings.variables.get(key).ok_or(Error::Variable)?;
                    match v {
                        Value::Nodes(ids) => {
                            engine.budget.size(ids.len())?;
                            if ids.iter().any(|&n| n >= nodes.len()) { return Err(Error::Tree); }
                            stack.push(Value::Nodes(ids.iter().copied().collect::<BTreeSet<_>>()
                                .into_iter().collect()));
                        }
                        Value::String(s) => {
                            engine.budget.size(s.len())?;
                            stack.push(v.clone());
                        }
                        _ => stack.push(v.clone()),
                    }
                }
                Expr::Select(base, ..) => {
                    tasks.push(Task::Begin(i));
                    tasks.push(Task::Eval(*base, f));
                }
                Expr::Binary(_, left, _) => {
                    tasks.push(Task::Binary(i, f));
                    tasks.push(Task::Eval(*left, f));
                }
                Expr::Call(_, args) => {
                    tasks.push(Task::Apply(i, f));
                    for &arg in args.iter().rev() { tasks.push(Task::Eval(arg, f)); }
                }
            },
            Task::Binary(i, f) => {
                let Expr::Binary(op, _, right) = &code[i] else { return Err(Error::Syntax) };
                let left = stack.last().ok_or(Error::Syntax)?;
                if (op == "and" && !boolean(left)) || (op == "or" && boolean(left)) {
                    stack.pop();
                    stack.push(Value::Boolean(op == "or"));
                } else {
                    tasks.push(Task::Apply(i, f));
                    tasks.push(Task::Eval(*right, f));
                }
            }
            Task::Apply(i, f) => match &code[i] {
                Expr::Binary(op, ..) => {
                    let b = stack.pop().ok_or(Error::Syntax)?;
                    let a = stack.pop().ok_or(Error::Syntax)?;
                    let v = match op.as_str() {
                        "and" | "or" => Value::Boolean(boolean(&b)),
                        "|" => {
                            let mut ids = a.nodes()?;
                            ids.extend(b.nodes()?);
                            engine.budget.spend(ids.len())?;
                            ids.sort_unstable();
                            ids.dedup();
                            Value::Nodes(ids)
                        }
                        "=" | "!=" | "<" | ">" | "<=" | ">=" => {
                            Value::Boolean(compare(&mut engine, op, &a, &b)?)
                        }
                        _ => {
                            let x = number(&mut engine, &a)?;
                            let y = number(&mut engine, &b)?;
                            Value::Number(match op.as_str() {
                                "+" => x + y, "-" => x - y, "*" => x * y,
                                "div" => x / y, "mod" => x % y,
                                _ => return Err(Error::Syntax),
                            })
                        }
                    };
                    stack.push(v);
                }
                Expr::Call(name, args) => {
                    let at = stack.len().checked_sub(args.len()).ok_or(Error::Syntax)?;
                    let values = stack.split_off(at);
                    stack.push(engine.call(name, values, f)?);
                }
                _ => return Err(Error::Syntax),
            },
            Task::Begin(expr) => {
                let Expr::Select(_, axis, ..) = &code[expr] else { return Err(Error::Syntax) };
                let ids = stack.pop().ok_or(Error::Syntax)?.nodes()?;
                let mut s = Selection {
                    expr, origins: Vec::new().into_iter(), found: BTreeSet::new(),
                    candidates: Vec::new(), kept: Vec::new(), predicate: 0, pos: 0,
                };
                if axis.is_empty() {
                    s.candidates = ids;
                    tasks.push(Task::Filter(s));
                } else {
                    s.origins = ids.into_iter();
                    tasks.push(Task::Next(s));
                }
            }
            Task::Next(mut s) => {
                if let Some(id) = s.origins.next() {
                    let Expr::Select(_, axis, test, _) = &code[s.expr] else { return Err(Error::Syntax) };
                    s.candidates = engine.axis(id, axis, test)?;
                    s.predicate = 0;
                    s.pos = 0;
                    tasks.push(Task::Filter(s));
                } else {
                    stack.push(Value::Nodes(s.found.into_iter().collect()));
                }
            }
            Task::Filter(mut s) => {
                let Expr::Select(_, _, _, filters) = &code[s.expr] else { return Err(Error::Syntax) };
                if let Some(&id) = filters.get(s.predicate) {
                    if let Some(&node) = s.candidates.get(s.pos) {
                        let f = Focus { node, position: s.pos + 1, size: s.candidates.len() };
                        tasks.push(Task::Accept(s));
                        tasks.push(Task::Eval(id, f));
                    } else {
                        s.candidates = std::mem::take(&mut s.kept);
                        s.pos = 0;
                        s.predicate += 1;
                        tasks.push(Task::Filter(s));
                    }
                } else {
                    s.found.extend(s.candidates.drain(..));
                    tasks.push(Task::Next(s));
                }
            }
            Task::Accept(mut s) => {
                let value = stack.pop().ok_or(Error::Syntax)?;
                let keep = match value {
                    Value::Number(n) => n == (s.pos + 1) as f64,
                    _ => boolean(&value),
                };
                if keep { s.kept.push(s.candidates[s.pos]); }
                s.pos += 1;
                tasks.push(Task::Filter(s));
            }
        }
    }
    stack.pop().ok_or(Error::Syntax)
}

#[cfg(test)]
#[path = "xpath_tests.rs"]
mod tests;
