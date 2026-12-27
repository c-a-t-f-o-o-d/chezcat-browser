use super::{Engine, Error, Focus, Kind, Result, Value, XML};
use std::collections::{BTreeSet, HashMap};

fn space(c: char) -> bool { matches!(c, ' ' | '\t' | '\r' | '\n') }

fn decimal(s: &str) -> f64 {
    let text = s.trim_matches(space);
    if text.strip_prefix('-').unwrap_or(text).bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

fn round(n: f64) -> f64 {
    if n >= -0.5 && n < 0.0 { -0.0 }
    else if n - n.floor() == 0.5 { n.ceil() }
    else { n.round() }
}

pub(super) fn boolean(v: &Value) -> bool {
    match v {
        Value::Boolean(b) => *b,
        Value::Number(n) => !n.is_nan() && *n != 0.0,
        Value::String(s) => !s.is_empty(),
        Value::Nodes(ids) => !ids.is_empty(),
    }
}

pub(super) fn number(e: &mut Engine<'_, '_>, v: &Value) -> Result<f64> {
    Ok(match v {
        Value::Number(n) => *n,
        Value::Boolean(b) => if *b { 1.0 } else { 0.0 },
        Value::String(s) => decimal(s),
        Value::Nodes(_) => decimal(&e.string(v)?),
    })
}

fn numeric(op: &str, x: f64, y: f64) -> bool {
    match op {
        "=" => x == y, "!=" => x != y, "<" => x < y, ">" => x > y,
        "<=" => x <= y, _ => x >= y,
    }
}

pub(super) fn compare(e: &mut Engine<'_, '_>, op: &str, a: &Value, b: &Value) -> Result<bool> {
    let equality = matches!(op, "=" | "!=");
    let nodes = matches!(a, Value::Nodes(_)) || matches!(b, Value::Nodes(_));
    if (nodes || equality) && (matches!(a, Value::Boolean(_)) || matches!(b, Value::Boolean(_))) {
        return Ok(numeric(op, u8::from(boolean(a)) as f64, u8::from(boolean(b)) as f64));
    }
    let as_number = !equality || matches!(a, Value::Number(_)) || matches!(b, Value::Number(_));
    if !nodes {
        return if as_number { Ok(numeric(op, number(e, a)?, number(e, b)?)) }
        else { Ok((e.string(a)? == e.string(b)?) == (op == "=")) };
    }
    let count = |v: &Value| if let Value::Nodes(ids) = v { ids.len() } else { 1 };
    let get = |e: &mut Engine<'_, '_>, v: &Value, i| match v {
        Value::Nodes(ids) => e.text(ids[i]),
        _ => e.string(v),
    };
    for i in 0..count(a) {
        let x = get(e, a, i)?;
        for j in 0..count(b) {
            let y = get(e, b, j)?;
            e.budget.spend(1 + x.len() + y.len())?;
            let hit = if as_number {
                let left = if let Value::Number(n) = a { *n } else { decimal(&x) };
                let right = if let Value::Number(n) = b { *n } else { decimal(&y) };
                numeric(op, left, right)
            } else {
                (x == y) == (op == "=")
            };
            if hit { return Ok(true); }
        }
    }
    Ok(false)
}

impl Engine<'_, '_> {
    fn text(&mut self, id: usize) -> Result<String> {
        let node = self.nodes.get(id).ok_or(Error::Tree)?;
        if !matches!(node.kind, Kind::Root | Kind::Element) {
            self.budget.spend(node.value.len())?;
            return Ok(node.value.clone());
        }
        let mut s = String::new();
        for n in &self.nodes[id + 1..self.end[id]] {
            self.budget.spend(1)?;
            if n.kind == Kind::Text {
                self.budget.spend(n.value.len())?;
                s.push_str(&n.value);
            }
        }
        Ok(s)
    }

    fn string(&mut self, v: &Value) -> Result<String> {
        Ok(match v {
            Value::Nodes(ids) => match ids.first() {
                Some(&id) => self.text(id)?,
                None => String::new(),
            },
            Value::String(s) => { self.budget.spend(s.len())?; s.clone() }
            Value::Boolean(b) => b.to_string(),
            Value::Number(n) if *n == 0.0 => "0".into(),
            Value::Number(n) if *n == f64::INFINITY => "Infinity".into(),
            Value::Number(n) if *n == f64::NEG_INFINITY => "-Infinity".into(),
            Value::Number(n) => n.to_string(),
        })
    }

    pub(super) fn call(&mut self, name: &str, args: Vec<Value>, f: Focus) -> Result<Value> {
        use Value::{Boolean, Nodes, Number, String as Text};
        let context = Nodes(vec![f.node]);
        let first = args.first().unwrap_or(&context);
        let value = match name {
            "()" => return args.into_iter().next().ok_or(Error::Syntax),
            "-" => Number(-number(self, first)?),
            "position" => Number(f.position as f64),
            "last" => Number(f.size as f64),
            "true" => Boolean(true),
            "false" => Boolean(false),
            "boolean" => Boolean(boolean(first)),
            "not" => Boolean(!boolean(first)),
            "number" => Number(number(self, first)?),
            "round" => Number(round(number(self, first)?)),
            "floor" => Number(number(self, first)?.floor()),
            "ceiling" => Number(number(self, first)?.ceil()),
            "name" | "namespace-uri" | "local-name" | "count" | "sum" => {
                let Nodes(ids) = first else { return Err(Error::Type) };
                if name == "count" { return Ok(Number(ids.len() as f64)); }
                if name == "sum" {
                    let mut sum = 0.0;
                    for &id in ids { sum += decimal(&self.text(id)?); }
                    return Ok(Number(sum));
                }
                let Some(&id) = ids.first() else { return Ok(Text(String::new())) };
                let n = &self.nodes[id];
                Text(match name {
                    "name" => n.name.clone(),
                    "local-name" => n.local().into(),
                    _ => n.uri.clone(),
                })
            }
            "id" => {
                let mut names = BTreeSet::new();
                let texts = match first {
                    Nodes(ids) => ids.iter().map(|&id| self.text(id)).collect::<Result<Vec<_>>>()?,
                    _ => vec![self.string(first)?],
                };
                for s in &texts { names.extend(s.split(space).filter(|t| !t.is_empty())); }
                let mut found = BTreeSet::new();
                for n in self.nodes {
                    self.budget.spend(1)?;
                    if n.kind == Kind::Attribute && n.is_id && names.contains(n.value.as_str()) {
                        found.insert(n.parent.ok_or(Error::Tree)?);
                    }
                }
                Nodes(found.into_iter().collect())
            }
            "lang" => {
                let want = self.string(first)?.to_ascii_lowercase();
                let mut at = Some(f.node);
                while let Some(id) = at {
                    for n in &self.nodes[id + 1..self.end[id]] {
                        self.budget.spend(1)?;
                        if !n.property() { break; }
                        if n.kind == Kind::Attribute && n.uri == XML && n.local() == "lang" {
                            let lang = n.value.to_ascii_lowercase();
                            return Ok(Boolean(lang == want || lang.strip_prefix(&want)
                                .is_some_and(|tail| tail.starts_with('-'))));
                        }
                    }
                    at = self.nodes[id].parent;
                }
                Boolean(false)
            }
            "concat" => {
                let mut out = String::new();
                for arg in &args {
                    let s = self.string(arg)?;
                    if out.len().saturating_add(s.len()) > self.budget.limits.bytes {
                        return Err(Error::Size);
                    }
                    out.push_str(&s);
                }
                Text(out)
            }
            "string" => Text(self.string(first)?),
            "string-length" => Number(self.string(first)?.chars().count() as f64),
            "normalize-space" => Text(self.string(first)?.split(space)
                .filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")),
            "substring" => {
                let s = self.string(first)?;
                let start = round(number(self, &args[1])?);
                let end = if args.len() == 3 { start + round(number(self, &args[2])?) }
                    else { f64::INFINITY };
                Text(s.chars().enumerate().filter_map(|(i, c)| {
                    let pos = (i + 1) as f64;
                    (pos >= start && pos < end).then_some(c)
                }).collect())
            }
            "translate" => {
                let s = self.string(first)?;
                let from = self.string(&args[1])?;
                let to = self.string(&args[2])?;
                let mut replacement = to.chars();
                let mut map = HashMap::new();
                for c in from.chars() { map.entry(c).or_insert(replacement.next()); }
                Text(s.chars().filter_map(|c| map.get(&c).copied().unwrap_or(Some(c))).collect())
            }
            "contains" | "starts-with" | "substring-before" | "substring-after" => {
                let a = self.string(first)?;
                let b = self.string(&args[1])?;
                match name {
                    "contains" => Boolean(a.contains(&b)),
                    "starts-with" => Boolean(a.starts_with(&b)),
                    "substring-before" => Text(a.split_once(&b).map_or("", |p| p.0).into()),
                    _ => Text(a.split_once(&b).map_or("", |p| p.1).into()),
                }
            }
            _ => return Err(Error::Function),
        };
        if let Text(s) = &value { self.budget.size(s.len())?; }
        Ok(value)
    }
}
