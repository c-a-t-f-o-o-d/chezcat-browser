//! HTTP Structured Field dictionaries and the JSON fields used by legacy groups and NEL.
use super::*;
struct Reader<'a>(&'a str);
impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.0.bytes().next()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }
    fn need(&mut self, c: u8) -> Result<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(Error::Syntax)
        }
    }
    fn ws(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\n', '\r'])
    }
    fn digits(&mut self) -> Result<usize> {
        let start = self.0.len();
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.0 = &self.0[1..]
        }
        let n = start - self.0.len();
        if n == 0 {
            Err(Error::Syntax)
        } else {
            Ok(n)
        }
    }
    fn hex(&mut self) -> Result<u32> {
        let x = self
            .0
            .get(..4)
            .filter(|v| v.bytes().all(|x| x.is_ascii_hexdigit()))
            .ok_or(Error::Syntax)?;
        self.0 = &self.0[4..];
        u32::from_str_radix(x, 16).map_err(|_| Error::Syntax)
    }
    fn quoted(&mut self, json: bool, b: &mut Limits) -> Result<String> {
        self.need(b'"')?;
        let mut s = String::new();
        loop {
            b.step()?;
            let c = self.0.chars().next().ok_or(Error::Syntax)?;
            self.0 = &self.0[c.len_utf8()..];
            match c {
                '"' => return Ok(s),
                '\\' => {
                    let x = self.peek().filter(u8::is_ascii).ok_or(Error::Syntax)?;
                    self.0 = &self.0[1..];
                    s.push(match x {
                        b'"' | b'\\' => x as char,
                        _ if !json => return Err(Error::Syntax),
                        b'/' => '/',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\x08',
                        b'f' => '\x0c',
                        b'u' => {
                            let mut v = self.hex()?;
                            if (0xd800..=0xdbff).contains(&v) {
                                self.need(b'\\')?;
                                self.need(b'u')?;
                                let lo = self.hex()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(Error::Syntax);
                                }
                                v = 65536 + (v - 0xd800) * 1024 + lo - 0xdc00
                            }
                            char::from_u32(v).ok_or(Error::Syntax)?
                        }
                        _ => return Err(Error::Syntax),
                    })
                }
                _ if c < ' ' || !json && c > '~' => return Err(Error::Syntax),
                _ => s.push(c),
            }
        }
    }
    fn key(&mut self) -> Result<String> {
        let start = self.0;
        if !self
            .peek()
            .is_some_and(|x| x.is_ascii_lowercase() || x == b'*')
        {
            return Err(Error::Syntax);
        }
        while self
            .peek()
            .is_some_and(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || b"_.*-".contains(&x))
        {
            self.0 = &self.0[1..]
        }
        Ok(start[..start.len() - self.0.len()].to_owned())
    }
    fn bare(&mut self, b: &mut Limits) -> Result<Option<String>> {
        b.step()?;
        match self.peek().ok_or(Error::Syntax)? {
            b'"' => return Ok(Some(self.quoted(false, b)?)),
            b'?' => {
                self.need(b'?')?;
                if !self.eat(b'0') {
                    self.need(b'1')?
                }
            }
            b':' => {
                self.need(b':')?;
                let (v, rest) = self.0.split_once(':').ok_or(Error::Syntax)?;
                let x = v.trim_end_matches('=');
                if v.len() - x.len() > 2
                    || x.len() % 4 == 1
                    || !x
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/+".contains(&c))
                {
                    return Err(Error::Syntax);
                }
                self.0 = rest
            }
            b'%' => {
                self.need(b'%')?;
                self.need(b'"')?;
                let mut data = vec![];
                while !self.eat(b'"') {
                    b.step()?;
                    if self.eat(b'%') {
                        let p = self
                            .0
                            .get(..2)
                            .filter(|x| {
                                x.bytes()
                                    .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
                            })
                            .ok_or(Error::Syntax)?;
                        data.push(u8::from_str_radix(p, 16).map_err(|_| Error::Syntax)?);
                        self.0 = &self.0[2..]
                    } else {
                        let c = self
                            .peek()
                            .filter(|x| (32..=126).contains(x))
                            .ok_or(Error::Syntax)?;
                        data.push(c);
                        self.0 = &self.0[1..]
                    }
                }
                std::str::from_utf8(&data).map_err(|_| Error::Syntax)?;
            }
            b'-' | b'0'..=b'9' | b'@' => {
                let date = self.eat(b'@');
                self.eat(b'-');
                let n = self.digits()?;
                if !date && self.eat(b'.') {
                    if n > 12 || self.digits()? > 3 {
                        return Err(Error::Range);
                    }
                } else if n > 15 {
                    return Err(Error::Range);
                }
            }
            x if x.is_ascii_alphabetic() || x == b'*' => {
                while self.peek().is_some_and(|c| {
                    c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~:/".contains(&c)
                }) {
                    self.0 = &self.0[1..]
                }
            }
            _ => return Err(Error::Syntax),
        }
        Ok(None)
    }
    fn params(&mut self, b: &mut Limits) -> Result<()> {
        while self.eat(b';') {
            b.step()?;
            self.0 = self.0.trim_start_matches(' ');
            self.key()?;
            if self.eat(b'=') {
                self.bare(b)?;
            }
        }
        Ok(())
    }
}
pub fn dictionary(s: &str, b: &mut Limits) -> Result<Map<String, String>> {
    b.input(s)?;
    let mut r = Reader(s);
    r.ws();
    let mut out = Map::new();
    if r.0.is_empty() {
        return Ok(out);
    }
    loop {
        b.step()?;
        let name = r.key()?;
        let value = if !r.eat(b'=') {
            None
        } else if r.eat(b'(') {
            loop {
                r.0 = r.0.trim_start_matches(' ');
                if r.eat(b')') {
                    break;
                }
                r.bare(b)?;
                r.params(b)?;
                if !matches!(r.peek(), Some(b' ' | b')')) {
                    return Err(Error::Syntax);
                }
            }
            None
        } else {
            r.bare(b)?
        };
        r.params(b)?;
        if let Some(v) = value {
            out.insert(name, v);
        } else {
            out.remove(&name);
        }
        if out.len() > b.items {
            return Err(Error::Limit);
        }
        r.ws();
        if r.0.is_empty() {
            return Ok(out);
        }
        r.need(b',')?;
        r.ws()
    }
}
pub type Id = usize;
pub enum V {
    String(String),
    Number(String),
    Bool(bool),
    Null,
    Array(Vec<Id>),
    Object(Map<String, Id>),
}
pub struct Json(Vec<V>);
impl Json {
    pub fn get(&self, i: Id) -> Result<&V> {
        self.0.get(i).ok_or(Error::Syntax)
    }
    pub fn obj(&self, i: Id) -> Result<&Map<String, Id>> {
        if let V::Object(m) = self.get(i)? {
            Ok(m)
        } else {
            Err(Error::Type)
        }
    }
    pub fn list(&self, i: Id) -> Result<&[Id]> {
        if let V::Array(a) = self.get(i)? {
            Ok(a)
        } else {
            Err(Error::Type)
        }
    }
    pub fn text(&self, i: Id) -> Result<&str> {
        if let V::String(s) = self.get(i)? {
            Ok(s)
        } else {
            Err(Error::Type)
        }
    }
    pub fn uint(&self, i: Id) -> Result<u64> {
        if let V::Number(n) = self.get(i)? {
            n.parse().map_err(|_| Error::Range)
        } else {
            Err(Error::Type)
        }
    }
    pub fn fraction(&self, i: Id) -> Result<f64> {
        if let V::Number(n) = self.get(i)? {
            n.parse::<f64>()
                .ok()
                .filter(|x| (0.0..=1.0).contains(x))
                .ok_or(Error::Range)
        } else {
            Err(Error::Type)
        }
    }
    pub fn flag(&self, m: &Map<String, Id>) -> Result<bool> {
        match m.get("include_subdomains") {
            None => Ok(false),
            Some(&j) => match self.get(j)? {
                V::Bool(v) => Ok(*v),
                _ => Err(Error::Type),
            },
        }
    }
}
enum Frame {
    Array(Vec<Id>),
    Object(Map<String, Id>, String),
}
pub fn json(s: &str, sequence: bool, b: &mut Limits) -> Result<(Json, Vec<Id>)> {
    b.input(s)?;
    let mut r = Reader(s);
    let mut stack = vec![];
    let mut roots = vec![];
    let mut values = vec![];
    loop {
        b.step()?;
        r.ws();
        let mut v = match r.peek().ok_or(Error::Syntax)? {
            b'[' | b'{' => {
                if stack.len() >= b.depth {
                    return Err(Error::Limit);
                }
                let array = r.eat(b'[');
                if !array {
                    r.need(b'{')?
                }
                r.ws();
                if array && r.eat(b']') {
                    V::Array(vec![])
                } else if !array && r.eat(b'}') {
                    V::Object(Map::new())
                } else {
                    stack.push(if array {
                        Frame::Array(vec![])
                    } else {
                        let k = r.quoted(true, b)?;
                        r.ws();
                        r.need(b':')?;
                        Frame::Object(Map::new(), k)
                    });
                    continue;
                }
            }
            b'"' => V::String(r.quoted(true, b)?),
            b'-' | b'0'..=b'9' => {
                let start = r.0;
                r.eat(b'-');
                if !r.eat(b'0') {
                    r.digits()?;
                }
                if r.eat(b'.') {
                    r.digits()?;
                }
                if r.eat(b'e') || r.eat(b'E') {
                    if !r.eat(b'+') {
                        r.eat(b'-');
                    }
                    r.digits()?;
                }
                V::Number(start[..start.len() - r.0.len()].to_owned())
            }
            _ if r.0.starts_with("true") => {
                r.0 = &r.0[4..];
                V::Bool(true)
            }
            _ if r.0.starts_with("false") => {
                r.0 = &r.0[5..];
                V::Bool(false)
            }
            _ if r.0.starts_with("null") => {
                r.0 = &r.0[4..];
                V::Null
            }
            _ => return Err(Error::Syntax),
        };
        loop {
            b.step()?;
            let id = values.len();
            if id >= b.items {
                return Err(Error::Limit);
            }
            values.push(v);
            r.ws();
            match stack.pop() {
                None => {
                    roots.push(id);
                    if r.0.is_empty() {
                        return Ok((Json(values), roots));
                    }
                    if !sequence {
                        return Err(Error::Syntax);
                    }
                    r.need(b',')?;
                    break;
                }
                Some(Frame::Array(mut a)) => {
                    a.push(id);
                    if r.eat(b']') {
                        v = V::Array(a)
                    } else {
                        r.need(b',')?;
                        stack.push(Frame::Array(a));
                        break;
                    }
                }
                Some(Frame::Object(mut m, k)) => {
                    if m.insert(k, id).is_some() {
                        return Err(Error::Duplicate);
                    }
                    if r.eat(b'}') {
                        v = V::Object(m)
                    } else {
                        r.need(b',')?;
                        r.ws();
                        let key = r.quoted(true, b)?;
                        r.ws();
                        r.need(b':')?;
                        stack.push(Frame::Object(m, key));
                        break;
                    }
                }
            }
        }
    }
}
